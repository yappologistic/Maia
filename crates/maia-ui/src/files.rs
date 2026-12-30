//! Folders and files as signs: a line in a list, a sheet of paper in a grid.

use maia_theme::between;
use rune::{Color, El, Icon};

use crate::look::Look;

/// A folder's back, which shows over its front.
static FOLDER_BACK: Icon = Icon {
    name: "FOLDER_BACK",
    view: 24.0,
    body: r#"<path fill="currentColor" d="M2 6.2A2.7 2.7 0 0 1 4.7 3.5h3.9c.8 0 1.5.33 2 .92l1.1 1.28c.2.24.5.38.82.38h6.8A2.7 2.7 0 0 1 22 8.8v7.7a2.7 2.7 0 0 1-2.7 2.7H4.7A2.7 2.7 0 0 1 2 16.500Z"/>"#,
};
/// A folder's front.
static FOLDER_FRONT: Icon = Icon {
    name: "FOLDER_FRONT",
    view: 24.0,
    body: r#"<path fill="currentColor" d="M2 11.200a2.700 2.700 0 0 1 2.700-2.700h14.600a2.700 2.700 0 0 1 2.700 2.700v6.300a2.700 2.700 0 0 1-2.700 2.700H4.700a2.700 2.700 0 0 1-2.700-2.700Z"/>"#,
};
/// A sheet of paper with a corner missing.
static PAPER: Icon = Icon {
    name: "PAPER",
    view: 24.0,
    body: r#"<path fill="currentColor" d="M6.700 2h7.400c.45 0 .88.18 1.200.5l3.700 3.700c.32.32.5.75.5 1.200v12.300a2.300 2.300 0 0 1-2.300 2.300H6.700a2.300 2.300 0 0 1-2.300-2.300V4.300A2.300 2.300 0 0 1 6.700 2Z"/>"#,
};
/// Its edge.
static PAPER_EDGE: Icon = Icon {
    name: "PAPER_EDGE",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="0.5" d="M6.700 2.250h7.400c.38 0 .75.15 1.020.42l3.700 3.700c.27.27.43.64.43 1.030v12.300a2.050 2.050 0 0 1-2.050 2.050H6.700a2.050 2.050 0 0 1-2.050-2.050V4.300A2.050 2.050 0 0 1 6.700 2.250Z"/>"#,
};
/// The corner that is folded over.
static PAPER_FOLD: Icon = Icon {
    name: "PAPER_FOLD",
    view: 24.0,
    body: r#"<path fill="currentColor" d="M14.300 2.020c.38.04.74.21 1.010.48l3.700 3.700c.27.27.44.62.48 1h-3.700a1.500 1.500 0 0 1-1.500-1.500Z"/>"#,
};

/// The top of a drive, seen from the front and a little from above.
static DRIVE_TOP: Icon = Icon {
    name: "DRIVE_TOP",
    view: 24.0,
    body: r#"<path fill="currentColor" d="M6.300 4.500h11.400c1.050 0 1.980.67 2.310 1.670L22 12.500v3H2v-3l1.990-6.330A2.440 2.440 0 0 1 6.300 4.500Z"/>"#,
};
/// Its front.
static DRIVE_FRONT: Icon = Icon {
    name: "DRIVE_FRONT",
    view: 24.0,
    body: r#"<path fill="currentColor" d="M4.200 11.500h15.600A2.200 2.200 0 0 1 22 13.700v3.600a2.200 2.200 0 0 1-2.200 2.200H4.200A2.200 2.200 0 0 1 2 17.300v-3.600a2.200 2.200 0 0 1 2.200-2.200Z"/>"#,
};
/// The slot in its front.
static DRIVE_SLOT: Icon = Icon {
    name: "DRIVE_SLOT",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.100" stroke-linecap="round" d="M5.500 15.500h6"/>"#,
};
/// Its light.
static DRIVE_LIGHT: Icon = Icon {
    name: "DRIVE_LIGHT",
    view: 24.0,
    body: r#"<circle fill="currentColor" cx="18.300" cy="15.500" r="1"/>"#,
};

/// A kind of file: its sign and the colour it is told by.
#[derive(Clone, Copy, Debug)]
pub struct FileSign {
    /// The sign.
    pub icon: &'static Icon,
    /// The colour on a light ground and on a dark one.
    pub hue: [u32; 2],
}

impl FileSign {
    /// Its colour in `look`.
    pub fn color(&self, look: &Look) -> Color {
        look.colors.either(self.hue)
    }
}

/// How large a sign has to be to be drawn as a sheet of paper.
const LARGE: f32 = 30.0;

/// What is written on a sheet of paper besides its sign.
pub type Paper = Option<String>;

/// One of the drawings that lie over each other in a large sign.
fn layer(icon: &'static Icon, size: f32, color: Color) -> El {
    rune::icon(icon, size)
        .color(color)
        .pin(Some(0.0), Some(0.0), None, None)
}

/// The sign of a file, `size` points high. A large one is a sheet of paper that says `word`, such
/// as the end of its name, at its foot.
pub fn file_sign(look: &Look, sign: &FileSign, size: f32, word: Paper) -> El {
    let hue = sign.color(look);
    if size < LARGE {
        return rune::icon(sign.icon, size).color(hue);
    }
    let c = &look.colors;
    let layer = |icon, color| layer(icon, size, color);
    // The paper has a little of the colour, so that kinds can be told apart from afar.
    let (ground, edge) = if c.dark {
        (c.sheet.mix(hue, 0.24), hue.alpha(0.4))
    } else {
        (c.sheet.mix(hue, 0.07), hue.alpha(0.45))
    };
    let word = word.filter(|_| size >= 56.0).map(|word| {
        let font = rune::TextStyle::new((size * 0.115).max(8.0), 700.0);
        rune::text(word).font(font).color(hue).nowrap()
    });
    let middle = rune::col()
        .pin(Some(0.0), Some(size * 0.26), Some(0.0), Some(size * 0.1))
        .center()
        .gap(size * 0.05)
        .child(rune::icon(sign.icon, size * 0.4).color(hue))
        .children(word);
    rune::el()
        .size(size, size)
        .child(layer(&PAPER, ground))
        .child(layer(&PAPER_EDGE, edge))
        .child(layer(&PAPER_FOLD, hue.alpha(0.3)))
        .child(middle)
}

/// A folder, `size` points high. `tint` is the colour the person gave it, and `sign` what stands
/// on it.
pub fn folder_sign(look: &Look, size: f32, tint: Option<Color>, sign: Option<&'static Icon>) -> El {
    let c = &look.colors;
    let tint = tint.unwrap_or(c.accent);
    let front = between(tint, Color::WHITE, if c.dark { 0.25 } else { 0.5 });
    let back = tint.mix(Color::BLACK, if c.dark { 0.22 } else { 0.04 });
    let layer = |icon, color| layer(icon, size, color);
    let sign = sign.filter(|_| size >= 20.0).map(|sign| {
        rune::row()
            .pin(Some(0.0), Some(size * 0.36), Some(0.0), Some(size * 0.16))
            .center()
            .child(rune::icon(sign, size * 0.34).color(back.mix(Color::BLACK, 0.25)))
    });
    rune::el()
        .size(size, size)
        .child(layer(&FOLDER_BACK, back))
        .child(layer(&FOLDER_FRONT, front))
        .children(sign)
}

/// A drive, `size` points high. `sign` says what it is: a disk, a stick, one that is locked.
pub fn drive_sign(look: &Look, size: f32, sign: &'static Icon) -> El {
    let c = &look.colors;
    if size < LARGE {
        return rune::icon(sign, size).color(c.quiet);
    }
    let layer = |icon, color| layer(icon, size, color);
    // In the manner of Windows it stands on cards. Those that are chosen are as dark in the light
    // as its top is otherwise.
    let [top, front] = if c.dark || look.is_windows() {
        [c.sheet.mix(c.ink, 0.3), c.sheet.mix(c.ink, 0.42)]
    } else {
        [c.sheet.mix(c.ink, 0.17), c.sheet.mix(c.ink, 0.3)]
    };
    let marks = if c.dark { c.sheet } else { c.ink };
    let what = rune::row()
        .pin(Some(0.0), Some(size * 0.2), Some(0.0), None)
        .h(size * 0.27)
        .center()
        .child(rune::icon(sign, size * 0.22).color(marks.alpha(0.7)));
    rune::el()
        .size(size, size)
        .child(layer(&DRIVE_TOP, top))
        .child(layer(&DRIVE_FRONT, front))
        .child(layer(&DRIVE_SLOT, marks.alpha(0.5)))
        .child(layer(&DRIVE_LIGHT, c.good))
        .child(what)
}
