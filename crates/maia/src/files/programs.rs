//! Open With: the programs that open a file, all others, and any command that is typed. And what
//! is asked before a program in a list is run.

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::names::shown;
use maia_base::{can, paths, say};
use maia_desktop::action;
use maia_desktop::mime::{Application, Foreign, Shape, origins};
use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_media::icons::IconNames;
use maia_ui::{badge, found, icons, line, style, switch};
use rune::{El, Icon, Pixels, Tx};

use super::common::{name, true_name, what};
use crate::app::App;
use crate::ask::Ask;
use crate::dialog::News;
use crate::finder::{self, Finder, Finds, How, Row, Shown};
use crate::palette::Typed;

/// Endings of files that are run though they are of a kind that is otherwise looked at.
const SCRIPTS: [&[u8]; 11] = [
    b"sh",
    b"bash",
    b"zsh",
    b"fish",
    b"py",
    b"pl",
    b"rb",
    b"lua",
    b"js",
    b"php",
    b"appimage",
];

/// Whether opening `item` would run it. On drives of other systems every file is marked as a
/// program: photos and letters there are not taken for one.
pub fn runs(item: &Item<'_>) -> bool {
    let ending = item.extension();
    let is_script = || SCRIPTS.iter().any(|one| ending.eq_ignore_ascii_case(one));
    item.is_program()
        && (Kind::of_extension(ending) == Kind::Other || is_script())
        && ending != b"desktop"
}

/// A command as it is shown in a question: both its ends when it is long, as either may be what it
/// is about.
fn in_short(command: &str) -> String {
    const MOST: usize = 600;
    let letters = command.chars().count();
    if letters <= MOST {
        return command.to_owned();
    }
    let start: String = command.chars().take(MOST / 2).collect();
    let end: String = command.chars().skip(letters - MOST / 2).collect();
    let left = say::number((letters - MOST) as u64);
    format!("{start} … {left} letters more … {end}")
}

/// A line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    Head(&'static str, usize),
    Program {
        id: String,
        name: String,
        icon: String,
        /// Where it comes from, when others have its name.
        origin: Option<String>,
        usual: bool,
    },
    /// What is typed, as a command.
    Run(String),
    /// The list that the system itself has.
    Others,
}

/// The programs for some files.
struct Programs {
    files: Vec<PathBuf>,
    /// The type of the first of them, and what it is called.
    mime: String,
    kind: String,
    /// Whether what is chosen opens files of this type from now on.
    always: bool,
    /// Only that is asked; nothing is opened.
    only_sets: bool,
    lines: Vec<Line>,
}

impl Programs {
    fn look(&mut self, app: &App, text: &str) {
        let catalogue = &app.engines.catalogue;
        let all = catalogue.applications();
        let named = self.files.first().map(|file| true_name(file));
        let own = catalogue.programs_for(&named.unwrap_or_default());
        let usual = own.first().map(|it| it.id.clone());
        let typed = Typed::new(text);
        let others = all.all().iter().filter(|it| it.listed);
        let others = others.filter(|it| own.iter().all(|known| known.id != it.id));
        let programs: Vec<&Application> = own.iter().chain(others).collect();
        let origins = origins(&programs);
        let row = |(it, origin): (&&Application, &Option<String>)| {
            let rank = typed.rank(&it.name)?;
            let line = Line::Program {
                id: it.id.clone(),
                name: it.name.clone(),
                icon: it.icon.clone(),
                origin: origin.clone(),
                usual: usual.as_ref() == Some(&it.id),
            };
            Some((rank, line))
        };
        let group = |head: &'static str, mut rows: Vec<(i32, Line)>| {
            // Those that fit alike stay in their order.
            rows.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
            let head = (!rows.is_empty()).then_some(Line::Head(head, rows.len()));
            head.into_iter()
                .chain(rows.into_iter().map(|(_, line)| line))
                .collect::<Vec<_>>()
        };
        let mut all = programs.iter().zip(&origins);
        let own = all.by_ref().take(own.len()).filter_map(row).collect();
        let mut others: Vec<_> = all.filter_map(row).collect();
        others.sort_by_cached_key(|(_, line)| match line {
            Line::Program { name, .. } => name.to_lowercase(),
            _ => String::new(),
        });
        self.lines = group("For this type", own);
        self.lines.extend(group("Others", others));
        let command = text.trim();
        if !command.is_empty() && !self.only_sets {
            self.lines.push(Line::Run(command.to_owned()));
        }
        if can::LIST_OF_PROGRAMS && self.files.len() == 1 {
            self.lines.push(Line::Others);
        }
    }
}

impl Finds for Programs {
    const KEY: &'static str = "programs";
    const WIDTH: f32 = 560.0;

    fn label(&self) -> String {
        "Find a program, or type a command".into()
    }

    fn title(&self) -> Option<String> {
        if self.only_sets {
            return Some(format!("Always Open {} With", self.kind));
        }
        Some(match self.files.as_slice() {
            [one] => format!("Open “{}” With", name(one)),
            many => format!("Open {} With", what(many)),
        })
    }

    fn icon(&self) -> &'static Icon {
        &icons::EXTERNAL_LINK
    }

    fn count(&self) -> usize {
        self.lines.len()
    }

    fn is_row(&self, at: usize) -> bool {
        !matches!(self.lines.get(at), None | Some(Line::Head(..)))
    }

    fn id(&self, at: usize) -> String {
        match self.lines.get(at) {
            Some(Line::Head(name, _)) => format!("head/{name}"),
            Some(Line::Program { id, .. }) => id.clone(),
            Some(Line::Run(_)) => "command".into(),
            Some(Line::Others) => "others".into(),
            None => String::new(),
        }
    }

    fn row(&self, app: &App, at: usize, shown: Shown<'_>) -> Row {
        let Shown {
            typed,
            inks,
            marked,
            ..
        } = shown;
        let look = &app.look;
        let sign = |icon| rune::icon(icon, 16.0).color(inks.more).a11y_hidden();
        match self.lines.get(at) {
            Some(Line::Program {
                name,
                icon,
                origin,
                usual,
                ..
            }) => {
                let mark = usual.then(|| badge(&look.at_found_row(marked), "Usual", inks.more));
                let words = found(name, &Typed::new(typed).places(name), style::TEXT, inks);
                let icon = match app.program_icon(icon) {
                    Some(pixels) => rune::el().size(16.0, 16.0).pixels(&pixels).a11y_hidden(),
                    None => sign(&icons::APP_WINDOW),
                };
                let from = origin
                    .as_ref()
                    .map(|from| line(from, style::META, inks.more));
                let parts = [icon, words.grow(1.0).min_w(0.0)];
                let mut label = name.clone();
                for more in origin
                    .iter()
                    .map(String::as_str)
                    .chain(usual.then_some("usual"))
                {
                    label.push_str(", ");
                    label.push_str(more);
                }
                Row::new(label, parts.into_iter().chain(from).chain(mark).collect())
            }
            Some(Line::Run(command)) => {
                let label = format!("Run “{command}”");
                let words = line(label.clone(), style::TEXT, inks.name)
                    .grow(1.0)
                    .min_w(0.0);
                Row::new(label, vec![sign(&icons::TERMINAL), words])
            }
            Some(Line::Others) => {
                let label = "Choose Another Program…";
                let words = line(label, style::TEXT, inks.name).grow(1.0).min_w(0.0);
                Row::new(label, vec![sign(&icons::APP_WINDOW), words])
            }
            Some(Line::Head(name, count)) => finder::heading(app, name, *count),
            None => Row::new("", Vec::new()),
        }
    }

    fn typed(&mut self, app: &mut App, text: &str) {
        self.look(app, text);
    }

    fn choose(&mut self, app: &mut App, at: usize, _: How, _: &mut Tx) -> News {
        match self.lines.get(at).cloned() {
            Some(Line::Program { id, name, .. }) => {
                if self.always || self.only_sets {
                    app.always_open(&self.mime, &self.kind, id.clone(), name);
                }
                if !self.only_sets {
                    app.open_files_by(&id, self.files.clone());
                }
            }
            Some(Line::Run(command)) => app.run_on(command, self.files.clone()),
            Some(Line::Others) => app.choose_program(self.files.first()),
            _ => return News::None,
        }
        News::Close
    }

    fn end(&self, app: &App) -> Vec<El> {
        if self.only_sets || !can::SET_PROGRAMS {
            return Vec::new();
        }
        let look = &app.look;
        let label = format!("Always open {} with it", self.kind);
        let set = |app: &mut App, on, _: &mut Tx| {
            app.in_dialog(|finder: &mut Finder<Self>, _| {
                finder.kind.always = on;
                News::Some
            });
        };
        let always = switch(look, "programs/always", &label, self.always, set);
        vec![
            line("Always", style::META, look.colors.quiet).a11y_hidden(),
            look.told(always, &label, &[]).preserve_focus_on_press(true),
        ]
    }

    fn about(&self, _: &App, _: Option<usize>) -> (String, bool) {
        (self.kind.clone(), false)
    }

    fn nothing(&self, app: &App) -> El {
        finder::nothing(app, "No program is installed. Type a command to run")
    }
}

impl App {
    /// The icon of a program, by the name that the program gives it, as soon as it is there.
    pub fn program_icon(&self, name: &str) -> Option<Pixels> {
        let pictures = &self.engines.pictures;
        pictures.icon(&IconNames::one(name), 16.0)
    }

    /// Asks which program opens the files that are chosen.
    pub(super) fn open_with(&mut self) {
        if let Some(files) = self.files_on_disk("Choose files to open first") {
            self.open_these_with(files);
        }
    }

    /// Asks which program opens `files`.
    pub fn open_these_with(&mut self, files: Vec<PathBuf>) {
        if let Some(finder) = self.programs_for(files, false) {
            self.show(finder);
        }
    }

    /// Asks which program always opens files like this one, over the dialog that is open.
    pub(super) fn programs_over(&mut self, file: PathBuf) {
        if let Some(finder) = self.programs_for(vec![file], true) {
            self.show_over(finder);
        }
    }

    fn programs_for(&mut self, files: Vec<PathBuf>, only_sets: bool) -> Option<Finder<Programs>> {
        let first = files.first()?;
        let types = self.engines.catalogue.types();
        let named = true_name(first).into_owned();
        let programs = Programs {
            mime: types.of_name(&named, Shape::File).to_owned(),
            kind: types.label(&named, Shape::File).into_owned(),
            files,
            always: false,
            only_sets,
            lines: Vec::new(),
        };
        Some(Finder::new(programs, self))
    }

    /// Has files of a type open with the application `id` from now on.
    fn always_open(&mut self, mime: &str, kind: &str, id: String, name: String) {
        let catalogue = Arc::clone(&self.engines.catalogue);
        let (mime, kind) = (mime.to_owned(), kind.to_owned());
        self.write_then(
            format!("Having {name} open {kind}"),
            move || {
                let set = catalogue.always_open(&mime, &id);
                set.map_err(|error| say::error(&error))
            },
            move |app, set, _| match set {
                Ok(()) => app.notices.say(format!("{name} opens {kind} from now on")),
                Err(why) => app
                    .notices
                    .complain(format!("Couldn't choose {name} for {kind}: {why}")),
            },
        );
    }

    /// Has the system show its own list of programs for `file`.
    fn choose_program(&mut self, file: Option<&PathBuf>) {
        let Some(file) = file.cloned() else { return };
        let launcher = Arc::clone(&self.engines.launcher);
        self.launching.push(
            self.engines
                .errand(move || launcher.choose_program(&file).err()),
        );
    }

    /// Runs a command that was typed. The files go to its end, or where `%f` and `%F` are.
    fn run_on(&mut self, command: String, files: Vec<PathBuf>) {
        let whole = if command.contains('%') {
            command.clone()
        } else {
            format!("{command} %F")
        };
        let folder = files.first().map(|file| paths::above(file).to_path_buf());
        let folder = folder.unwrap_or_else(paths::home);
        let launcher = Arc::clone(&self.engines.launcher);
        self.launching.push(self.engines.errand(move || {
            let ran = action::run(&launcher, &whole, false, &folder, &files);
            ran.err()
                .map(|why| format!("Couldn't run {command}: {why}"))
        }));
    }

    /// A program was opened in a list: asks whether it is run, or only looked at.
    pub fn ask_run(&mut self, program: &Path) {
        let title = format!("Run “{}”?", name(program));
        let about = "It is a program, and can do anything that you can. Open shows what is in it.";
        let run = |in_terminal: bool| {
            let program = program.to_path_buf();
            move |app: &mut Self, _: &mut Tx| app.run_it(program.clone(), in_terminal)
        };
        let (file, other) = (program.to_path_buf(), program.to_path_buf());
        // Return has opened it, and a second one does not run it: what has run has run.
        let ask = Ask::new(&icons::TERMINAL, title, about)
            .wide()
            .danger()
            .answer("Open With…", move |app, _| {
                app.open_these_with(vec![other.clone()]);
            })
            .answer("Open", move |app, _| app.open_files(vec![file.clone()]))
            .answer("Run in Terminal", run(true))
            .answer("Run", run(false));
        self.show(ask);
    }

    /// Opens desktop entries: starts what is installed, and asks about each that is not.
    pub fn open_entries(&mut self, entries: Vec<PathBuf>) {
        for entry in entries {
            let launcher = Arc::clone(&self.engines.launcher);
            let file = entry.clone();
            self.later(
                move || match launcher.foreign(&file) {
                    Some(foreign) => Ok(foreign),
                    None => Err(launcher.open(&file, None).err()),
                },
                move |app, foreign, _| match foreign {
                    Ok(foreign) => app.ask_start(entry, foreign),
                    Err(Some(why)) => app.notices.complain(why),
                    Err(None) => {}
                },
            );
        }
    }

    fn ask_start(&mut self, entry: PathBuf, foreign: Foreign) {
        let title = format!("Run “{}”?", shown(&foreign.name));
        let about = format!(
            "“{}” starts a program that is not installed, which can do anything that you can: {}",
            name(&entry),
            in_short(&shown(&foreign.command))
        );
        let folder = paths::above(&entry).to_path_buf();
        // It comes a moment after it was asked for, so what is typed meanwhile does not run it.
        let ask = Ask::new(&icons::TERMINAL, title, about).wide().danger();
        self.show_next(
            ask.answer("Open With…", move |app, _| {
                app.open_these_with(vec![entry.clone()]);
            })
            .answer("Run", move |app, _| {
                let launcher = Arc::clone(&app.engines.launcher);
                let (foreign, folder) = (foreign.clone(), folder.clone());
                app.launching.push(app.engines.errand(move || {
                    launcher
                        .launch(&foreign.application, &[], Some(&folder), None)
                        .err()
                }));
            }),
        );
    }

    fn run_it(&mut self, program: PathBuf, in_terminal: bool) {
        let launcher = Arc::clone(&self.engines.launcher);
        self.launching.push(self.engines.errand(move || {
            let folder = paths::above(&program);
            let ran = if in_terminal {
                launcher.run_in_terminal(folder, &[program.clone().into()])
            } else {
                launcher.run_program(&program, &[])
            };
            let named = name(&program);
            ran.err().map(|why| format!("Couldn't run {named}: {why}"))
        }));
    }
}
