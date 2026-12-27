//! How Search Code looks.

use std::path::Path;

use maia_base::say;
use maia_find::code::{FileHits, Hit};
use maia_ui::{
    Finder, IconButton, Inks, Look, Segments, TextField, hint, icons, line, spinner, style, words,
};
use rune::{Color, Cx, El, Icon, Mods, Span, Tx};

use super::{Choice, Code, FIELD, FILES, LIST, Line};
use crate::app::App;
use crate::dialog::News;
use crate::files::sign;
use crate::find::name_of;
use crate::find::rows::{self, nothing, row, rows, status};
use crate::input::pointed;
use crate::keys;

const FILE: f32 = 34.0;
const CODE: f32 = 24.0;
const BESIDE: f32 = 20.0;
/// Before the lines around the next hit in a file.
const GAP: f32 = 8.0;
/// How wide the sheet is where there is room.
const WIDE: f32 = 920.0;
/// How wide a letter of code is, in all fonts about.
const LETTER: f32 = 7.6;
/// Room for the numbers of the lines.
const NUMBERS: f32 = 48.0;

/// A button for a choice: what it is, its key, sign, words and letter.
type Way = (
    Choice,
    &'static str,
    &'static Icon,
    &'static str,
    &'static str,
);

/// How the words are meant.
const MEANT: [Way; 3] = [
    (
        Choice::Case,
        "case",
        &icons::CASE_SENSITIVE,
        "Match Case",
        "C",
    ),
    (Choice::Word, "word", &icons::WHOLE_WORD, "Whole Words", "W"),
    (
        Choice::Regex,
        "regex",
        &icons::REGEX,
        "Regular Expression",
        "R",
    ),
];
/// What else is looked at.
const MORE: [Way; 2] = [
    (
        Choice::Todo,
        "todo",
        &icons::LIST_TODO,
        "Left to Do: TODO, FIXME, HACK, XXX",
        "T",
    ),
    (
        Choice::All,
        "all",
        &icons::EYE,
        "Ignored, Hidden and Binary Files Too",
        "A",
    ),
];

/// A window narrower than this has room for what two keys do beside what was found, or for none
/// under [`rows::NARROW`].
const CLOSE: f32 = 720.0;

pub(super) fn view(code: &Code, app: &App, cx: &mut Cx<App>) -> El {
    let look = &app.look;
    let keys: &[(&[&str], &str)] = &[
        (&["Enter"], "Edit"),
        (&["Ctrl", "Enter"], "Show"),
        (&["Ctrl", "Shift", "C"], "Copy place"),
    ];
    let wide = rows::wide(cx);
    let keys = keys.iter().take(match wide {
        ..rows::NARROW => 0,
        ..CLOSE => 2,
        _ => keys.len(),
    });
    let ways = MORE.map(|it| choice(app, code, it));
    let files = files(look, code);
    let bar: Vec<El> = if wide < rows::NARROW {
        // The files have a line of their own.
        let first = [place(look, code), rune::spacer()].into_iter().chain(ways);
        first.chain([files.w_full()]).collect()
    } else {
        let first = [place(look, code), files.grow(1.0).min_w(160.0)];
        first.into_iter().chain(ways).collect()
    };
    let busy = code
        .is_busy()
        .then(|| spinner(look, 14.0, look.colors.quiet));
    Finder::new(look, "code", "Search Code", searched(code, app))
        .width(WIDE)
        .most(560.0)
        .bar(bar)
        .body([found(code, app, letters(wide)).on_any_press(pointed)])
        .foot(busy)
        .foot([status(look, code.told(app))])
        .foot(keys.map(|(keys, does)| hint(look, keys, does)))
        .el(|app: &mut App, _: &mut Tx| app.close_dialog())
}

/// The letters of a line that are seen in a window so `wide`.
fn letters(wide: f32) -> usize {
    ((wide.min(WIDE) - 2.0 * NUMBERS) / LETTER) as usize
}

/// The field for what is looked for.
fn searched(code: &Code, app: &App) -> El {
    let hint = if code.query.todo {
        "Search in what is left to do…"
    } else {
        "Search code…"
    };
    TextField::new(&app.look, FIELD, &code.typed, "Search code")
        .hint(hint)
        .icon(&icons::CODE)
        .wrong(code.wrong.is_some())
        .bare()
        .large()
        .follows(rows::lead(LIST, code.lines.len(), code.at))
        .end(MEANT.map(|it| choice(app, code, it)))
        .el(
            |app: &mut App| app.field_in(|code: &mut Code| &mut code.typed),
            rows::on(|code: &mut Code, app, _| {
                code.start(app);
                News::Some
            }),
            |_: &mut App, _: &mut Tx| {},
        )
}

/// Where it is looked for.
fn place(look: &Look, code: &Code) -> El {
    Segments::new(
        look,
        "code/place",
        "Where to look",
        ["Project", "This Folder"],
        usize::from(!code.project),
    )
    .el(|app: &mut App, place, _: &mut Tx| {
        app.in_dialog::<Code>(|code, app| {
            if code.project == (place == 0) {
                return News::None;
            }
            code.switch(app, Choice::Project)
        });
    })
}

/// The field for the files that count.
fn files(look: &Look, code: &Code) -> El {
    TextField::new(look, FILES, &code.files, "In which files")
        .hint("All files: rust, *.toml, src/**, !tests/")
        .icon(&icons::FUNNEL)
        .el(
            |app: &mut App| app.field_in(|code: &mut Code| &mut code.files),
            rows::on(|code: &mut Code, app, _| {
                code.start(app);
                News::Some
            }),
            |_: &mut App, _: &mut Tx| {},
        )
}

/// What was found, or why there is nothing.
fn found(code: &Code, app: &App, letters: usize) -> El {
    let look = &app.look;
    let count = code.lines.len();
    if count > 0 {
        return rows(app, LIST, count, high, move |app, at| one(app, at, letters));
    }
    if let Some(why) = &code.wrong {
        let why = format!("Not a regular expression: {why}");
        let why = words(why, style::TEXT, look.colors.danger);
        return rune::row().w_full().px(18.0).py(16.0).child(why);
    }
    if code.search.is_none() {
        return nothing(
            look,
            if code.project {
                "Type what to look for in the files of the project"
            } else {
                "Type what to look for in this folder and those below"
            },
        );
    }
    if code.is_busy() || code.old {
        return rune::el();
    }
    nothing(look, "Nothing found")
}

fn choice(app: &App, code: &Code, (choice, key, icon, label, letter): Way) -> El {
    IconButton::new(&app.look, format!("code/{key}"), icon, label)
        .keys(vec![keys::SWITCH.into(), letter.into()])
        .on(code.is_on(choice))
        .on_press(rows::on(move |code: &mut Code, app, _| {
            code.switch(app, choice)
        }))
        .el()
}

fn high(app: &App, at: usize) -> f32 {
    let code = app.dialog_ref::<Code>();
    match code.and_then(|code| code.lines.get(at)) {
        Some(Line::File(_)) => FILE,
        Some(Line::Beside(_, hit, true)) if *hit > 0 => BESIDE + GAP,
        Some(Line::Beside(..)) => BESIDE,
        _ => CODE,
    }
}

fn one(app: &App, at: usize, letters: usize) -> El {
    let Some(code) = app.dialog_ref::<Code>() else {
        return rune::el();
    };
    let Some(line) = code.lines.get(at).copied() else {
        return rune::el();
    };
    let here = at == code.at;
    let file = match line {
        Line::File(file)
        | Line::Binary(file)
        | Line::More(file, _)
        | Line::Hit(file, _)
        | Line::Beside(file, ..) => file,
    };
    let Some(found) = code.found.get(file) else {
        return rune::el();
    };
    let c = &app.look.colors;
    let el = match line {
        Line::File(_) => return heading(app, code, file, found, here),
        Line::Hit(_, hit) => match found.hits.get(hit) {
            Some(hit) => hit_row(app, (code, found), hit, letters, here),
            None => return rune::el(),
        },
        Line::Beside(_, hit, before) => {
            let Some(hit) = found.hits.get(hit) else {
                return rune::el();
            };
            return beside(app, code, found, hit, before);
        }
        Line::Binary(_) => {
            let words = "A binary file: it matches, but has no lines to show";
            row(&app.look, CODE, here)
                .pl(NUMBERS + 10.0)
                .child(maia_ui::line(
                    words,
                    style::META,
                    app.look.colors.inks(here).more,
                ))
        }
        Line::More(_, more) => {
            let words = format!(
                "{} in this file",
                say::count(more, "more line", "more lines")
            );
            return rune::row()
                .h(CODE)
                .pl(NUMBERS + 20.0)
                .items_center()
                .child(maia_ui::line(words, style::META, c.quiet));
        }
    };
    el.on_press(rows::on(move |code: &mut Code, app, _| {
        code.choose(app, at, false)
    }))
    .on_press_with(
        Mods::CMD,
        rows::on(move |code: &mut Code, app, _| code.choose(app, at, true)),
    )
}

/// The name of a file, which folds what was found in it.
fn heading(app: &App, code: &Code, file: usize, found: &FileHits, here: bool) -> El {
    let look = &app.look;
    let open = !code.closed.contains(&found.path);
    let Inks {
        name: ink,
        more: faint,
        ..
    } = look.colors.inks(here);
    let folder = Path::new(&found.relative).parent().and_then(Path::to_str);
    let arrow = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let count = (!found.binary).then(|| {
        rune::text(say::number(found.total as u64))
            .font(style::META)
            .color(faint)
            .nowrap()
    });
    row(look, FILE, here)
        .role("button")
        .expanded(open)
        .child(rune::icon(arrow, 14.0).color(faint))
        .child(sign(look, &found.path, false, 16.0))
        .child(line(name_of(&found.path), style::LABEL, ink))
        .child(
            line(folder.unwrap_or_default(), style::META, faint)
                .truncate_middle()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .children(count)
        .on_press(rows::on(move |code: &mut Code, _, _| code.fold(file)))
}

fn number(at: u32, color: Color) -> El {
    rune::row().w(NUMBERS - 10.0).justify_end().child(
        rune::text(at.to_string())
            .font(style::META)
            .color(color)
            .nowrap(),
    )
}

fn hit_row(
    app: &App,
    (code, found): (&Code, &FileHits),
    hit: &Hit,
    letters: usize,
    here: bool,
) -> El {
    let look = &app.look;
    let c = &look.colors;
    let Inks {
        name: ink,
        more: faint,
        ..
    } = look.colors.inks(here);
    // Only so much of the line that what was found is seen.
    let from = match hit.spans.first() {
        Some((start, end)) if *end > letters => {
            let before = start.saturating_sub(letters / 3);
            hit.text.floor_char_boundary(before)
        }
        _ => 0,
    };
    let lead = if hit.cut.0 || from > 0 { "…" } else { "" };
    let tail = if hit.cut.1 { "…" } else { "" };
    let mut spans = if here {
        // The selection has its own ink, which these colours are not made for.
        Vec::new()
    } else {
        code.pen.spans(&c.code, &found.path, &hit.text)
    };
    let ground = c.accent.alpha(if c.dark { 0.34 } else { 0.22 });
    let marks = hit.spans.iter();
    spans.extend(marks.map(|(from, to)| Span::new(*from, *to).bg(ground, 2.0).weight(650.0)));
    let gone = from as u32;
    spans.retain(|span| span.end > gone);
    for span in &mut spans {
        span.start = span.start.max(gone) - gone + lead.len() as u32;
        span.end = span.end - gone + lead.len() as u32;
    }
    let seen = hit.text.get(from..).unwrap_or_default();
    let text = format!("{lead}{seen}{tail}");
    let shown = rune::rich(text, spans)
        .font(style::CODE)
        .color(ink)
        .truncate()
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    row(look, CODE, here)
        .gap(14.0)
        .child(number(hit.line, faint))
        .child(shown)
}

/// The line before a hit or after it, fainter.
fn beside(app: &App, code: &Code, found: &FileHits, hit: &Hit, before: bool) -> El {
    let c = &app.look.colors;
    let (at, text) = if before {
        (hit.line.saturating_sub(1), &hit.before)
    } else {
        (hit.line + 1, &hit.after)
    };
    let text = text.clone().unwrap_or_default();
    let spans = code.pen.spans(&c.code, &found.path, &text);
    let shown = rune::rich(text, spans)
        .font(style::CODE)
        .color(c.quiet)
        .truncate()
        .opacity(0.72)
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let first = found
        .hits
        .first()
        .is_some_and(|first| first.line == hit.line);
    rune::row()
        .h(if before && !first {
            BESIDE + GAP
        } else {
            BESIDE
        })
        .pt(if before && !first { GAP } else { 0.0 })
        .px(10.0)
        .gap(14.0)
        .items_center()
        .child(number(at, c.faint))
        .child(shown)
}
