//! What the films of the tour show.

use std::path::{Path, PathBuf};

use maia_config::Command;
use maia_ui::{dot, found, icons, key_caps, line, style};
use rune::{Color, Easing, El, LoopSpec};

use super::film::{CAMERA, Film, HOME, Ink, Row, Scene, row};
use crate::files::sign;
use crate::keys::caps;
use crate::palette::sign as sign_of;

/// Go To: a few letters, and there one is.
pub const GO_TO: Film = Film {
    acts: &[1.2, 0.6, 0.4, 1.6, 2.6],
    tells: 3,
    draw: |it| {
        let folder = |name, within| {
            let look = &it.app.look;
            // Between folders is what this system has there.
            let within: PathBuf = Path::new(within).components().collect();
            let end = line(within.to_string_lossy(), style::META, look.colors.quiet);
            (sign(look, Path::new(name), true, 16.0), name, end)
        };
        let (typed, found) = match it.act {
            1 => ("", Vec::new()),
            2 => (
                "h",
                vec![
                    folder("Home", "~"),
                    folder("Holiday photos", "~/Pictures"),
                    folder("House", "~/Documents"),
                ],
            ),
            3 => (
                "ho",
                vec![
                    folder("Holiday photos", "~/Pictures"),
                    folder("House", "~/Documents"),
                    folder("Home", "~"),
                ],
            ),
            4 => {
                let list = it.panel("Holiday photos", &CAMERA);
                return it.plays(2, [list], None, Some(Command::Activate));
            }
            _ => return it.plays(0, [it.panel("Home", &HOME)], None, None),
        };
        let over = it.finds(typed, found);
        it.plays(
            0,
            [it.panel("Home", &HOME)],
            Some(over),
            Some(Command::GoTo),
        )
    },
};

/// The palette: a command by its name.
pub const PALETTE: Film = Film {
    acts: &[1.2, 0.6, 0.4, 1.6, 2.6],
    tells: 3,
    draw: |it| {
        let before = [
            row("Camera/", "5 items").chosen(),
            row("Holiday photos/", "42 items"),
            row("Wallpapers/", "18 items"),
            row("scan.pdf", "640 KB"),
        ];
        let command = |command: Command| {
            let look = &it.app.look;
            let sign = rune::icon(sign_of(command), 15.0).color(look.colors.quiet);
            let end = key_caps(look, &caps(&it.app.keymap, command));
            (sign, command.info().title, end)
        };
        let (typed, found) = match it.act {
            1 => ("", Vec::new()),
            2 => (
                "c",
                vec![
                    command(Command::Copy),
                    command(Command::Cut),
                    command(Command::CompressZip),
                ],
            ),
            3 => (
                "com",
                vec![
                    command(Command::CompressZip),
                    command(Command::CompareFiles),
                ],
            ),
            4 => {
                let after = [
                    row("Camera/", "5 items"),
                    row("Holiday photos/", "42 items"),
                    row("Wallpapers/", "18 items"),
                    row("Camera.zip", "19 MB").chosen(),
                    row("scan.pdf", "640 KB"),
                ];
                let says = it.says("Packed Camera.zip", true);
                return it.plays(2, [it.panel("Pictures", &after)], Some(says), None);
            }
            _ => return it.plays(2, [it.panel("Pictures", &before)], None, None),
        };
        let over = it.finds(typed, found);
        let list = it.panel("Pictures", &before);
        it.plays(2, [list], Some(over), Some(Command::Palette))
    },
};

/// Two folders beside each other: one copy there, and back again.
pub const BESIDE: Film = Film {
    acts: &[1.2, 1.4, 2.6, 2.0],
    tells: 2,
    draw: |it| {
        let [mut left, mut right] = [CAMERA.to_vec(), Vec::from(TRIP)];
        if let Some(first) = left.first_mut() {
            *first = first.chosen();
        }
        if it.act == 0 {
            return it.plays(2, [it.panel("Camera", &left)], None, None);
        }
        let (says, pressed) = match it.act {
            1 => (None, Command::SplitRight),
            2 => {
                right.insert(1, row("beach.jpg", "4.1 MB").chosen());
                (
                    Some(it.says("Copied beach.jpg", true)),
                    Command::CopyToOther,
                )
            }
            _ => (None, Command::Undo),
        };
        let both = [it.panel("Camera", &left), it.panel("Norway", &right)];
        it.plays(2, both, says, Some(pressed))
    },
};

const TRIP: [Row; 3] = [
    row("Day one/", "31 items"),
    row("ferry.jpg", "2.7 MB"),
    row("route.md", "3 KB"),
];

/// What is in a file, beside the list.
pub const INSIDE: Film = Film {
    acts: &[2.2, 2.2, 2.2, 2.2],
    tells: 1,
    draw: |it| {
        let mut rows = [
            row("route.md", "3 KB"),
            row("ferry.jpg", "2.7 MB"),
            row("costs.csv", "840 B"),
            row("lamp.rs", "1.6 KB"),
            row("Day one/", "31 items"),
        ];
        if let Some(on) = rows.get_mut(it.act) {
            *on = on.chosen();
        }
        let inside = match it.act {
            0 => it.document(),
            1 => it.picture(),
            2 => it.table(),
            _ => it.code(),
        };
        let name = rows.get(it.act).map_or("", |row| row.name);
        let inside = it.sheet(name).child(inside);
        let pressed = (it.act == 0).then_some(Command::ToggleInspector);
        it.plays(2, [it.panel("Norway", &rows), inside], None, pressed)
    },
};

impl Scene<'_> {
    /// Text of so many points, as a line that nobody has to read.
    fn text(&self, wide: f32, ink: Color) -> El {
        rune::el()
            .size(wide, 5.0)
            .radius(self.app.look.corner(2.5))
            .fill(ink)
    }

    fn document(&self) -> El {
        let c = &self.app.look.colors;
        let lines = |of: [f32; 3]| of.map(|wide| self.text(wide, c.faint));
        rune::col()
            .padding(14.0)
            .gap(9.0)
            .child(line("Our route", style::TITLE, c.ink))
            .children(lines([170.0, 150.0, 90.0]))
            .child(line("Day one", style::SECTION, c.ink).mt(6.0))
            .children(lines([160.0, 172.0, 120.0]))
            .children(["Tickets", "Tent"].map(|what| {
                rune::row()
                    .gap(8.0)
                    .items_center()
                    .child(dot(c.accent, 5.0))
                    .child(line(what, style::META, c.ink))
            }))
    }

    /// A ferry on the sea, in three colours of the theme.
    fn picture(&self) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let sky = c.accent.mix(c.sheet, 0.72);
        let sea = c.accent.mix(c.desk, 0.25);
        let scene = rune::el()
            .w_full()
            .h(150.0)
            .radius(look.corner(style::CONTROL))
            .clip_rounded(look.corner(style::CONTROL))
            .fill(sky)
            .shape_with(move |[wide, high], _| {
                let hill = [
                    [0.0, high * 0.62],
                    [wide * 0.24, high * 0.3],
                    [wide * 0.42, high * 0.5],
                    [wide * 0.66, high * 0.22],
                    [wide, high * 0.6],
                    [wide, high],
                    [0.0, high],
                ];
                let water = [
                    [0.0, high * 0.66],
                    [wide, high * 0.66],
                    [wide, high],
                    [0.0, high],
                ];
                let boat = [
                    [wide * 0.34, high * 0.7],
                    [wide * 0.62, high * 0.7],
                    [wide * 0.57, high * 0.8],
                    [wide * 0.38, high * 0.8],
                ];
                let cabin = [
                    [wide * 0.41, high * 0.61],
                    [wide * 0.54, high * 0.61],
                    [wide * 0.54, high * 0.7],
                    [wide * 0.41, high * 0.7],
                ];
                rune::Shape::new()
                    .fill(hill, sky.mix(sea, 0.45))
                    .fill(water, sea)
                    .fill(boat, Color::WHITE)
                    .fill(cabin, Color::WHITE.alpha(0.85))
            });
        let told = ["4032 × 3024", "Taken 12 June"].map(|what| line(what, style::META, c.quiet));
        rune::col()
            .w_full()
            .padding(12.0)
            .gap(6.0)
            .child(scene.mb(6.0))
            .children(told)
    }

    fn table(&self) -> El {
        let c = &self.app.look.colors;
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
            if at % 2 == 1 { row.fill(c.hover) } else { row }
        });
        rune::col().w_full().py(6.0).children(rows)
    }

    fn code(&self) -> El {
        let c = &self.app.look.colors;
        let code = &c.code;
        let lines: [(f32, &[(&str, Color)]); 6] = [
            (
                0.0,
                &[
                    ("fn ", code.keyword),
                    ("turn", code.function),
                    ("(on) {", c.ink),
                ],
            ),
            (1.0, &[("if ", code.keyword), ("on {", c.ink)]),
            (
                2.0,
                &[
                    ("glow", code.function),
                    ("(", c.ink),
                    ("0.8", code.number),
                    (")", c.ink),
                ],
            ),
            (1.0, &[("}", c.ink)]),
            (
                1.0,
                &[
                    ("say", code.function),
                    ("(", c.ink),
                    ("\"lamp\"", code.string),
                    (")", c.ink),
                ],
            ),
            (0.0, &[("}", c.ink)]),
        ];
        let lines = lines.map(|(deep, parts)| {
            rune::row().h(20.0).pl(deep * 14.0).items_center().children(
                parts
                    .iter()
                    .map(|(text, ink)| line(*text, style::CODE, *ink)),
            )
        });
        rune::col().padding(14.0).children(lines)
    }
}

/// Git: what is new and changed, what was done, and only what changed.
pub const GIT: Film = Film {
    acts: &[2.2, 3.0, 2.6],
    tells: 0,
    draw: |it| {
        let all = [
            row("src/", "2 changed").told(Ink::Changed),
            row("docs/", ""),
            row("lamp.rs", "New").told(Ink::New),
            row("main.rs", "Changed").told(Ink::Changed),
            row("readme.md", ""),
        ];
        let list = match it.act {
            1 => it.history(),
            2 => {
                let changed: Vec<Row> =
                    all.into_iter().filter(|row| !row.note.is_empty()).collect();
                it.panel("lamp", &changed)
            }
            _ => it.panel("lamp", &all),
        };
        let pressed = match it.act {
            1 => Some(Command::GitHistory),
            2 => Some(Command::OnlyChanged),
            _ => None,
        };
        let c = &it.app.look.colors;
        let foot = rune::row()
            .pin(Some(0.0), None, Some(0.0), Some(0.0))
            .h(30.0)
            .px(12.0)
            .gap(7.0)
            .items_center()
            .child(rune::icon(&icons::GIT_BRANCH, 13.0).color(c.quiet))
            .child(line("main", style::META, c.ink))
            .child(line("2 to push", style::META, c.quiet));
        it.plays(4, [list.child(foot)], None, pressed)
    },
};

impl Scene<'_> {
    fn history(&self) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let all = [
            ("Let the lamp glow", "2 hours ago", true),
            ("Say when it is on", "Yesterday", true),
            ("Merge the switch", "Monday", false),
            ("A switch for the wall", "Monday", false),
            ("Begin", "3 March", false),
        ];
        let rows = all.into_iter().enumerate().map(|(at, (what, when, mine))| {
            let ink = if mine { c.accent } else { c.faint };
            let rail = |on: bool| {
                rune::el()
                    .w(2.0)
                    .grow(1.0)
                    .fill(if on { c.line } else { Color::TRANSPARENT })
            };
            let graph = rune::col()
                .w(16.0)
                .h_full()
                .items_center()
                .child(rail(at > 0))
                .child(dot(ink, 9.0))
                .child(rail(at < 4));
            rune::row()
                .w_full()
                .h(36.0)
                .px(12.0)
                .gap(10.0)
                .items_center()
                .child(graph)
                .child(line(what, style::TEXT, c.ink).grow(1.0))
                .child(line(when, style::META, c.quiet))
        });
        self.sheet("History")
            .child(rune::col().w_full().py(6.0).children(rows))
    }
}

/// A menu that is typed in.
pub const MENU: Film = Film {
    acts: &[1.2, 1.6, 2.2],
    tells: 2,
    draw: |it| {
        let rows = [
            row("Camera/", "5 items").chosen(),
            row("Holiday photos/", "42 items"),
            row("Wallpapers/", "18 items"),
            row("scan.pdf", "640 KB"),
        ];
        let list = it.panel("Pictures", &rows);
        let (typed, commands): (_, &[Command]) = match it.act {
            0 => return it.plays(2, [list], None, None),
            1 => (
                "",
                &[
                    Command::Activate,
                    Command::Cut,
                    Command::Copy,
                    Command::Rename,
                    Command::CopyPath,
                    Command::CompressZip,
                    Command::Trash,
                ],
            ),
            _ => (
                "co",
                &[Command::Copy, Command::CopyPath, Command::CompressZip],
            ),
        };
        let look = &it.app.look;
        let c = &look.colors;
        let marks: Vec<usize> = (0..typed.len()).collect();
        let field = (!typed.is_empty()).then(|| {
            rune::row()
                .h(30.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .child(rune::icon(&icons::SEARCH, 13.0).color(c.quiet))
                .child(line(typed, style::TEXT, c.ink))
                .child(rune::el().size(1.5, 16.0).ml(-7.0).fill(c.accent))
        });
        let rows = commands.iter().enumerate().map(|(at, command)| {
            let row = rune::row()
                .w_full()
                .h(28.0)
                .px(8.0)
                .gap(10.0)
                .items_center()
                .radius(look.corner(style::CONTROL))
                .child(rune::icon(sign_of(*command), 14.0).color(c.quiet))
                .child(found(command.info().title, &marks, style::TEXT, c.inks(false)).grow(1.0))
                .child(key_caps(look, &caps(&it.app.keymap, *command)));
            if at == 0 { row.fill(c.hover) } else { row }
        });
        let menu = rune::col()
            .w(250.0)
            .padding(5.0)
            .children(field)
            .children(rows);
        let menu = rune::el()
            .pin(Some(250.0), Some(76.0), None, None)
            .child(look.float(menu, style::MENU));
        it.plays(2, [list], Some(menu), Some(Command::ContextMenu))
    },
};

/// How long each act of [`click`] is on screen.
pub const CLICKS: &[f64] = &[1.0, 0.35, 0.35, 1.8];

/// A folder being opened, with one click or with `two`, in a card `high` points high.
pub fn click(it: &Scene<'_>, two: bool, high: f32) -> El {
    let look = &it.app.look;
    let c = &look.colors;
    let opened = it.act >= if two { 3 } else { 2 };
    let rows: &[Row] = if opened { &CAMERA[..3] } else { &HOME[..3] };
    let chosen = two && matches!(it.act, 1 | 2);
    let rows = rows.iter().enumerate().map(|(at, row)| {
        let row = if chosen && at == 1 {
            row.chosen()
        } else {
            *row
        };
        it.row(&row)
    });
    let presses = it.act == 1 || (two && it.act == 2);
    let ring = presses.then(|| {
        rune::el()
            .pin(Some(-11.0), Some(-11.0), None, None)
            .size(26.0, 26.0)
            .radius(13.0)
            .border(2.0, c.accent)
    });
    let pointer = rune::el()
        .key("pointer")
        .pin(Some(104.0), Some(72.0), None, None)
        .children(ring)
        .child(rune::icon(&icons::MOUSE_POINTER_2, 18.0).color(c.ink));
    // It comes from the side in the first act. The way is told in its own size.
    let comes = LoopSpec::slide(0.6, [4.8, 2.4], [0.0, 0.0])
        .easing(Easing::EASE_OUT)
        .essential(true);
    let pointer = if it.act == 0 && !look.still {
        pointer.looping(comes).loop_times(1)
    } else {
        pointer
    };
    rune::col()
        .h(high)
        .padding(10.0)
        .justify_center()
        .children(rows)
        .child(pointer)
}
