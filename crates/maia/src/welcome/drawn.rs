//! How the small Maia looks: from the parts and in the colours, the size and the room of the one
//! that it is shown in, so that what is chosen is seen in it at once.

use std::path::Path;

use maia_config::settings::ThumbMode;
use maia_ui::{found, hairline, icons, key_caps, line, style};
use rune::{El, Icon};

use super::inside;
use super::little::{Found, Item, Little, Over, Panel, Sheet, State, way_to};
use super::practice::{Hit, answers};
use crate::app::App;
use crate::files::sign;
use crate::keys::caps;
use crate::palette::{Typed, sign as sign_of};

/// The width of its sidebar, and the least of each part beside that.
const SIDE: f32 = 132.0;
const PART: f32 = 168.0;
/// In a panel narrower than this there is nothing beside the names.
const NARROW: f32 = 190.0;
/// Around its parts and between them.
const GAP: f32 = 8.0;
/// The heights of the bar over a list and of the line under one, and the room around a list.
const HEAD: f32 = 34.0;
const FIELD: f32 = 26.0;
const FOOT: f32 = 28.0;
const LIST: f32 = 6.0;

/// A place in the sidebar, by its sign.
const PLACES: [(&Icon, &str); 5] = [
    (&icons::HOUSE, "Home"),
    (&icons::FILE_TEXT, "Documents"),
    (&icons::IMAGE, "Pictures"),
    (&icons::MUSIC, "Music"),
    (&icons::FOLDER_GIT_2, "Projects"),
];

/// The small window, and how it is shown.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    pub app: &'a App,
    pub it: &'a Little,
    pub room: [f32; 2],
    /// The row that the pointer of a film is at, and whether it presses.
    pub pointer: Option<(usize, bool)>,
    /// Whether it takes presses.
    pub is_live: bool,
}

impl Shown<'_> {
    /// The whole of it.
    pub fn el(&self) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let [wide, high] = self.room;
        let has_side = self.has_side();
        let panels = self.it.panels.iter().enumerate();
        let panels = panels.map(|(at, panel)| self.panel(at, panel));
        let inside = self.it.inside.then(|| self.inspector());
        let window = rune::row()
            .size(wide, high)
            .padding(GAP)
            .gap(GAP)
            .radius(look.corner(style::SHEET))
            .fill(c.desk)
            .border(look.hair(), c.edge)
            .shadow(1.0, 3.0, c.shadow.alpha(0.2 * c.shadow.a))
            .shadow(10.0, 30.0, c.shadow.alpha(0.45 * c.shadow.a))
            .children(has_side.then(|| self.side()))
            .children(panels)
            .children(inside)
            .children(self.it.over.as_ref().map(|over| self.over(over)))
            .children(self.it.says.as_ref().map(|says| self.says(says)));
        if self.is_live {
            window
        } else {
            window.a11y_hidden().inert()
        }
    }

    fn parts(&self) -> f32 {
        (self.it.panels.len() + usize::from(self.it.inside)) as f32
    }

    /// Whether there is room for the sidebar.
    fn has_side(&self) -> bool {
        self.room[0] - SIDE - 3.0 * GAP >= PART * self.parts()
    }

    /// How wide a panel, or what is beside it, is.
    fn part_width(&self) -> f32 {
        let side = if self.has_side() { SIDE + GAP } else { 0.0 };
        (self.room[0] - GAP - side) / self.parts() - GAP
    }

    /// `el`, which a press does something at.
    fn hit(&self, el: El, hit: Hit) -> El {
        if self.is_live { answers(el, hit) } else { el }
    }

    fn side(&self) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let at = self.it.panel().map_or("", |panel| panel.at);
        let within = |name: &str| at == name || (name != "Home" && way_to(at).contains(&name));
        let inner = PLACES
            .iter()
            .any(|(_, name)| *name != "Home" && within(name));
        let row_high = (look.row() - 2.0).max(20.0);
        let places = PLACES.iter().map(|(icon, name)| {
            let on = within(name) && !(inner && *name == "Home");
            let ink = if on { c.ink } else { c.quiet };
            let row = rune::row()
                .key(format!("little/{name}"))
                .w_full()
                .h(row_high)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .radius(look.corner(style::CONTROL))
                .child(rune::icon(icon, 14.0).color(if on { c.accent_text } else { c.quiet }))
                .child(line(*name, style::META, ink));
            let row = if on { row.fill(look.chosen()) } else { row };
            self.hit(row, Hit::Place(name))
        });
        let high = self.room[1] - 2.0 * GAP - FIELD - 8.0;
        let places = places.take((high / (row_high + 1.0)).max(0.0) as usize);
        let field = rune::row()
            .key("little/field")
            .w_full()
            .h(FIELD)
            .mb(8.0)
            .px(8.0)
            .gap(7.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .fill(c.sheet)
            .child(rune::icon(&icons::SEARCH, 12.0).color(c.quiet))
            .child(line("Go to…", style::META, c.quiet));
        rune::col()
            .w(SIDE)
            .h_full()
            .clip_soft(0.0)
            .gap(1.0)
            .child(self.hit(field, Hit::Field))
            .children(places)
    }

    /// What a panel stands on, with `head` at its top.
    fn sheet(&self, key: String, head: impl IntoIterator<Item = El>) -> El {
        let look = &self.app.look;
        let head = rune::row()
            .w_full()
            .h(HEAD)
            .px(10.0)
            .gap(6.0)
            .items_center()
            .children(head);
        rune::col()
            .key(key)
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .h_full()
            .radius(look.corner(10.0))
            .clip_rounded(look.corner(10.0))
            .fill(look.colors.sheet)
            .child(head)
            .child(hairline(look))
    }

    fn panel(&self, at: usize, panel: &Panel) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let has_keys = at == self.it.active;
        let back = rune::row()
            .key(format!("little/{at}/back"))
            .size(24.0, 24.0)
            .center()
            .role("button")
            .label("Back")
            .child(rune::icon(&icons::CHEVRON_LEFT, 13.0).color(c.quiet));
        let ink = match (has_keys, panel.tabs.is_empty()) {
            (true, _) => c.ink,
            (false, true) => c.quiet,
            (false, false) => look.quiet_on(c.press),
        };
        let before = panel.tabs.iter().map(|name| {
            rune::row()
                .h(24.0)
                .px(8.0)
                .items_center()
                .child(line(*name, style::LABEL, c.quiet))
        });
        let name = rune::row()
            .h(24.0)
            .items_center()
            .child(line(panel.at, style::LABEL, ink));
        let name = if panel.tabs.is_empty() {
            name
        } else {
            name.px(8.0)
                .radius(look.corner(style::CONTROL))
                .fill(c.press)
        };
        let head = std::iter::once(self.hit(back, Hit::Back(at)));
        let items = self.it.items(panel);
        let fit = self.fit(panel);
        // The one the keyboard is at is always seen.
        let first = (panel.cursor + 1).saturating_sub(fit);
        let rows = items
            .iter()
            .enumerate()
            .skip(first)
            .take(fit)
            .map(|(place, item)| self.row(at, place, item, place == panel.cursor, has_keys));
        let list = rune::col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .clip_soft(0.0)
            .padding(LIST)
            .children(rows)
            .children(self.pointer.map(|(at, presses)| {
                let at = at.saturating_sub(first);
                self.hand(at, presses)
            }));
        self.sheet(format!("little/{at}"), head.chain(before).chain([name]))
            .child(list)
            .children(way_is_lamp(panel.at).then(|| self.branch()))
    }

    /// How many whole rows a list has room for.
    fn fit(&self, panel: &Panel) -> usize {
        let foot = if way_is_lamp(panel.at) { FOOT } else { 0.0 };
        let high = self.under_head() - foot - 2.0 * LIST;
        (high / self.app.look.row()).max(1.0) as usize
    }

    /// The height there is under the bar of a panel.
    fn under_head(&self) -> f32 {
        self.room[1] - 2.0 * GAP - HEAD - self.app.look.hair()
    }

    /// What Git says at the foot of a repository.
    fn branch(&self) -> El {
        let c = &self.app.look.colors;
        rune::row()
            .h(FOOT)
            .px(12.0)
            .gap(7.0)
            .items_center()
            .child(rune::icon(&icons::GIT_BRANCH, 13.0).color(c.quiet))
            .child(line("main", style::META, c.ink))
            .child(line("2 to push", style::META, c.quiet))
    }

    fn row(&self, panel: usize, at: usize, item: &Item, is_at: bool, has_keys: bool) -> El {
        let on = is_at && has_keys;
        let look = self.app.look.in_row(on);
        let c = &look.colors;
        let ink = match item.state {
            _ if on => c.quiet_on_selected,
            State::Same => c.quiet,
            State::New => c.good,
            State::Changed => c.warn,
        };
        let shows = !matches!(self.app.settings.thumbnails, ThumbMode::Never);
        let end = item.name.rsplit('.').next();
        let is_picture = matches!(end, Some("jpg" | "png"));
        let picture = if is_picture && shows {
            inside::picture(&look, &item.name, [22.0, 16.0])
        } else {
            let sign = sign(&look, Path::new(&item.name), item.is_folder, 16.0);
            rune::row().w(22.0).justify_center().child(sign)
        };
        // As lists have the hidden ones.
        let picture = if item.is_hidden() {
            picture.opacity(0.6)
        } else {
            picture
        };
        // In a narrow panel the name is all there is room for, and what Git says of it.
        let is_narrow = self.part_width() < NARROW;
        let note = if is_narrow && item.state == State::Same {
            String::new()
        } else if item.is_folder && item.note.is_empty() {
            maia_base::say::count(self.it.count(&item.name), "item", "items")
        } else {
            item.note.to_owned()
        };
        let name = if on { c.on_selected } else { c.ink };
        let row = rune::row()
            .key(format!("little/{panel}/{at}"))
            .w_full()
            .h(look.row())
            .px(if is_narrow { 5.0 } else { 8.0 })
            .gap(if is_narrow { 6.0 } else { 8.0 })
            .items_center()
            .radius(look.corner(style::CONTROL))
            .children(look.accent_bar().filter(|_| on))
            .child(picture)
            .child(
                line(item.name.clone(), style::TEXT, name)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(line(note, style::META, ink));
        let row = match (is_at, has_keys) {
            (true, true) => row.fill(c.selected),
            (true, false) => row.fill(c.hover),
            _ => row,
        };
        self.hit(row, Hit::Row(panel, at))
    }

    /// The pointer of a film.
    fn hand(&self, at: usize, presses: bool) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let ring = presses.then(|| {
            rune::el()
                .pin(Some(-11.0), Some(-11.0), None, None)
                .size(26.0, 26.0)
                .radius(13.0)
                .border(2.0, c.accent)
        });
        rune::el()
            .key(format!("little/hand/{at}"))
            .pin(
                Some(112.0),
                Some(LIST + (at as f32 + 0.45) * look.row()),
                None,
                None,
            )
            .children(ring)
            .child(rune::icon(&icons::MOUSE_POINTER_2, 18.0).color(c.ink))
    }

    /// What is in the file that is chosen.
    fn inspector(&self) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let item = self.it.chosen();
        let name = item.map_or("", |item| item.name.as_str());
        let head = line(name.to_owned(), style::LABEL, c.ink);
        let sheet = self.sheet("little/inside".into(), [head]);
        match item {
            Some(item) if item.is_folder => {
                let count = maia_base::say::count(self.it.count(name), "item", "items");
                let all = rune::col()
                    .w_full()
                    .py(28.0)
                    .gap(8.0)
                    .items_center()
                    .child(sign(look, Path::new(name), true, 48.0))
                    .child(line(count, style::META, c.quiet));
                sheet.child(all)
            }
            Some(item) => sheet.child(inside::shown(
                look,
                &item.name,
                [self.part_width(), self.under_head()],
            )),
            None => sheet,
        }
    }

    /// What is open over the files, with what was typed and what that finds.
    fn over(&self, over: &Over) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let is_menu = over.what == Sheet::Menu;
        let hint = match over.what {
            Sheet::GoTo => "A few letters of a folder…",
            Sheet::Palette => "The name of a command…",
            Sheet::Menu => "Type to find…",
        };
        let font = if is_menu { style::TEXT } else { style::TYPED };
        let caret = rune::el().size(1.5, font.size + 3.0).fill(c.accent);
        let typed = !over.typed.is_empty();
        let field = rune::row()
            .h(if is_menu { 32.0 } else { 42.0 })
            .px(if is_menu { 12.0 } else { 14.0 })
            .items_center()
            .children(typed.then(|| line(over.typed.clone(), font, c.ink)))
            .child(caret)
            .children((!typed).then(|| line(hint, font, c.quiet).pl(2.0)));
        let found = self.it.found();
        let none = found.is_empty().then(|| {
            rune::row().h(32.0).px(8.0).items_center().child(line(
                "Nothing is called that here",
                style::TEXT,
                c.quiet,
            ))
        });
        let [wide, high] = self.room;
        let (field_high, row_high) = if is_menu { (32.0, 28.0) } else { (42.0, 30.0) };
        let fit = ((high - 20.0 - field_high - 11.0) / row_high).max(1.0) as usize;
        let first = (over.at + 1).saturating_sub(fit);
        let rows = found
            .iter()
            .enumerate()
            .skip(first)
            .take(fit)
            .map(|(at, one)| self.result(over, at, *one));
        let list = rune::col()
            .w_full()
            .padding(5.0)
            .children(rows)
            .children(none);
        let sheet = rune::col()
            .w((wide - 32.0).min(if is_menu { 250.0 } else { 400.0 }))
            .max_h(high - 20.0)
            .clip_soft(0.0)
            .child(field)
            .child(hairline(look))
            .child(list);
        let sheet = look.float(sheet, if is_menu { style::MENU } else { style::SHEET });
        let top = if high < 300.0 { 10.0 } else { 44.0 };
        if is_menu {
            let at = self.it.panel().map_or(0, |panel| panel.cursor) as f32;
            let lowest = (high - 230.0).max(top);
            let y = (HEAD + GAP + 6.0 + (at + 0.7) * look.row()).min(lowest);
            let x = (wide * 0.45).min(wide - 262.0).max(10.0);
            return rune::el().pin(Some(x), Some(y), None, None).child(sheet);
        }
        rune::row()
            .pin(Some(0.0), Some(top), Some(0.0), None)
            .justify_center()
            .child(sheet)
    }

    fn result(&self, over: &Over, at: usize, one: Found) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let is_at = at == over.at;
        let on_row = look.in_found_row(is_at);
        let quiet = on_row.colors.quiet;
        let (sign, end) = match one {
            Found::Folder(name) => {
                // Between folders is what this system has there.
                let way: std::path::PathBuf = way_to(name).iter().collect();
                let way = way.to_string_lossy().into_owned();
                (
                    sign(look, Path::new(name), true, 16.0),
                    line(way, style::META, quiet),
                )
            }
            Found::Command(command) => (
                rune::icon(sign_of(command), 15.0).color(c.quiet),
                key_caps(&on_row, &caps(&self.app.keymap, command)),
            ),
        };
        let marks = Typed::new(&over.typed).places(one.name());
        let name = found(one.name(), &marks, style::TEXT, c.inks(false)).grow(1.0);
        let row = rune::row()
            .key(format!("little/found/{at}"))
            .w_full()
            .h(if over.what == Sheet::Menu { 28.0 } else { 30.0 })
            .px(8.0)
            .gap(10.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .child(sign)
            .child(name.min_w(0.0))
            .child(end);
        let row = if is_at { row.fill(c.hover) } else { row };
        self.hit(row, Hit::Found(at))
    }

    /// What it says at its foot.
    fn says(&self, (words, can_undo): &(String, bool)) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let undo = can_undo.then(|| {
            let undo = rune::row()
                .key("little/undo")
                .h(24.0)
                .items_center()
                .child(line("Undo", style::LABEL, c.accent_text));
            self.hit(undo, Hit::Undo)
        });
        let row = rune::row()
            .min_h(34.0)
            .max_w(self.room[0] - 24.0)
            .px(14.0)
            .gap(12.0)
            .items_center()
            .child(line(words.clone(), style::TEXT, c.ink).min_w(0.0))
            .children(undo);
        rune::row()
            .pin(Some(0.0), None, Some(0.0), Some(18.0))
            .justify_center()
            .child(look.float(row, style::MENU))
    }
}

/// Whether a folder is in the repository there is.
fn way_is_lamp(at: &str) -> bool {
    at == "lamp" || way_to(at).contains(&"lamp")
}
