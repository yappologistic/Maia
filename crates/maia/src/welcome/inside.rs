//! What is in the made-up files: a picture, a table, some code, a text and a song, all of them
//! drawn.

use maia_ui::{Look, dot, line, style};
use rune::{Color, El, Shape};

/// What is in the file called `name`, for the pane beside the list, which has this
/// room. It ends with a whole line.
pub fn shown(look: &Look, name: &str, [wide, high]: [f32; 2]) -> El {
    match name.rsplit('.').next().unwrap_or_default() {
        "jpg" | "png" => whole(look, name, high),
        "csv" => table(look, high),
        "rs" => code(look, [wide, high]),
        "flac" => song(look),
        "zip" => said(look, "Packed. Open it to look inside"),
        _ => text(look, high),
    }
}

/// A view over the water, `wide` and `high`, in the colours of the theme and another one for each
/// `name`.
pub fn picture(look: &Look, name: &str, [wide, high]: [f32; 2]) -> El {
    let c = &look.colors;
    let hues = [
        c.accent,
        c.code.string,
        c.code.function,
        c.code.number,
        c.code.keyword,
    ];
    let of: usize = name.bytes().map(usize::from).sum();
    let hue = hues.get(of % hues.len()).copied().unwrap_or(c.accent);
    let tall = 0.2 + (of % 7) as f32 * 0.04;
    let (sky, sea) = (hue.mix(c.sheet, 0.62), hue.mix(c.desk, 0.12));
    let is_large = high > 40.0;
    let corner = look.corner(if is_large { style::CONTROL } else { 3.0 });
    rune::el()
        .size(wide, high)
        .radius(corner)
        .clip_rounded(corner)
        .fill(sky)
        .a11y_hidden()
        .shape_with(move |[wide, high], _| {
            let at = |points: &[[f32; 2]]| -> Vec<[f32; 2]> {
                let point = |[x, y]: &[f32; 2]| [x * wide, y * high];
                points.iter().map(point).collect()
            };
            let hill = [
                [0.0, 0.62],
                [0.24, tall + 0.1],
                [0.42, 0.5],
                [0.66, tall],
                [1.0, 0.6],
                [1.0, 1.0],
                [0.0, 1.0],
            ];
            let water = [[0.0, 0.66], [1.0, 0.66], [1.0, 1.0], [0.0, 1.0]];
            let view = Shape::new()
                .fill(at(&hill), sky.mix(sea, 0.45))
                .fill(at(&water), sea);
            if !is_large {
                return view;
            }
            let boat = [[0.36, 0.71], [0.62, 0.71], [0.58, 0.8], [0.4, 0.8]];
            let cabin = [[0.42, 0.62], [0.54, 0.62], [0.54, 0.71], [0.42, 0.71]];
            view.fill(at(&boat), Color::WHITE)
                .fill(at(&cabin), Color::WHITE.alpha(0.85))
        })
}

/// The lines, each with its height, that fit into `room` one below the other.
fn fitting(lines: impl IntoIterator<Item = (f32, El)>, mut room: f32) -> impl Iterator<Item = El> {
    lines.into_iter().map_while(move |(high, line)| {
        room -= high;
        (room >= 0.0).then_some(line)
    })
}

fn whole(look: &Look, name: &str, high: f32) -> El {
    let c = &look.colors;
    let told =
        ["4032 × 3024", "Taken 12 June"].map(|what| (22.0, line(what, style::META, c.quiet)));
    let tall = (high - 20.0).clamp(24.0, 140.0);
    let view = picture(look, name, [0.0, tall]).w_full();
    rune::col()
        .w_full()
        .padding(10.0)
        .gap(5.0)
        .child(view.mb(5.0))
        .children(fitting(told, high - 25.0 - tall))
}

fn said(look: &Look, words: &'static str) -> El {
    rune::col()
        .padding(14.0)
        .child(maia_ui::words(words, style::TEXT, look.colors.quiet))
}

/// Text of so much of the width, as a line that nobody has to read.
fn stroke(look: &Look, share: f32) -> El {
    rune::el()
        .w_frac(share)
        .h(5.0)
        .radius(look.corner(2.5))
        .fill(look.colors.faint)
}

fn text(look: &Look, high: f32) -> El {
    let c = &look.colors;
    let strokes = |of: [f32; 3]| of.map(|share| (14.0, stroke(look, share)));
    let points = ["Tickets", "Tent"].map(|what| {
        let row = rune::row()
            .h(16.0)
            .gap(8.0)
            .items_center()
            .child(dot(c.accent, 5.0))
            .child(line(what, style::META, c.ink));
        (25.0, row)
    });
    let title = (30.0, line("Our route", style::TITLE, c.ink));
    let part = (33.0, line("Day one", style::SECTION, c.ink).mt(6.0));
    let lines = std::iter::once(title)
        .chain(strokes([0.92, 0.8, 0.5]))
        .chain([part])
        .chain(strokes([0.85, 0.94, 0.6]))
        .chain(points);
    rune::col()
        .w_full()
        .padding(14.0)
        .gap(9.0)
        .children(fitting(lines, high - 19.0))
}

fn table(look: &Look, high: f32) -> El {
    let c = &look.colors;
    let rows = [
        ("What", "Euro"),
        ("Ferry", "184"),
        ("Tent", "96"),
        ("Food", "212"),
        ("Fuel", "140"),
    ];
    let rows = rows.into_iter().enumerate().map(|(at, (what, cost))| {
        let ink = if at == 0 { c.quiet } else { c.ink };
        let row = rune::row()
            .w_full()
            .h(28.0)
            .px(12.0)
            .items_center()
            .child(line(what, style::META, ink).grow(1.0))
            .child(line(cost, style::META, ink));
        (28.0, if at % 2 == 1 { row.fill(c.stripe) } else { row })
    });
    let rows = fitting(rows, high - 12.0);
    rune::col().w_full().py(6.0).children(rows)
}

/// How loud a song is, from its beginning to its end.
const LOUD: [f32; 24] = [
    0.2, 0.35, 0.3, 0.5, 0.7, 0.6, 0.8, 0.55, 0.65, 0.9, 1.0, 0.8, 0.7, 0.85, 0.6, 0.45, 0.6, 0.75,
    0.9, 0.7, 0.5, 0.4, 0.3, 0.15,
];

fn song(look: &Look) -> El {
    let c = &look.colors;
    let bars = LOUD.iter().enumerate().map(|(at, loud)| {
        rune::el()
            .grow(1.0)
            .h(64.0 * loud)
            .radius(look.corner(1.5))
            .fill(if at < 9 { c.accent } else { c.faint })
    });
    rune::col()
        .w_full()
        .padding(14.0)
        .gap(12.0)
        .child(
            rune::row()
                .w_full()
                .h(72.0)
                .gap(2.0)
                .items_center()
                .children(bars),
        )
        .child(line("1:24 of 3:40", style::META, c.quiet))
}

fn code(look: &Look, [wide, high]: [f32; 2]) -> El {
    let c = &look.colors;
    let code = &c.code;
    let lines: [(f32, &[(&str, Color)]); 9] = [
        (0.0, &[("/// Turns the lamp.", code.comment)]),
        (
            0.0,
            &[
                ("fn ", code.keyword),
                ("turn", code.function),
                ("(on: ", c.ink),
                ("bool", code.kind),
                (") {", c.ink),
            ],
        ),
        (1.0, &[("if ", code.keyword), ("on {", c.ink)]),
        (
            2.0,
            &[
                ("glow", code.function),
                ("(", c.ink),
                ("0.8", code.number),
                (");", c.ink),
            ],
        ),
        (1.0, &[("}", c.ink)]),
        (
            1.0,
            &[
                ("say", code.function),
                ("(", c.ink),
                ("\"lamp\"", code.string),
                (");", c.ink),
            ],
        ),
        (0.0, &[("}", c.ink)]),
        (0.0, &[]),
        (
            0.0,
            &[
                ("const ", code.keyword),
                ("WARM", code.kind),
                (" = ", c.ink),
                ("2700", code.number),
                (";", c.ink),
            ],
        ),
    ];
    let lines = lines.map(|(deep, parts)| {
        let parts = parts.iter();
        let parts = parts.map(|(text, ink)| line(*text, style::CODE, *ink).shrink_by(0.0));
        let row = rune::row().h(20.0).pl(deep * 14.0).items_center();
        (20.0, row.children(parts))
    });
    let side = if wide < 190.0 { 9.0 } else { 14.0 };
    let lines = fitting(lines, high - 28.0);
    rune::col().px(side).py(14.0).children(lines)
}
