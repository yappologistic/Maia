//! Making an archive: its name, its kind, how hard to press and a password.

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_base::files::free_name;
use maia_base::tool::Tools;
use maia_ops::Task;
use maia_ops::archive::{Format, Level, Secret, can_lock, can_make, stem};
use maia_ui::{
    Button, Dialog as Sheet, Kind, Look, Segments, TextField, icons, secret_field, style, words,
};
use rune::{Cx, El, SecretInput, TextEdit, Tx};

use super::common::{labelled, name, true_name};
use super::secret_in;
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::engines::Engines;

const NAME: &str = "compress/name";
const PASSWORD: &str = "compress/password";
const AGAIN: &str = "compress/again";
/// What each does, in the order of [`Level::ALL`].
const LEVELS: [&str; Level::ALL.len()] = [
    "The quickest, for a bigger archive",
    "What the tools do when nobody says anything",
    "The slowest, for the smallest archive",
];
/// How wide the names of the fields are.
const SIDE: f32 = 72.0;

/// What a kind is good for.
fn good_for(format: Format) -> &'static str {
    match format {
        Format::Zip => {
            "Opens on every computer. A password locks what is in the files, not their names"
        }
        Format::TarGz => "Keeps permissions and links. Quick",
        Format::TarXz => "Keeps permissions and links. Smaller and slower",
        Format::Seven => "Small. A password locks the names too",
    }
}

struct Compress {
    sources: Vec<PathBuf>,
    into: PathBuf,
    name: TextEdit,
    /// What the archive will be called: another name when this one is taken.
    to: PathBuf,
    format: Format,
    level: Level,
    password: SecretInput,
    again: SecretInput,
    /// The kinds that can be made here.
    formats: Vec<Format>,
    /// Those of them that can have a password.
    locked: Vec<Format>,
    /// Whether it is still to be asked if that name is free, and the answer to the last time.
    asks: bool,
    free: Option<Receiver<PathBuf>>,
    /// Whether the name is still the one that was given at first.
    is_first: bool,
    /// Two of the sources have this name, and only one of them could be in the archive.
    twice: Option<String>,
}

impl Compress {
    fn new(sources: Vec<PathBuf>, into: PathBuf, format: Format, is_folder: bool) -> Self {
        let first = match sources.as_slice() {
            // One is called after itself: "photo.png" makes "photo.zip".
            [one] if !is_folder => {
                let stem = one.file_stem().unwrap_or_default();
                stem.to_string_lossy().into_owned()
            }
            [one] => true_name(one).into_owned(),
            _ => "Archive".to_owned(),
        };
        let to = into.join(format!("{first}{}", format.ending()));
        let edit = first_name(&to, format);
        let mut seen = HashSet::new();
        let twice = sources.iter().find(|path| !seen.insert(path.file_name()));
        let twice = twice.map(|path| name(path));
        Self {
            sources,
            into,
            name: edit,
            to,
            asks: true,
            free: None,
            is_first: true,
            format,
            level: Level::default(),
            password: SecretInput::empty(),
            again: SecretInput::empty(),
            formats: Vec::new(),
            locked: Vec::new(),
            twice,
        }
    }

    /// The name without the ending of its kind.
    fn stem(&self) -> String {
        let typed = self.name.text.trim();
        match Format::of(typed) {
            Some(_) => stem(typed.as_ref()).to_string_lossy().into_owned(),
            None => typed.trim_end_matches('.').to_owned(),
        }
    }

    /// The name was changed: an ending that is typed chooses the kind.
    fn named(&mut self) {
        let typed = Format::of(self.name.text.trim());
        if let Some(format) = typed.filter(|format| self.formats.contains(format)) {
            self.format = format;
        }
        let name = format!("{}{}", self.stem(), self.format.ending());
        self.to = self.into.join(name);
        self.asks = self.name_trouble().is_none();
        self.is_first = false;
    }

    /// Takes in which name is free, and asks again when it is another one by now. One question at
    /// a time: a disk may take long.
    fn poll_free(&mut self, engines: &Engines) -> News {
        let mut news = News::None;
        if let Some(answer) = &self.free {
            let answer = answer.try_recv();
            if answer == Err(TryRecvError::Empty) {
                return News::None;
            }
            self.free = None;
            if let Some(to) = answer.ok().filter(|to| !self.asks && *to != self.to) {
                if self.is_first && self.name.text == true_name(&self.to) {
                    self.name = first_name(&to, self.format);
                }
                self.to = to;
                news = News::Some;
            }
        }
        if std::mem::take(&mut self.asks)
            && let Some(name) = self.to.file_name().map(ToOwned::to_owned)
        {
            let into = self.into.clone();
            self.free = Some(engines.errand(move || free_name(&into, &name)));
        }
        news
    }

    fn turn_into(&mut self, format: Format) {
        let stem = self.stem();
        self.format = format;
        self.name = TextEdit::new(format!("{stem}{}", format.ending()));
        self.named();
    }

    fn locks(&self) -> bool {
        self.locked.contains(&self.format)
    }

    fn name_trouble(&self) -> Option<String> {
        let stem = self.stem();
        crate::rename::wrong_name(if stem.is_empty() { "" } else { &self.name.text })
    }

    /// Why it cannot be made yet; the words are empty when that goes without saying.
    fn trouble(&self) -> Option<String> {
        if let Some(why) = self.name_trouble() {
            return Some(why);
        }
        if let Some(name) = &self.twice {
            return Some(format!(
                "Two of these are called “{name}”, and only one can be in an archive."
            ));
        }
        if self.locks() && !self.password.is_empty() {
            if self.again.is_empty() {
                return Some(String::new());
            }
            if !self.password.ct_eq(&self.again) {
                return Some("The two passwords are not the same.".into());
            }
        }
        None
    }

    fn password_row(&self, app: &App) -> El {
        let look = &app.look;
        if !self.locks() {
            let why = if self.format.takes_password() {
                let kind = self.format.label();
                format!("To lock a {kind} archive, 7z has to be installed.")
            } else {
                "Only Zip and 7-Zip archives can have one.".to_owned()
            };
            let why = words(why, style::TEXT, look.colors.quiet)
                .min_h(style::HIGH)
                .py(5.0);
            return labelled(look, "Password", SIDE, why);
        }
        let field = secret_field(
            look,
            PASSWORD,
            &self.password,
            ["Password", "None"],
            false,
            |app: &mut App| secret_in(app, |it: &mut Self| &mut it.password),
            |app: &mut App, tx: &mut Tx| app.compress_now(tx),
        );
        labelled(look, "Password", SIDE, field)
    }
}

/// The name of `to`, chosen but for its ending.
fn first_name(to: &Path, format: Format) -> TextEdit {
    let shown = name(to);
    let mut edit = TextEdit::new(&shown);
    (edit.anchor, edit.focus) = (0, shown.len().saturating_sub(format.ending().len()));
    edit
}

/// The parts of the dialog.
impl Compress {
    fn name_field(&self, look: &Look) -> El {
        TextField::new(look, NAME, &self.name, "Name")
            .wrong(self.name_trouble().is_some())
            .el(
                |app: &mut App| app.field_in(|it: &mut Self| &mut it.name),
                |app: &mut App, _: &mut Tx| {
                    if let Some(it) = app.dialog_as::<Self>() {
                        it.named();
                    }
                },
                |app: &mut App, tx: &mut Tx| app.compress_now(tx),
            )
    }

    fn formats(&self, look: &Look) -> El {
        Segments::new(
            look,
            "compress/format",
            "Format",
            self.formats.iter().map(|format| format.label()),
            self.formats
                .iter()
                .position(|it| *it == self.format)
                .unwrap_or(0),
        )
        .does(self.formats.iter().copied().map(good_for))
        .fills()
        .el(|app: &mut App, at, _| {
            if let Some(it) = app.dialog_as::<Self>()
                && let Some(format) = it.formats.get(at).copied()
            {
                it.turn_into(format);
            }
        })
    }

    fn levels(&self, look: &Look) -> El {
        Segments::new(
            look,
            "compress/level",
            "Size",
            Level::ALL.map(Level::label),
            Level::ALL
                .iter()
                .position(|it| *it == self.level)
                .unwrap_or(1),
        )
        .does(LEVELS)
        .fills()
        .el(|app: &mut App, at, _| {
            if let Some((it, level)) = app.dialog_as::<Self>().zip(Level::ALL.get(at)) {
                it.level = *level;
            }
        })
    }

    /// The password once more, as nobody sees what is typed.
    fn again(&self, look: &Look) -> Option<El> {
        (self.locks() && !self.password.is_empty()).then(|| {
            let field = secret_field(
                look,
                AGAIN,
                &self.again,
                ["Password again", "The same again"],
                false,
                |app: &mut App| secret_in(app, |it: &mut Self| &mut it.again),
                |app: &mut App, tx: &mut Tx| app.compress_now(tx),
            );
            labelled(look, "", SIDE, field)
        })
    }

    /// What is wrong, or what the archive will be called when that is not what was typed.
    fn said(&self, look: &Look) -> Option<El> {
        let c = &look.colors;
        let mut said = self.trouble().map(|why| (why, c.danger));
        if said.is_none() && self.to.file_name() != Some(self.name.text.trim().as_ref()) {
            let told = format!("It will be called “{}”.", name(&self.to));
            said = Some((told, c.quiet));
        }
        let said = said.filter(|(words, _)| !words.is_empty());
        said.map(|(why, ink)| labelled(look, "", SIDE, words(why, style::TEXT, ink)))
    }
}

impl Dialog for Compress {
    fn poll(&mut self, app: &mut App, _: &mut Tx) -> News {
        self.poll_free(&app.engines)
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.asks || self.free.is_some()
    }

    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let what = match self.sources.as_slice() {
            [one] => format!("Compress “{}”", name(one)),
            many => format!("Compress {} items", many.len()),
        };
        let rows = [
            labelled(look, "Name", SIDE, self.name_field(look)),
            labelled(look, "Format", SIDE, self.formats(look)),
            labelled(look, "Level", SIDE, self.levels(look)),
            self.password_row(app),
        ];
        Sheet::new(look, "compress", what)
            .icon(&icons::PACKAGE)
            .width(440.0)
            .body(
                rows.into_iter()
                    .chain(self.again(look))
                    .chain(self.said(look)),
            )
            .foot([
                Button::new(look, "compress/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "compress/yes", "Compress")
                    .kind(Kind::Main)
                    .off(self.trouble().is_some())
                    .on_press(|app: &mut App, tx: &mut Tx| app.compress_now(tx))
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }
}

impl App {
    /// Asks how what is chosen is compressed. With `locked` the password comes first.
    pub(super) fn compress(&mut self, format: Format, locked: bool, tx: &mut Tx) {
        if !self.has_archives() {
            return;
        }
        let Some(sources) = self.chosen_on_disk("Choose what to compress first") else {
            return;
        };
        let into = match sources.first().and_then(|first| first.parent()) {
            // In a list of what is in all folders below, beside the first.
            Some(folder) if self.tab().smart.is_some() => folder.to_path_buf(),
            _ => self.tab().path.clone(),
        };
        self.open_compress(sources, into, format);
        tx.focus_when_shown(if locked { PASSWORD } else { NAME }, false);
    }

    /// Opens the dialog for `sources`.
    pub fn open_compress(&mut self, sources: Vec<PathBuf>, into: PathBuf, format: Format) {
        let first = sources.first();
        let is_folder = first.and_then(|path| self.kind_here(path)) == Some(true);
        let mut dialog = Compress::new(sources, into, format, is_folder);
        dialog.level = self.files.level;
        let tools = &self.engines.around.tools;
        let formats = |fits: fn(Format, &Tools) -> bool| {
            let formats = Format::ALL.into_iter().filter(|it| fits(*it, tools));
            formats.collect::<Vec<_>>()
        };
        (dialog.formats, dialog.locked) = (formats(can_make), formats(can_lock));
        self.show(dialog);
    }

    fn compress_now(&mut self, tx: &mut Tx) {
        let Some(open) = self.dialog_as::<Compress>() else {
            return;
        };
        if open.trouble().is_some() {
            if !open.password.is_empty() && open.again.is_empty() {
                tx.focus(AGAIN, true);
            }
            return;
        }
        let password = if open.locks() && !open.password.is_empty() {
            let secret = open.password.expose_secret(Secret::new);
            if secret.is_none() {
                return self.notices.complain("A password is one line");
            }
            secret
        } else {
            None
        };
        let (sources, to, level) = (
            std::mem::take(&mut open.sources),
            open.to.clone(),
            open.level,
        );
        self.files.level = level;
        self.close_dialog();
        let done = format!("Made {}", name(&to));
        self.start(
            Task::Compress {
                sources,
                to,
                level,
                password,
            },
            Some(done),
        );
    }
}
