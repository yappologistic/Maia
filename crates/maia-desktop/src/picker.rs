//! What the window of an Open or Save dialog decides: which files the list shows, what the
//! accept button answers, and when it asks first.
//!
//! The window is the ordinary one with a bar along the bottom. It tells a [`Picker`] what is
//! shown and selected, and does the [`Step`] it gets back.

use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use maia_base::files::{read_start, write_whole};
use maia_base::names::from_bytes;
use maia_base::{say, uri};

use crate::glob::Glob;
use crate::mime::{Shape, Types};
use crate::portal::{Answer, Ending, Mode, Pick, Rule};

/// The files that the chosen filter lets through. Folders always pass, to walk into.
#[derive(Debug)]
pub struct Accept {
    folders_only: bool,
    globs: Vec<Glob>,
    wanted: Vec<String>,
    types: Arc<Types>,
}

impl Accept {
    /// What `filter`, a place in the list of `pick`, lets through; `None` for everything.
    fn new(pick: &Pick, filter: Option<usize>, types: &Arc<Types>) -> Option<Self> {
        let mut accept = Self {
            folders_only: pick.directory || pick.mode == Mode::SaveFiles,
            globs: Vec::new(),
            wanted: Vec::new(),
            types: Arc::clone(types),
        };
        if accept.folders_only {
            return Some(accept);
        }
        for rule in &pick.filters.get(filter?)?.rules {
            match rule {
                Rule::Glob(pattern) => accept.globs.push(Glob::new(pattern)),
                Rule::Type(mime) => accept.wanted.push(mime.to_ascii_lowercase()),
                Rule::Other(..) => {}
            }
        }
        // A filter without a rule that Maia knows would hide everything.
        (!accept.globs.is_empty() || !accept.wanted.is_empty()).then_some(accept)
    }

    /// Whether the list shows a file of this name.
    pub fn fits(&self, name: &str, shape: Shape) -> bool {
        if shape == Shape::Folder || self.folders_only {
            return shape == Shape::Folder;
        }
        if self.globs.iter().any(|glob| glob.matches(name)) {
            return true;
        }
        if self.wanted.is_empty() {
            return false;
        }
        let mime = self.types.of_name(name, shape);
        self.wanted
            .iter()
            .any(|wanted| self.types.is_a(mime, wanted))
    }
}

/// One item of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "they say it themselves")]
pub struct Item {
    pub path: PathBuf,
    pub folder: bool,
}

/// What the window shows when the person accepts.
#[derive(Clone, Copy, Debug)]
pub struct Shown<'a> {
    /// The folder shown, when it is one on this computer: not "Computer", not the inside of an
    /// archive.
    pub folder: Option<&'a Path>,
    /// The inside of an archive is shown.
    pub in_archive: bool,
    /// The list has files of the folders below too, so that two of them can have one name.
    pub has_below: bool,
    /// What is selected, in the order of the list.
    pub selected: &'a [Item],
    /// The item under the cursor. In a dialog for folders it is no choice: it rests on the
    /// first row, and the folder shown is what is meant.
    pub cursor: Option<&'a Item>,
}

impl Shown<'_> {
    fn targets(&self) -> &[Item] {
        if self.selected.is_empty() {
            self.cursor.map_or(&[], std::slice::from_ref)
        } else {
            self.selected
        }
    }

    /// Which `folder` a file is in, in words, or `None` where nothing else can be meant. One below
    /// the folder shown is named by the way there from that one, its name included: `in`, `in/in`
    /// and `in/a/in` are three.
    fn place_of(&self, folder: &Path) -> Option<String> {
        let here = self.folder?;
        if here == folder && !self.has_below {
            return None;
        }
        let from = here.parent().filter(|_| folder.starts_with(here));
        let way = from.and_then(|from| folder.strip_prefix(from).ok());
        Some(maia_base::names::shown(way.unwrap_or(folder)))
    }

    fn selected_folders(&self) -> impl Iterator<Item = PathBuf> {
        let folders = self.selected.iter().filter(|item| item.folder);
        folders.map(|item| item.path.clone())
    }
}

/// What the window does next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Close with this answer. The folder is where the next dialog begins.
    Close(Answer, Option<PathBuf>),
    /// Go into this folder.
    Enter(PathBuf),
    /// Ask whether to replace what is there; on yes, close with the answer.
    AskReplace {
        /// The question's first line.
        message: String,
        /// The answer for a yes.
        answer: Answer,
        /// Where the next dialog begins.
        folder: PathBuf,
    },
    /// Say this, and stay.
    Say(String),
    /// Put the cursor in the name field.
    AskName,
    /// Nothing.
    Stay,
}

/// The state of a dialog.
#[derive(Debug)]
pub struct Picker {
    pick: Pick,
    types: Arc<Types>,
    home: PathBuf,
    filter: Option<usize>,
    accept: Option<Arc<Accept>>,
    chosen: Vec<String>,
    /// For saving: what is in the name field.
    pub name: String,
    /// The file whose name went into the field, so that typing after it is not undone.
    named_from: Option<PathBuf>,
}

impl Picker {
    /// A dialog for `pick`. `types` are read before the window opens, not while it draws.
    pub fn new(pick: Pick, types: Arc<Types>, home: &Path) -> Self {
        let filter = pick
            .current_filter
            .or((!pick.filters.is_empty()).then_some(0));
        let chosen = pick.choices.iter().map(|choice| {
            let first = || choice.options.first().map_or("false", |(id, _)| id);
            let begin = Some(choice.chosen.as_str()).filter(|id| !id.is_empty());
            begin.unwrap_or_else(first).to_owned()
        });
        let name = match (&pick.current_file, pick.mode) {
            (Some(file), Mode::Save) => file.file_name().unwrap_or_default().to_owned(),
            // An application may be locked in, and the name it suggests would let it choose a
            // place it cannot reach.
            _ => last_part(OsStr::new(&pick.current_name))
                .unwrap_or_default()
                .to_owned(),
        };
        Self {
            accept: Accept::new(&pick, filter, &types).map(Arc::new),
            chosen: chosen.collect(),
            name: name.to_string_lossy().into_owned(),
            home: home.to_owned(),
            named_from: None,
            types,
            filter,
            pick,
        }
    }

    /// What was asked.
    pub fn pick(&self) -> &Pick {
        &self.pick
    }

    /// Where the window opens: the file or folder the application gave, else where the last
    /// dialog ended, else home. For a file its folder opens with it selected.
    pub fn start(&self, last: Option<PathBuf>) -> PathBuf {
        let file = self.pick.current_file.clone().filter(|file| file.exists());
        let folder = || {
            self.pick
                .current_folder
                .clone()
                .filter(|folder| folder.is_dir())
        };
        let last = || last.filter(|folder| folder.is_dir());
        file.or_else(folder)
            .or_else(last)
            .unwrap_or_else(|| self.home.clone())
    }

    /// The title of the window.
    pub fn title(&self) -> &str {
        match (self.pick.mode, self.pick.directory) {
            _ if !self.pick.title.is_empty() => &self.pick.title,
            (Mode::Open, true) => "Choose a Folder",
            (Mode::Open, false) if self.pick.multiple => "Open Files",
            (Mode::Open, false) => "Open File",
            _ => "Save",
        }
    }

    /// What the accept button says.
    pub fn accept_label(&self) -> &str {
        match (self.pick.mode, self.pick.directory) {
            _ if !self.pick.accept_label.is_empty() => &self.pick.accept_label,
            (Mode::Open, true) => "Select",
            (Mode::Open, false) => "Open",
            _ => "Save",
        }
    }

    /// The place of the filter in use.
    pub fn filter(&self) -> Option<usize> {
        self.filter
    }

    /// Uses another filter of the list.
    pub fn set_filter(&mut self, filter: usize) {
        if filter < self.pick.filters.len() {
            self.filter = Some(filter);
            self.accept = Accept::new(&self.pick, self.filter, &self.types).map(Arc::new);
        }
    }

    /// What the lists of the window show; `None` for everything. Another one after every
    /// change of the filter.
    pub fn accept(&self) -> Option<&Arc<Accept>> {
        self.accept.as_ref()
    }

    /// The id of the option chosen for each of the application's questions.
    pub fn chosen(&self) -> &[String] {
        &self.chosen
    }

    /// Chooses an option of a question, both by their place.
    pub fn choose(&mut self, question: usize, option: usize) {
        let options = self
            .pick
            .choices
            .get(question)
            .map(|choice| &choice.options);
        let option = options.and_then(|options| options.get(option));
        if let (Some((id, _)), Some(chosen)) = (option, self.chosen.get_mut(question)) {
            chosen.clone_from(id);
        }
    }

    /// Answers a question that is a yes or no.
    pub fn answer_yes_or_no(&mut self, question: usize, yes: bool) {
        if let Some(chosen) = self.chosen.get_mut(question) {
            *chosen = yes.to_string();
        }
    }

    /// The one item that is selected, or `None`: a file's name goes into the field when saving.
    pub fn select(&mut self, one: Option<&Item>) {
        if let Some(item) = one.filter(|item| self.pick.mode == Mode::Save && !item.folder)
            && self.named_from.as_ref() != Some(&item.path)
        {
            self.take_name(item);
        }
    }

    fn take_name(&mut self, item: &Item) {
        let name = item.path.file_name().unwrap_or_default();
        self.name = name.to_string_lossy().into_owned();
        self.named_from = Some(item.path.clone());
    }

    /// The answer of a dialog that was closed without one.
    pub fn cancelled() -> Answer {
        Answer::nothing(Ending::Cancelled)
    }

    fn answer<'a>(&self, paths: impl IntoIterator<Item = &'a PathBuf>) -> Answer {
        let ids = self.pick.choices.iter().map(|choice| choice.id.clone());
        Answer {
            ending: Ending::Picked,
            addresses: paths.into_iter().map(|path| uri::from_path(path)).collect(),
            choices: ids.zip(self.chosen.iter().cloned()).collect(),
            filter: self.filter,
        }
    }

    /// The accept button.
    pub fn go(&self, shown: &Shown<'_>) -> Step {
        match self.pick.mode {
            Mode::Open if self.pick.directory => self.open_folders(shown),
            Mode::Open => self.open_files(shown),
            Mode::SaveFiles => self.save_files(shown),
            Mode::Save => self.save(shown),
        }
    }

    fn limit(&self) -> usize {
        if self.pick.multiple { usize::MAX } else { 1 }
    }

    fn open_folders(&self, shown: &Shown<'_>) -> Step {
        let mut folders: Vec<PathBuf> = shown.selected_folders().collect();
        if folders.is_empty() {
            folders.extend(shown.folder.map(Path::to_owned));
        }
        folders.retain(|folder| !shown.in_archive && folder.is_dir());
        folders.truncate(self.limit());
        if folders.is_empty() {
            return Step::Say("Choose a folder on this computer".into());
        }
        Step::Close(self.answer(&folders), shown.folder.map(Path::to_owned))
    }

    fn open_files(&self, shown: &Shown<'_>) -> Step {
        let targets = shown.targets();
        let files: Vec<&PathBuf> = targets
            .iter()
            .filter(|item| !item.folder)
            .map(|item| &item.path)
            .take(self.limit())
            .collect();
        if files.is_empty() {
            // A folder alone is gone into, as everywhere else.
            return targets
                .first()
                .map_or(Step::Stay, |item| Step::Enter(item.path.clone()));
        }
        if shown.in_archive {
            let words = "Files inside an archive can't be handed over: extract them first";
            return Step::Say(words.into());
        }
        Step::Close(self.answer(files), shown.folder.map(Path::to_owned))
    }

    fn save_files(&self, shown: &Shown<'_>) -> Step {
        let folder = shown.selected_folders().next();
        let folder = folder.or_else(|| shown.folder.map(Path::to_owned));
        let Some(folder) = folder.filter(|_| !shown.in_archive) else {
            return Step::Say("Choose a folder on this computer to save in".into());
        };
        let names = self.pick.files.iter();
        let paths: Vec<PathBuf> = names.filter_map(|name| save_path(&folder, name)).collect();
        let there: Vec<&PathBuf> = paths.iter().filter(|path| is_there(path)).collect();
        let answer = self.answer(&paths);
        let message = match there.as_slice() {
            [] => return Step::Close(answer, Some(folder)),
            [one] => format!("“{}” is already there", words(one)),
            some => {
                let count = say::number(some.len() as u64);
                format!("{count} of these files are already there")
            }
        };
        Step::AskReplace {
            message,
            answer,
            folder,
        }
    }

    /// The file that is chosen, while the field has its name as it was put there. A tree or a flat
    /// list has files of the folders below too, and their names alone would mean others.
    fn meant<'a>(&self, shown: &Shown<'a>) -> Option<&'a Path> {
        let [one] = shown.selected else { return None };
        let name = one.path.file_name()?.to_string_lossy();
        let is_it = self.named_from.as_ref() == Some(&one.path) && name == self.name.as_str();
        is_it.then_some(&one.path)
    }

    /// Saves over the file that is chosen, or under the name in the field, in the folder shown or
    /// at a path typed there. The name of a folder goes into it; one that is taken asks first.
    fn save(&self, shown: &Shown<'_>) -> Step {
        let name = self.name.trim();
        if name.is_empty() {
            return Step::AskName;
        }
        let path = match (name.strip_prefix("~/"), shown.folder) {
            (Some(rest), _) => self.home.join(rest),
            (None, _) if Path::new(name).is_absolute() => name.into(),
            (None, Some(folder)) => match self.meant(shown) {
                Some(file) => file.to_owned(),
                None => folder.join(name),
            },
            (None, None) => {
                return Step::Say("Choose a folder on this computer to save in".into());
            }
        };
        if path.is_dir() {
            return Step::Enter(path);
        }
        let folder = path.parent().unwrap_or(&path).to_owned();
        if !folder.is_dir() {
            return Step::Say(format!(
                "There is no folder {}",
                maia_base::names::shown(&folder)
            ));
        }
        // "." and ".." at the end of what is there are folders, so this is a name to write to.
        if path.file_name().is_none() {
            return Step::AskName;
        }
        let answer = self.answer([&path]);
        if is_there(&path) {
            let place = shown.place_of(&folder);
            let place = place.map_or_else(String::new, |place| format!(", in “{place}”"));
            Step::AskReplace {
                message: format!("“{}” is already there{place}", words(&path)),
                answer,
                folder,
            }
        } else {
            Step::Close(answer, Some(folder))
        }
    }

    /// After [`Step::Enter`] the window is in another folder; the folder's name in the field
    /// has done its work. True when the cursor belongs in the field now.
    pub fn entered(&mut self) -> bool {
        let saving = self.pick.mode == Mode::Save;
        if saving {
            self.name.clear();
        }
        saving
    }

    /// Enter in the list. `None` when it does what it does in any window: folders open.
    pub fn enter(&mut self, shown: &Shown<'_>) -> Option<Step> {
        let targets = shown.targets();
        match self.pick.mode {
            Mode::Open if self.pick.directory => {}
            Mode::SaveFiles => {}
            Mode::Open => {
                if targets.iter().all(|item| item.folder) {
                    return None;
                }
            }
            Mode::Save => match targets {
                [one] if one.folder => return None,
                [one] => {
                    self.take_name(one);
                    let selected = targets;
                    return Some(self.go(&Shown { selected, ..*shown }));
                }
                _ => {}
            },
        }
        Some(self.go(shown))
    }

    /// A double click on `item`, which is selected then: a file is picked, or names the file
    /// to save. `None` for a folder, which opens as in any window.
    pub fn activate(&mut self, item: &Item, shown: &Shown<'_>) -> Option<Step> {
        if item.folder {
            return None;
        }
        let shown = Shown {
            selected: std::slice::from_ref(item),
            ..*shown
        };
        Some(match self.pick.mode {
            Mode::Open if !self.pick.directory => self.go(&shown),
            Mode::Save => {
                self.take_name(item);
                self.go(&shown)
            }
            _ => Step::Stay,
        })
    }

    /// What accepting would answer, for the bar of a dialog that opens, and whether there is
    /// anything to accept. Goes once over the selection and copies only the name it shows.
    pub fn summary(&self, shown: &Shown<'_>) -> (String, bool) {
        let folders = self.pick.directory;
        let of = if folders {
            shown.selected
        } else {
            shown.targets()
        };
        let mut fitting = of.iter().filter(|item| item.folder == folders);
        let first = fitting.next();
        let count = usize::from(first.is_some()) + fitting.count();
        let text = match first {
            None if folders => shown.folder.map(words).unwrap_or_default(),
            None => String::new(),
            Some(first) if count == 1 || !self.pick.multiple => words(&first.path),
            Some(_) if folders => say::count(count, "folder", "folders"),
            Some(_) => say::count(count, "file", "files"),
        };
        (text, folders || !of.is_empty())
    }
}

/// Where a file that an application wants saved goes: in the folder the person picked, under
/// the last plain part of the name it suggests. The application may be locked in, and the name
/// is its to choose, so `../../.profile` and `/home/u/.bashrc` land in `folder` all the same.
/// `None` for a name without a plain part.
fn save_path(folder: &Path, name: &OsStr) -> Option<PathBuf> {
    last_part(name).map(|part| folder.join(part))
}

fn last_part(name: &OsStr) -> Option<&OsStr> {
    let mut plain = Path::new(name).components().filter_map(|part| match part {
        Component::Normal(part) => Some(part),
        _ => None,
    });
    plain.next_back()
}

/// Also for a link that leads nowhere: writing there would make a file somewhere else.
fn is_there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn words(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    maia_base::names::shown(name)
}

/// The folder in which the last dialog ended, as `memory` has it.
pub fn last_folder(memory: &Path) -> Option<PathBuf> {
    let bytes = read_start(memory, 8 << 10)?;
    let folder = PathBuf::from(from_bytes(bytes));
    folder.is_absolute().then_some(folder)
}

/// Remembers where a dialog ended. A convenience: nobody is told when it fails.
pub fn remember_folder(memory: &Path, folder: &Path) {
    let _ = write_whole(memory, folder.as_os_str().as_encoded_bytes());
}

#[cfg(test)]
mod tests;
