//! How Search Everywhere looks.

use maia_base::say;
use maia_find::meaning::{MODEL, Phase, is_picture, terms};
use maia_ui::{Button, Finder, Kind, TextField, icons, line, meter, spinner, style, words};
use rune::{Color, Cx, El, Mods, Span, Tx};

use super::{Everywhere, LIST, Line};
use crate::app::App;
use crate::dialog::News;
use crate::find::rows::{self, EDGE, ONE, hints, nothing, row, rows, status};
use crate::find::{name_of, short};

const HEAD: f32 = 28.0;
/// A name with two lines of what is in the file.
const TALL: f32 = 70.0;
/// The height the list has room for, whatever is in it: the sheet does not jump while one types.
const ROOM: f32 = 420.0;
/// Letters of a passage before the first word that was asked for.
const LEAD: usize = 30;

pub(super) fn view(it: &Everywhere, app: &App, cx: &mut Cx<App>) -> El {
    let look = &app.look;
    let hint = if app.settings.semantic_search {
        "Search by name, or describe what you are looking for…"
    } else {
        "Search files and folders by name…"
    };
    let count = it.lines.len();
    let field = TextField::new(look, "everywhere/field", &it.typed, "Search everywhere")
        .hint(hint)
        .icon(&icons::SEARCH)
        .bare()
        .large()
        .follows(rows::lead(LIST, count, it.at))
        .el(
            |app: &mut App| app.field_in(|it: &mut Everywhere| &mut it.typed),
            rows::on(|it: &mut Everywhere, app, tx| {
                it.changed(app, tx);
                News::Some
            }),
            |_: &mut App, _: &mut Tx| {},
        );
    let list = if count > 0 {
        rows(LIST, count, high, one)
    } else if it.asked().is_empty() {
        rune::el()
    } else {
        nothing(look, empty_words(it, app))
    };
    let keys: [(&[&str], &str); 2] = [(&["Enter"], "Show"), (&["Ctrl", "Enter"], "New tab")];
    Finder::new(look, "everywhere", "Search Everywhere", field)
        .width(680.0)
        .height(52.0 + 37.0 + ROOM)
        .body(
            std::iter::once(rune::col().w_full().grow(1.0).min_h(0.0).child(list))
                .chain(note(it, app)),
        )
        .foot([status(look, told(it, app))])
        .foot(hints(look, rows::wide(cx), &keys))
        .el(|app: &mut App, _: &mut Tx| app.close_dialog())
}

fn empty_words(it: &Everywhere, app: &App) -> &'static str {
    if it.names.walking() {
        "Nothing by that name so far"
    } else if it.answered == it.asked() && app.meaning().is_some() {
        "Nothing by that name, and nothing that stands out by meaning"
    } else {
        "Nothing by that name"
    }
}

/// The line at the foot: how much was looked through.
fn told(it: &Everywhere, app: &App) -> String {
    let names = say::number(it.names.len() as u64);
    let names = if it.names.walking() {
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
        None if it.asked().is_empty() => (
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
        Some(Phase::Fetching { done, total }) => {
            let text = Phase::Fetching { done, total }.text();
            #[expect(clippy::cast_precision_loss, reason = "a bar is a few hundred points")]
            let share = if total == 0 {
                0.0
            } else {
                done as f32 / total as f32
            };
            let bar = rune::col()
                .grow(1.0)
                .gap(6.0)
                .child(line(text, style::META, c.quiet))
                .child(meter(look, share, c.accent));
            (rune::icon(&icons::DOWNLOAD, 16.0).color(c.quiet), bar, None)
        }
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

fn high(app: &App, at: usize) -> f32 {
    let line = app
        .dialog_ref::<Everywhere>()
        .and_then(|it| it.lines.get(at));
    match line {
        Some(Line::Head(_)) => HEAD,
        Some(Line::Meant(_)) => TALL,
        _ => ONE,
    }
}

fn one(app: &App, at: usize) -> El {
    let Some(it) = app.dialog_ref::<Everywhere>() else {
        return rune::el();
    };
    let look = &app.look;
    let c = &look.colors;
    let here = at == it.at;
    let (ink, faint) = rows::inks(look, here);
    let el = match it.lines.get(at) {
        Some(Line::Head(name)) => {
            return rune::row()
                .h(HEAD)
                .px(10.0)
                .pb(4.0)
                .items_end()
                .child(line(*name, style::HEAD, c.quiet).role("heading"));
        }
        Some(Line::Weak(count)) => {
            let label = format!(
                "Show {}",
                say::count(*count, "weaker match", "weaker matches")
            );
            row(look, ONE, here)
                .child(rune::icon(&icons::CHEVRON_DOWN, 16.0).color(faint))
                .child(line(label, style::TEXT, ink))
        }
        Some(Line::Recent(at)) => match it.recent.get(*at) {
            Some(path) => place(app, path, false, "", here),
            None => return rune::el(),
        },
        Some(Line::Name(at)) => match it.named.get(*at) {
            Some(found) => place(app, &found.path, found.folder, it.asked(), here),
            None => return rune::el(),
        },
        Some(Line::Meant(at)) => match it.hits.get(*at) {
            Some(hit) => meant(app, it, hit, here),
            None => return rune::el(),
        },
        None => return rune::el(),
    };
    el.on_press(rows::on(move |it: &mut Everywhere, app, _| {
        it.choose(app, at, false)
    }))
    .on_press_with(
        Mods::CTRL,
        rows::on(move |it: &mut Everywhere, app, _| it.choose(app, at, true)),
    )
}

/// A file or folder: its sign, its name and where it is.
fn place(app: &App, path: &std::path::Path, folder: bool, typed: &str, here: bool) -> El {
    let look = &app.look;
    let (ink, faint) = rows::inks(look, here);
    let above = path.parent().unwrap_or(path);
    let above = short(above, &app.engines.around.folders.home);
    row(look, ONE, here)
        .child(rows::sign(look, path, folder, 16.0))
        .child(rows::found(look, &name_of(path), typed, style::TEXT, ink).max_w(400.0))
        .child(
            line(above, style::META, faint)
                .truncate_middle()
                .shrink()
                .min_w(0.0),
        )
}

fn meant(app: &App, it: &Everywhere, hit: &maia_find::meaning::Hit, here: bool) -> El {
    let look = &app.look;
    let (ink, faint) = rows::inks(look, here);
    let above = hit.path.parent().unwrap_or(&hit.path);
    let head = rune::row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(line(name_of(&hit.path), style::LABEL, ink).max_w(360.0))
        .child(
            line(app.short(above), style::META, faint)
                .truncate_middle()
                .shrink()
                .min_w(0.0),
        );
    let picture = is_picture(&hit.path);
    let (text, marks) = if picture {
        ("Picture".to_owned(), Vec::new())
    } else {
        around(
            &hit.passage,
            &terms(it.asked()),
            if here { ink } else { look.colors.ink },
        )
    };
    let passage = rune::rich(text, marks)
        .font(style::META)
        .color(faint)
        .wrap()
        .max_lines(2);
    row(look, TALL, here)
        .items_start()
        .pt(EDGE + 1.0)
        .child(rows::sign(look, &hit.path, false, 16.0).mt(1.0))
        .child(
            rune::col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(head)
                .child(passage),
        )
}

/// The passage from a little before the first word asked for, with those words marked.
fn around(passage: &str, asked: &[String], ink: Color) -> (String, Vec<Span>) {
    let flat = passage.split_whitespace().collect::<Vec<_>>().join(" ");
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
        let (text, _) = around("İstanbul RENT ıİ", &asked, Color::BLACK);
        assert_eq!(text, "İstanbul RENT ıİ");
    }
}
