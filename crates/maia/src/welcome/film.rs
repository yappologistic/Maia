//! Short films of Maia at work: a window in small, act after act, drawn from the parts and in the
//! colours of the one it is shown in.

use std::path::Path;

use maia_config::Command;
use maia_ui::{found, hairline, icons, key_caps, line, style};
use rune::{El, Icon};

use crate::app::App;
use crate::files::sign;
use crate::keys::caps;

/// The window in small, in its own points.
const SIZE: [f32; 2] = [600.0, 390.0];
/// Under it: what is pressed.
const KEYS: f32 = 64.0;

/// Something that is shown act by act.
#[derive(Clone, Copy)]
pub struct Film {
    /// The seconds that each act is on screen.
    pub acts: &'static [f64],
    /// The act that tells the most, for a window in which nothing moves.
    pub tells: usize,
    /// An act.
    pub draw: fn(&Scene<'_>) -> El,
}

/// One act of a page, and the room to play it in.
pub struct Scene<'a> {
    pub app: &'a App,
    /// Which act it is.
    pub act: usize,
    pub room: [f32; 2],
}

/// What is in a list.
#[derive(Clone, Copy)]
pub struct Row {
    /// With a slash at its end for a folder.
    pub name: &'static str,
    pub note: &'static str,
    ink: Ink,
    is_chosen: bool,
}

/// The colour of what is said of a file.
#[derive(Clone, Copy)]
pub enum Ink {
    Quiet,
    New,
    Changed,
}

pub const fn row(name: &'static str, note: &'static str) -> Row {
    Row {
        name,
        note,
        ink: Ink::Quiet,
        is_chosen: false,
    }
}

impl Row {
    pub const fn chosen(mut self) -> Self {
        self.is_chosen = true;
        self
    }

    pub const fn told(mut self, ink: Ink) -> Self {
        self.ink = ink;
        self
    }
}

pub const HOME: [Row; 6] = [
    row("Documents/", "14 items"),
    row("Music/", "212 items"),
    row("Pictures/", "386 items"),
    row("Projects/", "9 items"),
    row("Videos/", "21 items"),
    row("shopping.md", "1.2 KB"),
];
pub const CAMERA: [Row; 5] = [
    row("beach.jpg", "4.1 MB"),
    row("harbor.jpg", "3.8 MB"),
    row("lake.jpg", "5.2 MB"),
    row("market.jpg", "3.3 MB"),
    row("sunset.jpg", "2.9 MB"),
];

/// A place in the sidebar, by its sign.
const PLACES: [(&Icon, &str); 5] = [
    (&icons::HOUSE, "Home"),
    (&icons::FILE_TEXT, "Documents"),
    (&icons::IMAGE, "Pictures"),
    (&icons::MUSIC, "Music"),
    (&icons::FOLDER_GIT_2, "Projects"),
];

impl Scene<'_> {
    /// The window in small with `panels`, `over` it, and what was pressed for it below. `at` is
    /// the place in the sidebar that is open.
    pub fn plays(
        &self,
        at: usize,
        panels: impl IntoIterator<Item = El>,
        over: Option<El>,
        pressed: Option<Command>,
    ) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let window = rune::row()
            .size(SIZE[0], SIZE[1])
            .padding(8.0)
            .radius(look.corner(style::SHEET))
            .fill(c.desk)
            .border(1.0, c.edge)
            .shadow(2.0, 6.0, c.shadow.alpha(0.5))
            .shadow(16.0, 40.0, c.shadow)
            .child(self.side(at))
            .child(
                rune::row()
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .gap(8.0)
                    .children(panels),
            )
            .children(over);
        // What is pressed is told as it happens, and its room is there before.
        let pressed = pressed.map(|command| self.pressed(command));
        let whole = rune::col()
            .size(SIZE[0], SIZE[1] + KEYS)
            .items_center()
            .child(window)
            .child(rune::row().h(KEYS).items_end().children(pressed));
        self.fit(whole)
    }

    /// The sidebar, with the place `at` open.
    fn side(&self, at: usize) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let places = PLACES.iter().enumerate().map(|(place, (icon, name))| {
            let on = place == at;
            let row = rune::row()
                .w_full()
                .h(26.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .radius(look.corner(style::CONTROL))
                .child(rune::icon(icon, 14.0).color(if on { c.accent_text } else { c.quiet }))
                .child(line(*name, style::META, if on { c.ink } else { c.quiet }));
            if on { row.fill(c.press) } else { row }
        });
        let field = rune::row()
            .w_full()
            .h(26.0)
            .mb(8.0)
            .px(8.0)
            .gap(7.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .fill(c.sheet)
            .child(rune::icon(&icons::SEARCH, 12.0).color(c.quiet))
            .child(line("Go to…", style::META, c.quiet));
        rune::col()
            .w(132.0)
            .h_full()
            .pr(8.0)
            .gap(1.0)
            .child(field)
            .children(places)
    }

    /// `whole` as large as the room lets it be, but no larger than one can take in at a look.
    fn fit(&self, whole: El) -> El {
        let [wide, high] = [SIZE[0], SIZE[1] + KEYS];
        let share = (self.room[0] / wide).min(self.room[1] / high).min(1.5);
        rune::el()
            .size(wide * share, high * share)
            .a11y_hidden()
            .inert()
            .child(whole.scale(share).origin(0.0, 0.0))
    }

    fn pressed(&self, command: Command) -> El {
        let look = &self.app.look;
        let keys = caps(&self.app.keymap, command);
        let keys = (!keys.is_empty()).then(|| key_caps(look, &keys));
        let row = rune::row()
            .key(format!("film/{command:?}"))
            .h(38.0)
            .px(14.0)
            .gap(10.0)
            .items_center()
            .children(keys)
            .child(line(command.info().title, style::LABEL, look.colors.ink));
        look.float(row, style::MENU)
    }

    /// A list called `name`.
    pub fn panel(&self, name: &'static str, rows: &[Row]) -> El {
        self.sheet(name).child(
            rune::col()
                .w_full()
                .padding(6.0)
                .children(rows.iter().map(|row| self.row(row))),
        )
    }

    /// What a panel stands on, with `name` at its top.
    pub fn sheet(&self, name: &'static str) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let head = rune::row()
            .w_full()
            .h(32.0)
            .px(10.0)
            .gap(6.0)
            .items_center()
            .child(rune::icon(&icons::CHEVRON_LEFT, 13.0).color(c.quiet))
            .child(rune::icon(&icons::CHEVRON_RIGHT, 13.0).color(c.faint))
            .child(line(name, style::LABEL, c.ink));
        rune::col()
            .key(format!("film/{name}"))
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .h_full()
            .radius(look.corner(10.0))
            .clip_rounded(look.corner(10.0))
            .fill(c.sheet)
            .child(head)
            .child(hairline(look))
    }

    /// An item of a list.
    pub fn row(&self, of: &Row) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let name = of.name.trim_end_matches('/');
        let ink = match of.ink {
            _ if of.is_chosen => c.on_selected,
            Ink::Quiet => c.quiet,
            Ink::New => c.good,
            Ink::Changed => c.warn,
        };
        let row = rune::row()
            .w_full()
            .h(28.0)
            .px(8.0)
            .gap(8.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .child(sign(look, Path::new(name), name != of.name, 16.0))
            .child(
                line(
                    name,
                    style::TEXT,
                    if of.is_chosen { c.on_selected } else { c.ink },
                )
                .grow(1.0),
            )
            .child(line(of.note, style::META, ink));
        if of.is_chosen {
            row.fill(c.selected)
        } else {
            row
        }
    }

    /// A sheet with `typed` in its field over the window, and what that finds.
    pub fn finds(&self, typed: &'static str, rows: Vec<(El, &'static str, El)>) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let field = rune::row()
            .h(44.0)
            .px(14.0)
            .items_center()
            .child(line(typed, style::TYPED, c.ink))
            .child(rune::el().size(1.5, 18.0).fill(c.accent));
        let any = !rows.is_empty();
        let rows = rows.into_iter().enumerate().map(|(at, (sign, name, end))| {
            let row = rune::row()
                .w_full()
                .h(32.0)
                .px(8.0)
                .gap(10.0)
                .items_center()
                .radius(look.corner(style::CONTROL))
                .child(sign)
                .child(self.name(name, typed))
                .child(end);
            if at == 0 { row.fill(c.hover) } else { row }
        });
        let list = any.then(|| {
            rune::col()
                .w_full()
                .child(hairline(look))
                .child(rune::col().w_full().padding(6.0).children(rows))
        });
        let sheet = rune::col().w(400.0).child(field).children(list);
        rune::row()
            .pin(Some(0.0), Some(44.0), Some(0.0), None)
            .justify_center()
            .child(look.float(sheet, style::SHEET))
    }

    /// A `name` that was found, which begins with what was `typed`.
    pub fn name(&self, name: &str, typed: &str) -> El {
        let marks: Vec<usize> = (0..typed.len()).collect();
        let inks = self.app.look.colors.inks(false);
        found(name, &marks, style::TEXT, inks).grow(1.0)
    }

    /// What the window says at its foot.
    pub fn says(&self, words: &'static str, undo: bool) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let row = rune::row()
            .h(36.0)
            .px(14.0)
            .gap(12.0)
            .items_center()
            .child(line(words, style::TEXT, c.ink))
            .children(undo.then(|| line("Undo", style::LABEL, c.accent_text)));
        rune::row()
            .pin(Some(0.0), None, Some(0.0), Some(24.0))
            .justify_center()
            .child(look.float(row, style::MENU))
    }
}
