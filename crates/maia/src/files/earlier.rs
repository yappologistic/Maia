//! Paste from Earlier: what was copied or cut before the last time, to be pasted again. It is
//! remembered while the window is open and no longer.

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use maia_base::names::shown;
use maia_base::{say, time};
use maia_ops::Conflict;
use maia_ui::{badge, icons, line, style};
use rune::{El, Icon, Key, KeyEvent, Mods, Tx};

use super::common::name;
use crate::app::App;
use crate::dialog::News;
use crate::finder::{self, Finder, Finds, How, Row, Shown};
use crate::palette::Typed;

/// Sets remembered: as many as there are digits to press.
const KEPT: usize = 9;

/// What was copied or cut at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Set {
    paths: Vec<PathBuf>,
    cut: bool,
    /// How many of them are folders.
    folders: usize,
    /// The folder they were in.
    from: PathBuf,
    /// When, in seconds since 1970.
    at: i64,
}

impl Set {
    /// "4 files", "1 folder", "3 items".
    fn count(&self) -> String {
        let all = self.paths.len();
        match self.folders {
            0 => say::count(all, "file", "files"),
            some if some == all => say::count(all, "folder", "folders"),
            _ => say::count(all, "item", "items"),
        }
    }

    /// "a.jpg, b.jpg and 2 more".
    fn names(&self) -> String {
        let first: Vec<String> = self.paths.iter().take(3).map(|path| name(path)).collect();
        let names = first.join(", ");
        match self.paths.len().saturating_sub(3) {
            0 => names,
            more => format!("{names} and {more} more"),
        }
    }
}

impl App {
    /// Remembers what was just copied or cut. The same again is not kept twice.
    pub fn note_copied(&mut self, paths: &[PathBuf], cut: bool) {
        let tab = self.tab();
        let folders = tab
            .choice
            .targets(&tab.view)
            .iter()
            .filter(|id| tab.item(**id).is_some_and(|item| item.is_folder()))
            .count();
        let set = Set {
            paths: paths.to_vec(),
            cut,
            folders,
            from: tab.path.clone(),
            at: time::now(),
        };
        let sets = &mut self.files.copied;
        sets.retain(|known| known.paths != set.paths);
        sets.insert(0, set);
        sets.truncate(KEPT);
    }

    /// What was cut is moved once: there is nothing left to paste again.
    pub fn forget_cut(&mut self, paths: &[PathBuf]) {
        self.files
            .copied
            .retain(|set| !(set.cut && set.paths == paths));
    }

    /// What was copied or cut here and `is_it`, and whether it was cut.
    pub fn copied_here(
        &self,
        is_it: impl Fn(&[PathBuf], bool) -> bool,
    ) -> Option<(Vec<PathBuf>, bool)> {
        let mut sets = self.files.copied.iter();
        let set = sets.find(|set| is_it(&set.paths, set.cut))?;
        Some((set.paths.clone(), set.cut))
    }

    /// Whether anything was copied that can be pasted again.
    pub fn has_earlier(&self) -> bool {
        !self.files.copied.is_empty()
    }

    /// Shows what was copied earlier.
    pub(super) fn show_earlier(&mut self) {
        if !self.has_earlier() {
            return self.notices.say("Nothing was copied yet");
        }
        if !self.tab().is_real() {
            return self.notices.say("Go to a folder to paste into first");
        }
        let finder = Finder::new(Earlier::default(), self);
        self.show(finder);
    }
}

/// The list of what was copied.
#[derive(Default)]
struct Earlier {
    sets: Vec<Set>,
}

impl Earlier {
    fn paste(&self, app: &mut App, at: usize) -> News {
        let Some(set) = self.sets.get(at).cloned() else {
            return News::None;
        };
        let into = app.paste_place().for_files(&set.paths);
        if set.cut {
            app.forget_cut(&set.paths);
            app.underway.cut.retain(|path| !set.paths.contains(path));
        }
        app.transfer(set.paths, into, set.cut, Conflict::Ask);
        News::Close
    }
}

/// The last two folders of `path`: they say well enough where it is.
fn end_of(path: &Path) -> String {
    let short = maia_base::paths::short(path);
    let parts: Vec<_> = Path::new(&short).components().collect();
    match parts.as_slice() {
        [.., one, two] if parts.len() > 2 => {
            let end: PathBuf = [one, two].into_iter().collect();
            shown(end)
        }
        _ => short,
    }
}

impl Finds for Earlier {
    const KEY: &'static str = "earlier";
    const WIDTH: f32 = 560.0;

    fn high(&self, _: usize) -> f32 {
        52.0
    }

    fn label(&self) -> String {
        "Find what was copied".into()
    }

    fn title(&self) -> Option<String> {
        Some("Paste from Earlier".into())
    }

    fn icon(&self) -> &'static Icon {
        &icons::CLIPBOARD_PASTE
    }

    fn count(&self) -> usize {
        self.sets.len()
    }

    fn id(&self, at: usize) -> String {
        at.to_string()
    }

    fn row(&self, app: &App, at: usize, shown: Shown<'_>) -> Row {
        let inks = shown.inks;
        let look = &app.look.at_found_row(shown.marked);
        let Some(set) = self.sets.get(at) else {
            return Row::new("", Vec::new());
        };
        let ago = time::ago(set.at, time::now());
        let title = format!("{} from {}", set.count(), end_of(&set.from));
        let way = if set.cut { "Cut" } else { "Copied" };
        let label = format!("{}. {title}, {way} {ago}: {}", at + 1, set.names());
        let words = rune::col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .child(line(title, style::TEXT, inks.name))
            .child(line(set.names(), style::META, inks.more));
        let digit = badge(look, (at + 1).to_string(), inks.more).w(22.0);
        let cut = set.cut.then(|| badge(look, "Cut", inks.more));
        let ago = line(ago, style::META, inks.more);
        Row::new(
            label,
            [digit, words].into_iter().chain(cut).chain([ago]).collect(),
        )
    }

    fn typed(&mut self, app: &mut App, text: &str) {
        let typed = Typed::new(text);
        let fits = |set: &&Set| {
            let names: Vec<String> = set.paths.iter().map(|path| name(path)).collect();
            names.iter().any(|name| typed.rank(name).is_some())
                || typed.rank(&end_of(&set.from)).is_some()
        };
        self.sets = app.files.copied.iter().filter(fits).cloned().collect();
    }

    fn choose(&mut self, app: &mut App, at: usize, _: How, _: &mut Tx) -> News {
        self.paste(app, at)
    }

    /// A digit pastes at once, while nothing is typed.
    fn key(&mut self, app: &mut App, _: Option<usize>, event: &KeyEvent, _: &mut Tx) -> News {
        let Key::Text(typed) = &event.key else {
            return News::None;
        };
        let all = self.sets.len() == app.files.copied.len();
        let digit = typed.parse::<usize>().ok().filter(|_| all);
        match digit.and_then(|digit| digit.checked_sub(1)) {
            Some(at) if event.mods == Mods::default() => self.paste(app, at),
            _ => News::None,
        }
    }

    fn nothing(&self, app: &App) -> El {
        finder::nothing(app, "Nothing that was copied has that in its name")
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("Enter", "Paste"),
            ("1–9", "Paste at once"),
            ("Esc", "Close"),
        ]
    }
}
