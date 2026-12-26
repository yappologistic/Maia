//! The list of a panel: how its items are drawn, and what the pointer does to them.

pub mod band;
mod bars;
pub mod boxes;
mod cells;
mod details;
mod flow;
mod glance;
mod glide;
mod names;
mod ribbon;
mod tiles;
mod zoom;

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use maia_fs::fuzzy::Needle;
use maia_fs::listing::Item;
use maia_fs::look::{Column, ViewSettings};
use maia_fs::view::View;
use maia_ops::archive::Lock;
use maia_ui::{Button, Look, dot, empty, icons, spinner, style};
use rune::{Color, El, ScrollPos, Span, Tx, WheelEvent};

pub use bars::{Ways, with_bars};
pub use flow::{Flow, Line, Sizes};
pub use glide::{Arranged, Glide};
pub use ribbon::Ribbon;
pub use zoom::Spot;

use crate::app::App;
use crate::inspect::{ROW, sign_of};
use crate::panel::Panel;
use crate::panels::Id;
use crate::tab::{Tab, Trouble};
use crate::views::columns;

/// How items are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// A row each, with columns.
    Details,
    /// The same, and folders open in the list.
    Tree,
    /// Names from the top down, in as many columns as it takes.
    Names,
    /// Pictures of this size with the name below.
    Tiles(f32),
    /// A column for every folder on the way here.
    Columns,
    /// One large picture at a time.
    Stack,
}

/// The stops of the size, from rows to the largest pictures.
pub const STOPS: [f32; 6] = [0.0, 0.1, 0.2, 0.3, 0.65, 1.0];

impl Mode {
    /// The way `settings` say.
    pub fn of(settings: &ViewSettings) -> Self {
        if settings.column_view {
            return Self::Columns;
        }
        if settings.stack_view {
            return Self::Stack;
        }
        match settings.zoom {
            zoom if zoom < 0.05 => Self::Details,
            zoom if zoom < 0.15 => Self::Tree,
            zoom if zoom < 0.25 => Self::Names,
            zoom => Self::Tiles(48.0 + ((zoom - 0.3) / 0.7).clamp(0.0, 1.0) * 96.0),
        }
    }

    /// Whether items are rows with columns.
    pub fn is_rows(self) -> bool {
        matches!(self, Self::Details | Self::Tree)
    }

    /// Whether its items can be made larger and smaller.
    pub fn has_sizes(self) -> bool {
        !matches!(self, Self::Columns | Self::Stack)
    }

    /// The size after `zoom`, larger or smaller: one stop at a time among rows and names, small
    /// steps among pictures.
    pub fn zoom_step(zoom: f32, larger: bool) -> f32 {
        const PICTURES: f32 = 0.3;
        const STEP: f32 = 0.055;
        if larger {
            match STOPS
                .iter()
                .find(|stop| **stop > zoom + 0.01 && **stop <= PICTURES)
            {
                Some(stop) => *stop,
                None => (zoom + STEP).min(1.0),
            }
        } else if zoom > PICTURES + 0.01 {
            (zoom - STEP).max(PICTURES)
        } else {
            STOPS
                .iter()
                .rev()
                .find(|stop| **stop < zoom - 0.01)
                .copied()
                .unwrap_or(0.0)
        }
    }
}

/// How a list lies: down the page, or along it.
pub struct Laid {
    /// The lines.
    pub flow: Flow,
    /// Their sizes.
    pub sizes: Sizes,
    /// Whether lines stand beside each other and the list scrolls to the side.
    pub along: bool,
    /// Points above the first line, and before the first item of each.
    pub inset: [f32; 2],
}

/// Lays out what `tab` lists in `room`.
pub fn lay(tab: &Tab, look: &Look, room: [f32; 2]) -> Laid {
    lay_view(tab, &tab.view, look, room)
}

/// Lays out `view` as `tab` lists things.
fn lay_view(tab: &Tab, view: &View, look: &Look, room: [f32; 2]) -> Laid {
    match tab.mode() {
        Mode::Names => names::lay(view, look, room),
        Mode::Tiles(size) => tiles::lay(view, look, size, room),
        Mode::Details | Mode::Tree | Mode::Columns | Mode::Stack => details::lay(view, look),
    }
}

/// The key of the viewport of the list of `tab`.
pub fn key(tab: &Tab) -> String {
    if tab.mode() == Mode::Columns {
        columns::column_key(tab.id, &tab.path)
    } else {
        format!("list/{}", tab.id)
    }
}

/// The key of an item in the list of the tab.
pub fn item_key(id: u32) -> String {
    format!("i{id}")
}

/// The list of `panel` in `room`.
pub fn list(app: &App, panel: &Panel, room: [f32; 2]) -> El {
    let (look, tab) = (&app.look, panel.tab());
    if tab.mode() == Mode::Columns {
        return zooms(columns::columns(app, panel, room), panel.id);
    }
    let content = match nothing(app, panel) {
        Some(why) => rune::col().size(room[0], room[1]).child(why),
        None => match tab.mode() {
            Mode::Names => names::names(app, panel, room),
            Mode::Tiles(size) => tiles::tiles(app, panel, size, room),
            Mode::Stack => crate::views::stack::stack(app, panel, room),
            Mode::Details | Mode::Tree | Mode::Columns => details::details(app, panel, room),
        },
    };
    let id = panel.id;
    let bands = app
        .band
        .as_ref()
        .filter(|band| band.panel == id)
        .map(|band| band.draw(look, tab));
    let body = rune::el()
        .key(format!("body/{id}"))
        .size(room[0], room[1])
        .radius(look.corner(style::CONTROL))
        .clip_soft(0.0);
    let body = crate::files::lands_in_list(app, id, tab, body);
    zooms(body, id)
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
            app.panels.focus(id);
            app.tab_of_mut(id)
                .into_iter()
                .for_each(|tab| tab.choice.clear());
            app.menu_at(None, tx);
        })
        .on_pointer_move_local(move |app: &mut App, at, tx: &mut Tx| {
            app.ribbon_pointed(id, room[0], at, tx);
        })
        .on_hover_change(move |app: &mut App, over, tx: &mut Tx| {
            if !over {
                app.ribbon_left(id, tx);
            }
        })
        .child(content)
        .children(ribbon::ribbon(app, panel, room, zoom::titles(tab, look)))
        .children(bands)
}

/// `el`, the list of `panel`, takes the wheel with Ctrl held for the size of its items.
fn zooms(el: El, panel: Id) -> El {
    el.on_wheel(move |app: &mut App, wheel: WheelEvent, _: &mut Tx| {
        let zooms = wheel.mods.ctrl;
        if zooms {
            app.wheel_zooms(panel, &wheel);
        }
        zooms
    })
}

/// What is said in place of a list that has nothing in it.
pub fn nothing(app: &App, panel: &Panel) -> Option<El> {
    let (look, tab, id) = (&app.look, panel.tab(), panel.id);
    match &tab.trouble {
        Some(Trouble::Gone) if tab.waits() => {
            return Some(empty(
                look,
                &icons::FOLDER,
                "This folder is not there",
                "It may be on a drive that is not connected.",
                Some(Button::new(look, "look-again", "Look Again").on_press(
                    move |app: &mut App, _: &mut Tx| {
                        app.panels.focus(id);
                        app.look_for_lost();
                    },
                )),
            ));
        }
        Some(Trouble::Gone) => {
            let why = "It was moved, renamed or deleted.";
            return Some(empty(
                look,
                &icons::FOLDER,
                "This folder is not there any more",
                why,
                None,
            ));
        }
        Some(Trouble::Said(why)) => {
            return Some(empty(
                look,
                &icons::LOCK,
                "This folder cannot be read",
                why,
                None,
            ));
        }
        Some(Trouble::Locked(_, lock)) => {
            let why = match lock {
                Lock::NeedsPassword => "What is in it can be seen once its password is known.",
                Lock::WrongPassword => "The password was not right.",
            };
            return Some(empty(
                look,
                &icons::LOCK,
                "This archive is locked",
                why,
                Some(
                    Button::new(look, "unlock", "Enter Password…")
                        .on_press(|app: &mut App, _: &mut Tx| app.unlock_tab()),
                ),
            ));
        }
        None => {}
    }
    if !tab.view.items.is_empty() || !tab.view.groups.is_empty() {
        return None;
    }
    if tab.is_busy() {
        // A folder that comes at once does not flash a sign that it is coming.
        let ring = spinner(look, 20.0, look.colors.faint);
        return Some(rune::col().w_full().h_full().center().child(ring));
    }
    if crate::place::is_computer(&tab.path) && tab.filter.text.is_empty() {
        let why = "Drives show up here when they are mounted or plugged in.";
        return Some(empty(look, &icons::HARD_DRIVE, "No drives", why, None));
    }
    let hidden = tab.view.hidden;
    let (icon, title, why) = if tab.contents.is_some() {
        (
            &icons::TEXT_SEARCH,
            "No file here has that in it",
            "Escape clears the filter.".to_owned(),
        )
    } else if tab.only_changed && tab.filter.text.is_empty() {
        (
            &icons::GIT_BRANCH,
            "Nothing changed here",
            "Every file is as it was in the last commit.".to_owned(),
        )
    } else if !tab.filter.text.is_empty() {
        (
            &icons::SEARCH,
            "Nothing matches",
            "Escape clears the filter.".to_owned(),
        )
    } else if !tab.settings.only_types.is_empty() {
        (
            &icons::FUNNEL,
            "Nothing of the types you chose",
            "Filter by Type in the menu of the Type column shows the others.".to_owned(),
        )
    } else if tab.smart.is_some() {
        (
            &icons::SEARCH,
            "Nothing found",
            "New files that fit show up here.".to_owned(),
        )
    } else if hidden > 0 {
        let count = maia_base::say::count(hidden, "hidden item", "hidden items");
        (
            &icons::EYE_OFF,
            "Nothing to show",
            format!("There are {count} here."),
        )
    } else {
        (&icons::FOLDER_OPEN, "Nothing here yet", String::new())
    };
    Some(empty(look, icon, title, why, None))
}

/// The name of `item` as the person wants it: with its extension or without.
pub fn name_of(item: &Item<'_>, extensions: bool) -> String {
    let name = item.text();
    if extensions || item.is_folder() || item.is_hidden() {
        return name.into_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
        _ => name.into_owned(),
    }
}

/// The type, the size and the time of the item `id` in a few words.
pub fn about_item(app: &App, tab: &Tab, id: u32, item: &Item<'_>) -> String {
    let said = [Column::Type, Column::Size, Column::Modified]
        .map(|column| cells::say(app, tab, id, item, column));
    let said: Vec<String> = said.into_iter().filter(|text| !text.is_empty()).collect();
    said.join("  ·  ")
}

/// A name with the letters that the filter found in the accent.
pub fn name_text(app: &App, tab: &Tab, item: &Item<'_>, font: rune::TextStyle, ink: Color) -> El {
    let name = name_of(item, app.settings.show_ext);
    let typed = tab.filter.text.as_str();
    let places = (!typed.is_empty())
        .then(|| Needle::new(&tab.wanted().words).places(&name))
        .flatten()
        .filter(|(_, places)| !places.is_empty());
    let places = places.map(|(_, places)| places).unwrap_or_default();
    lit(name, &places, font, ink, app.look.colors.accent_text)
}

/// `name` with the letters at `places`, counted in letters and in order, in the colour `found`.
pub fn lit(name: String, places: &[usize], font: rune::TextStyle, ink: Color, found: Color) -> El {
    if places.is_empty() {
        return rune::text(name).font(font).color(ink).nowrap();
    }
    let mut spans: Vec<Span> = Vec::new();
    let mut run: Option<(usize, usize)> = None;
    let mut push = |run: Option<(usize, usize)>| {
        if let Some((from, to)) = run {
            spans.push(Span::new(from, to).color(found).weight(650.0));
        }
    };
    let mut places = places.iter().peekable();
    for (n, (at, letter)) in name.char_indices().enumerate() {
        let hit = places.next_if_eq(&&n).is_some();
        let end = at + letter.len_utf8();
        match (&mut run, hit) {
            (Some((_, to)), true) => *to = end,
            (None, true) => run = Some((at, end)),
            (Some(_), false) => push(run.take()),
            (None, false) => {}
        }
    }
    push(run);
    rune::rich(name, spans).font(font).color(ink).nowrap()
}

/// A dot for each colour that the file at `path` was given.
pub fn label_dots(app: &App, path: &Path) -> Vec<El> {
    let tags = app.engines.tags.of(path).unwrap_or_default();
    maia_fs::tags::ordered(&tags)
        .iter()
        .filter_map(|tag| label_color(&app.look, tag))
        .map(|color| dot(color, 8.0))
        .collect()
}

/// The colour of a tag that is a colour label.
pub fn label_color(look: &Look, tag: &str) -> Option<Color> {
    let hues = maia_theme::LABELS.get(maia_fs::tags::label(tag)?)?;
    Some(look.colors.either(*hues))
}

/// `el`, the item `id` in a view without columns, as it is when it is chosen, cut, or where the
/// keyboard is.
pub fn dressed(app: &App, panel: &Panel, id: u32, item: &Item<'_>, el: El) -> El {
    let (look, tab) = (&app.look, panel.tab());
    let c = &look.colors;
    let chosen = tab.choice.marks.has(id);
    let active = app.panels.active() == panel.id;
    let el = el
        .radius(look.corner(style::CONTROL))
        .role("option")
        .label(match crate::git::in_words(look, tab, id) {
            Some(mark) => format!("{}, {mark}", item.text()),
            None => item.text().into_owned(),
        })
        .a11y_selected(chosen)
        // The keys of the list move through it; Tab goes past it.
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring();
    let el = match (chosen, active) {
        (true, true) => el.fill(c.selected),
        (true, false) => el.fill(c.selected.alpha(c.selected.a * 0.6)),
        (false, _) => el.hover_fill(c.hover),
    };
    let here = active && tab.choice.shows_cursor(&tab.view, id);
    let el = if here { el.border(1.0, c.cursor) } else { el };
    let el = crate::files::lands_on_item(app, tab, id, item, el);
    if tab.is_faint(id) || app.is_cut(tab, id) {
        el.opacity(0.5)
    } else {
        el
    }
}

/// The heading of a group, across the list.
pub fn heading(look: &Rc<Look>, panel: Id, tab: &Tab, at: usize, high: f32) -> El {
    let Some(group) = tab.view.groups.get(at) else {
        return rune::el();
    };
    let c = &look.colors;
    let label = group.label.clone();
    let sign = if group.closed {
        &icons::CHEVRON_RIGHT
    } else {
        &icons::CHEVRON_DOWN
    };
    let fold = {
        let label = label.clone();
        move |app: &mut App, _: &mut Tx| {
            if let Some(tab) = app.tab_of_mut(panel) {
                tab.fold_group(&label);
            }
        }
    };
    let row = rune::row()
        .h(high)
        .w_full()
        .px(10.0)
        .gap(6.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("button")
        .label(format!(
            "{label}, {}",
            maia_base::say::count(group.count, "item", "items")
        ))
        .expanded(!group.closed)
        .child(rune::icon(sign, 13.0).color(c.faint))
        .child(maia_ui::line(label, style::SECTION, c.ink))
        .child(maia_ui::line(
            maia_base::say::number(group.count as u64),
            style::META,
            c.quiet,
        ));
    let label = group.label.clone();
    look.answers(row, None).on_press(fold).on_secondary_press(
        move |app: &mut App, _, tx: &mut Tx| {
            app.group_menu(panel, label.clone(), tx);
        },
    )
}

/// `el` with everything the pointer can do to the item `id`. `drags` says whether a drag that
/// begins on it carries the item, and does not choose others.
pub fn handled(app: &App, panel: Id, tab: &Tab, id: u32, el: El, drags: bool) -> El {
    let el = el
        .on_pressing_change(move |app: &mut App, down, tx: &mut Tx| {
            if down {
                app.item_down(panel, id, tx);
            }
        })
        .on_press(move |app: &mut App, tx: &mut Tx| app.item_pressed(panel, id, tx))
        .on_double_press(move |app: &mut App, tx: &mut Tx| app.item_opened(panel, id, tx))
        .on_middle_press(move |app: &mut App, tx: &mut Tx| app.item_middle(panel, id, tx))
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| app.item_menu(panel, id, tx));
    let _ = (app, tab);
    if drags {
        crate::files::carries(el, panel, id)
    } else {
        band::starts(el, panel)
    }
}

/// `rows`, the lines of the list of `tab`, say which items come into sight.
pub fn tells_what_is_seen(rows: El, panel: Id, tab: u64, laid: &Arc<Laid>) -> El {
    let laid = Arc::clone(laid);
    rows.on_visible_rows(move |app: &mut App, lines| {
        app.list_seen(panel, tab, laid.flow.places(lines));
        // What it leads to comes later and says so itself.
        false
    })
}

/// `el`, the viewport of the list of `tab`, keeps its place in the tab and has bars that show it.
pub fn keeps_place(look: &Look, el: El, panel: Id, tab: &Tab, ways: Ways) -> El {
    let (id, along, on) = (tab.id, ways == Ways::Along, panel);
    let el = el.key(key(tab)).on_scroll_offset_state(
        move |app: &mut App, at: ScrollPos, tx: &mut Tx| {
            let far = if along { at.offset[0] } else { at.offset[1] };
            let Some(panel) = app.panels.get_mut(panel) else {
                return;
            };
            panel.room = at.viewport;
            if panel.tab().id == id {
                let tab = panel.tab_mut();
                tab.scroll = far;
                if !along {
                    // The titles go with the columns.
                    tab.across.snap([-at.offset[0], 0.0]);
                }
            }
            // Nothing drawn depends on it: the list moves by itself.
            app.ribbon_moved(on, &at);
            tx.live_only();
        },
    );
    with_bars(look, el, ways)
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_fs::listing::{About, Builder, Listing};

    #[test]
    fn the_wheel_goes_through_every_way_of_drawing_and_back() {
        let mut zoom = 0.0;
        let mut seen = Vec::new();
        for _ in 0..40 {
            let mode = Mode::of(&ViewSettings {
                zoom,
                ..ViewSettings::default()
            });
            if !matches!(mode, Mode::Tiles(_)) || !matches!(seen.last(), Some(Mode::Tiles(_))) {
                seen.push(mode);
            }
            zoom = Mode::zoom_step(zoom, true);
        }
        assert_eq!(zoom, 1.0);
        assert_eq!(
            seen,
            [Mode::Details, Mode::Tree, Mode::Names, Mode::Tiles(48.0)]
        );
        for _ in 0..40 {
            zoom = Mode::zoom_step(zoom, false);
        }
        assert_eq!(zoom, 0.0);
    }

    #[test]
    fn extensions_are_left_out_of_names_of_files_only() {
        let mut builder = Builder::top();
        for (name, folder) in [
            ("notes.txt", false),
            (".bashrc", false),
            ("a.b", true),
            ("README", false),
        ] {
            builder.item(name.as_bytes(), &About::made_up(folder, 1, None));
        }
        let mut listing = Listing::new(Path::new("/x"));
        listing.push(builder.finish());
        let names: Vec<_> = (0..4)
            .map(|id| name_of(&listing.item(id).unwrap(), false))
            .collect();
        assert_eq!(names, ["notes", ".bashrc", "a.b", "README"]);
        assert_eq!(name_of(&listing.item(0).unwrap(), true), "notes.txt");
    }
}
