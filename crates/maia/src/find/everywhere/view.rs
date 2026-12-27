//! How Search Everywhere looks.

use std::path::{Path, PathBuf};

use maia_base::say;
use maia_find::meaning::{Hit, MODEL, Phase, is_picture, terms};
use maia_ui::{Button, Inks, Kind, Look, icons, line, meter, spinner, style, words};
use rune::{Color, El, Span, Tx};

use super::{Everywhere, Line};
use crate::app::App;
use crate::dialog::News;
use crate::files::sign;
use crate::find::name_of;
use crate::find::rows;
use crate::finder::{self, Finds, HEAD, How, ROW, Row, Shown};

/// A name with two lines of what is in the file.
const TALL: f32 = 70.0;
/// Letters of a passage before the first word that was asked for.
const LEAD: usize = 30;

impl Finds for Everywhere {
    const KEY: &'static str = "everywhere";
    const WIDTH: f32 = 680.0;

    fn high(&self, at: usize) -> f32 {
        match self.lines.get(at) {
            Some(Line::Head(..)) => HEAD,
            Some(Line::Meant(_)) => TALL,
            _ => ROW,
        }
    }

    fn label(&self) -> String {
        "Search everywhere".into()
    }

    fn hint(&self, app: &App) -> String {
        if app.settings.semantic_search {
            "Search by name, or describe what you are looking for…".into()
        } else {
            "Search files and folders by name…".into()
        }
    }

    fn count(&self) -> usize {
        self.lines.len()
    }

    fn is_row(&self, at: usize) -> bool {
        !matches!(self.lines.get(at), Some(Line::Head(..)))
    }

    fn id(&self, at: usize) -> String {
        match self.lines.get(at) {
            Some(Line::Head(name, _)) => format!("head/{name}"),
            Some(Line::Recent(at)) => key(self.recent.get(*at)),
            Some(Line::Name(at)) => key(self.named.get(*at).map(|found| &found.path)),
            Some(Line::Meant(at)) => key(self.hits.get(*at).map(|hit| &hit.path)),
            Some(Line::Weak(_)) => "weak".into(),
            None => String::new(),
        }
    }

    fn row(&self, app: &App, at: usize, shown: Shown<'_>) -> Row {
        let inks = shown.inks;
        let row = match self.lines.get(at) {
            Some(Line::Head(name, count)) => Some(finder::heading(app, name, *count)),
            Some(Line::Weak(count)) => {
                let count = say::count(*count, "weaker match", "weaker matches");
                let label = format!("Show {count}");
                let sign = rune::icon(&icons::CHEVRON_DOWN, 16.0).color(inks.more);
                let words = line(label.clone(), style::TEXT, inks.name);
                Some(Row::new(label, vec![sign, words]))
            }
            Some(Line::Recent(at)) => {
                let path = self.recent.get(*at);
                path.map(|path| place(app, path, false, shown))
            }
            Some(Line::Name(at)) => {
                let found = self.named.get(*at);
                found.map(|found| place(app, &found.path, found.folder, shown))
            }
            Some(Line::Meant(at)) => {
                let hit = self.hits.get(*at);
                hit.map(|hit| meant(app, &self.text, hit, inks))
            }
            None => None,
        };
        row.unwrap_or_else(|| Row::new("", Vec::new()))
    }

    fn typed(&mut self, app: &mut App, text: &str) {
        self.ask(app, text);
    }

    fn choose(&mut self, app: &mut App, at: usize, how: How, _: &mut Tx) -> News {
        self.open(app, at, how)
    }

    fn poll(&mut self, app: &mut App, _: &mut Tx) -> News {
        News::when(self.take(app))
    }

    fn waits(&self) -> bool {
        if self.text.is_empty() {
            return self.looking.is_some();
        }
        // Names are found at once among those there are. By meaning the model is asked.
        let by_meaning = if self.asks {
            !self.hits.is_empty()
        } else {
            self.read > 0 && self.answered != self.text
        };
        self.named.is_empty() && (self.walking || by_meaning)
    }

    fn nothing(&self, app: &App) -> El {
        let words = if self.text.is_empty() {
            "Files that were opened lately are listed here"
        } else {
            empty_words(self, app)
        };
        finder::nothing(app, words)
    }

    fn note(&self, app: &App, _: Option<usize>) -> Option<El> {
        note(self, app)
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        vec![("Enter", "Show"), ("Ctrl+Enter", "New tab")]
    }

    fn about(&self, app: &App, _: Option<usize>) -> (String, bool) {
        (told(self, app), false)
    }
}

/// The key of the row of the file at `path`, which has one row.
fn key(path: Option<&PathBuf>) -> String {
    path.map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn empty_words(it: &Everywhere, app: &App) -> &'static str {
    if it.walking {
        "Nothing by that name so far"
    } else if it.answered == it.text && app.meaning().is_some() {
        "Nothing by that name, and nothing that stands out by meaning"
    } else {
        "Nothing by that name"
    }
}

/// The line at the foot: how much was looked through.
fn told(it: &Everywhere, app: &App) -> String {
    let names = say::number(it.seen as u64);
    let names = if it.walking {
        format!("{names} names so far")
    } else {
        format!("{names} names")
    };
    let Some(engine) = app.meaning() else {
        return names;
    };
    match engine.phase() {
        phase @ Phase::Reading { .. } => phase.text(),
        Phase::Ready => {
            let files = say::count(engine.index().files(), "file read", "files read");
            match engine.waiting() {
                0 => format!("{names} · {files}"),
                waiting => {
                    let pictures = say::count(waiting, "picture waits", "pictures wait");
                    format!("{names} · {files} · {pictures} for the charger")
                }
            }
        }
        _ => names,
    }
}

/// What search by meaning needs from the person, above the foot.
fn note(it: &Everywhere, app: &App) -> Option<El> {
    let look = &app.look;
    let c = &look.colors;
    let button = |key: &str, label: &str, kind: Kind, press: fn(&mut App)| {
        Button::new(look, format!("everywhere/{key}"), label)
            .kind(kind)
            .on_press(move |app: &mut App, _: &mut Tx| press(app))
            .el()
    };
    let again = || {
        button("again", "Try Again", Kind::Quiet, |app| {
            if let Some(engine) = app.meaning() {
                engine.look();
            }
        })
    };
    let plain = |text: String| words(text, style::TEXT, c.quiet).grow(1.0);
    let (sign, text, deed) = match app.meaning().map(maia_find::meaning::Meaning::phase) {
        // Said once, before anything is typed: names are what most people want.
        None if it.text.is_empty() => (
            rune::icon(&icons::SPARKLES, 16.0).color(c.quiet),
            plain(
                "Files can be found by what they are about too, with a model that runs on this \
                 computer."
                    .into(),
            ),
            Some(button("on", "Turn On", Kind::Quiet, |app| {
                app.settings.semantic_search = true;
                app.keep_settings();
            })),
        ),
        None => return None,
        Some(Phase::Checking) => (
            spinner(look, 16.0, c.quiet),
            plain(Phase::Checking.text()),
            None,
        ),
        Some(phase @ Phase::NotRunning) => (
            rune::icon(&icons::INFO, 16.0).color(c.quiet),
            plain(phase.text()),
            Some(again()),
        ),
        Some(phase @ Phase::NoModel) => (
            rune::icon(&icons::DOWNLOAD, 16.0).color(c.quiet),
            plain(phase.text()).help(MODEL),
            Some(button(
                "fetch",
                "Download, About 860 MB",
                Kind::Main,
                |app| {
                    if let Some(engine) = app.meaning() {
                        engine.fetch();
                    }
                },
            )),
        ),
        Some(phase @ Phase::Fetching { done, total }) => (
            rune::icon(&icons::DOWNLOAD, 16.0).color(c.quiet),
            fetching(look, phase.text(), done, total),
            None,
        ),
        Some(Phase::Failed(why)) => (
            rune::icon(&icons::TRIANGLE_ALERT, 16.0).color(c.danger),
            plain(why),
            Some(again()),
        ),
        Some(Phase::Reading { .. } | Phase::Ready) => {
            let why = it.wrong.clone()?;
            (
                rune::icon(&icons::TRIANGLE_ALERT, 16.0).color(c.danger),
                plain(why),
                None,
            )
        }
    };
    let strip = rune::row()
        .w_full()
        .min_h(48.0)
        .px(18.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .fill(c.stripe)
        .child(sign)
        .child(text)
        .children(deed);
    Some(strip)
}

/// How much of the model is here.
fn fetching(look: &Look, text: String, done: u64, total: u64) -> El {
    #[expect(clippy::cast_precision_loss, reason = "a bar is a few hundred points")]
    let share = if total == 0 {
        0.0
    } else {
        done as f32 / total as f32
    };
    rune::col()
        .grow(1.0)
        .gap(6.0)
        .child(line(text, style::META, look.colors.quiet))
        .child(meter(look, share, look.colors.accent))
}

/// A file or folder: its sign, its name and where it is.
fn place(app: &App, path: &Path, folder: bool, shown: Shown<'_>) -> Row {
    let inks = shown.inks;
    let name = name_of(path);
    let above = app.short(path.parent().unwrap_or(path));
    let label = format!("{name}, in {above}");
    let parts = vec![
        sign(&app.look, path, folder, 16.0),
        rows::found(&name, shown.typed, style::TEXT, inks).shrink(),
        line(above, style::META, inks.more)
            .truncate_middle()
            .shrink_by(4.0),
    ];
    Row::new(label, parts)
}

/// A file that is about what was asked for, with the words that say so.
fn meant(app: &App, asked: &str, hit: &Hit, inks: Inks) -> Row {
    let name = name_of(&hit.path);
    let above = app.short(hit.path.parent().unwrap_or(&hit.path));
    let head = rune::row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(line(name.clone(), style::LABEL, inks.name).max_w(360.0))
        .child(
            line(above.clone(), style::META, inks.more)
                .truncate_middle()
                .shrink()
                .min_w(0.0),
        );
    let (text, marks) = if is_picture(&hit.path) {
        ("Picture".to_owned(), Vec::new())
    } else {
        around(&hit.passage, &terms(asked), inks.name)
    };
    let label = format!("{name}, in {above}: {text}");
    let passage = rune::rich(text, marks)
        .font(style::META)
        .color(inks.more)
        .wrap()
        .max_lines(2);
    let words = rune::col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(head)
        .child(passage);
    let sign = sign(&app.look, &hit.path, false, 16.0);
    // The sign stays beside the name, however many lines are under that.
    let whole = rune::row()
        .grow(1.0)
        .min_w(0.0)
        .gap(10.0)
        .items_start()
        .child(sign.mt(1.0))
        .child(words);
    Row::new(label, vec![whole])
}

/// The passage from a little before the first word asked for, with those words marked.
fn around(passage: &str, asked: &[String], ink: Color) -> (String, Vec<Span>) {
    // The lines of a table and the signs in front of headings and lists are no words.
    let is_word = |word: &&str| word.contains(char::is_alphanumeric);
    let words: Vec<&str> = passage.split_whitespace().filter(is_word).collect();
    let flat = words.join(" ");
    let first = asked
        .iter()
        .filter_map(|word| find(&flat, word, 0))
        .map(|(from, _)| from)
        .min();
    let from = first.map_or(0, |at| flat.floor_char_boundary(at.saturating_sub(LEAD)));
    // From the start of a word.
    let from = match flat.get(from..).and_then(|rest| rest.find(' ')) {
        Some(space) if from > 0 && first.is_some_and(|first| from + space < first) => {
            from + space + 1
        }
        _ => from,
    };
    let mut text = if from > 0 {
        "…".to_owned()
    } else {
        String::new()
    };
    text.push_str(flat.get(from..).unwrap_or_default());
    let mut marks: Vec<(usize, usize)> = Vec::new();
    for word in asked {
        let mut at = 0;
        while let Some((from, to)) = find(&text, word, at) {
            marks.push((from, to));
            at = to;
        }
    }
    marks.sort_unstable();
    let mut end = 0;
    marks.retain(|(from, to)| {
        let apart = *from >= end;
        if apart {
            end = *to;
        }
        apart
    });
    let marks = marks.into_iter();
    let marks = marks.map(|(from, to)| Span::new(from, to).color(ink).weight(650.0));
    (text, marks.collect())
}

/// Where `word`, which is in lower case, is in `text` from the byte `from` on, in any case. Only
/// letters whose case is as long are found, so the place holds for `text` itself.
fn find(text: &str, word: &str, from: usize) -> Option<(usize, usize)> {
    if word.is_empty() {
        return None;
    }
    let rest = text.get(from..)?;
    let hit = rest.char_indices().find(|(at, _)| {
        rest.get(*at..*at + word.len())
            .is_some_and(|part| part == word || part.to_lowercase() == word)
    });
    hit.map(|(at, _)| (from + at, from + at + word.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passage_begins_a_little_before_what_was_asked_for() {
        let passage = "The first page is about\nthe weather and what one had for lunch. The \
                       Rent for the flat is paid by the month, the rent.";
        let asked = ["rent".to_owned(), "flat".to_owned()];
        let (text, marks) = around(passage, &asked, Color::BLACK);
        assert!(
            text.starts_with("…what one had for lunch. The Rent"),
            "{text}"
        );
        let marked: Vec<&str> = marks
            .iter()
            .map(|mark| text.get(mark.start as usize..mark.end as usize).unwrap())
            .collect();
        assert_eq!(marked, ["Rent", "flat", "rent"]);
        let (text, marks) = around("Short", &asked, Color::BLACK);
        assert_eq!((text.as_str(), marks.len()), ("Short", 0));
        let (text, _) = around("## Costs\n| Rent | 640 |\n|---|---|", &asked, Color::BLACK);
        assert_eq!(text, "Costs Rent 640");
        let (text, _) = around("İstanbul RENT ıİ", &asked, Color::BLACK);
        assert_eq!(text, "İstanbul RENT ıİ");
    }
}
