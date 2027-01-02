//! The list of a panel: how its items are drawn. What a click on one does is in [`crate::pointer`],
//! and what a key does in [`crate::input`].

pub mod band;
mod bars;
mod below;
pub mod boxes;
mod cards;
pub mod cells;
pub mod details;
mod flow;
pub mod glance;
mod heading;
pub mod named;
mod names;
mod nothing;
mod ribbon;
pub mod tiles;
mod titles;
mod zoom;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use maia_base::names::shown;
use maia_fs::fuzzy::Needle;
use maia_fs::listing::Item;
use maia_fs::look::{Column, ViewSettings};
use maia_ui::glass::Beneath;
use maia_ui::{Inks, Look, chevron, dot, found, style};
use rune::{Color, El, ScrollPos, Tx, WheelEvent};

pub use bars::{Ways, with_bars};
pub use flow::{Flow, Line, Sizes};
use heading::high as heading_high;
pub use nothing::{Nothing, nothing};
pub use ribbon::Ribbon;
pub use zoom::Spot;

use crate::app::App;
use crate::inspect::{ROW, sign_of};
use crate::panel::Panel;
use crate::panels::Id;
use crate::tab::Tab;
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

/// The size at which pictures are 64 points large, as they are in Finder at first.
pub const MAC_USUAL: f32 = 0.3 + 0.7 * 16.0 / 96.0;
/// The sizes of pictures, from the smallest to the largest.
pub const PICTURES: [f32; 2] = [0.3, 1.0];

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
    /// Points at both sides of an item, and above and below it, that are its room and not the item:
    /// a band there has not touched it yet.
    pub free: [f32; 2],
    /// Points above the first line, and before the first item of each.
    pub inset: [f32; 2],
}

/// Lays out what `tab` lists in `room`.
pub fn lay(tab: &Tab, look: &Look, room: [f32; 2]) -> Laid {
    let view = &tab.view;
    match tab.mode() {
        Mode::Names => names::lay(view, look, room),
        Mode::Tiles(size) => tiles::lay(tab, look, size, room),
        Mode::Columns => columns::lay(view, look),
        Mode::Details | Mode::Tree | Mode::Stack => details::lay(view, look),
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

/// What the keys of the items of one list begin with. No other panel or column has the same: a menu
/// hangs from an item.
#[derive(Clone, Copy)]
pub struct Keys {
    /// The number of the tab.
    tab: u64,
    /// Its folder, where there are columns. A column stays what it is when the tab goes there, and
    /// so does the row under the pointer.
    folder: u64,
}

impl Keys {
    /// Those of the list of `tab`.
    pub fn of(tab: &Tab) -> Self {
        if tab.mode() == Mode::Columns {
            Self::beside(tab.id, tab)
        } else {
            Self {
                tab: tab.id,
                folder: 0,
            }
        }
    }

    /// Those of the column `side` of the tab numbered `tab`.
    pub fn beside(tab: u64, side: &Tab) -> Self {
        let mut folder = DefaultHasher::new();
        side.listing.root().hash(&mut folder);
        Self {
            tab,
            folder: folder.finish(),
        }
    }

    /// The key of the item `id`. A list that has changed asks for those of all its items at once.
    pub fn key(self, id: u32) -> String {
        let mut key = String::with_capacity(24);
        key.push('i');
        push_number(&mut key, self.tab, 10);
        key.push('.');
        push_number(&mut key, self.folder, 16);
        key.push('-');
        push_number(&mut key, id.into(), 10);
        key
    }
}

/// Puts `number` behind `text`: the way with `write!` takes twice as long.
fn push_number(text: &mut String, number: u64, base: u32) {
    let above = number / u64::from(base);
    if above > 0 {
        push_number(text, above, base);
    }
    let digit = u32::try_from(number % u64::from(base)).unwrap_or_default();
    text.extend(char::from_digit(digit, base));
}

/// The key of the item `id` in the list of `tab`.
pub fn item_key(tab: &Tab, id: u32) -> String {
    Keys::of(tab).key(id)
}

/// The item whose key this is.
pub fn item_with_key(key: &str) -> Option<u32> {
    let (_, id) = key.strip_prefix('i')?.split_once('-')?;
    id.parse().ok()
}

/// The list of `panel` in `room`.
pub fn list(app: &App, panel: &Panel, room: [f32; 2]) -> El {
    let (look, tab) = (&app.look, panel.tab());
    let under = panel.under(look);
    if tab.mode() == Mode::Columns {
        return zooms(columns::columns(app, panel, room), panel.id);
    }
    let content = match (nothing(app, panel), tab.mode()) {
        // Their titles stay while a filter narrows them down to nothing.
        (why, Mode::Details | Mode::Tree | Mode::Columns) if tab.trouble.is_none() => {
            details::details(app, panel, room, why)
        }
        (Some(why), _) => rune::col().size(room[0], room[1]).pt(under).child(why),
        (None, Mode::Names) => names::names(app, panel, room),
        (None, Mode::Tiles(size)) => tiles::tiles(app, panel, size, room),
        (None, Mode::Stack) => crate::views::stack::stack(app, panel, room),
        (None, _) => details::details(app, panel, room, None),
    };
    let id = panel.id;
    let bands = app
        .underway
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
        .children(app.hand(id, room))
        .children(ribbon::ribbon(
            app,
            panel,
            room,
            zoom::titles(tab, look) + under,
        ))
        .children(bands)
}

/// `el`, the list of `panel`, takes the wheel with Ctrl held for the size of its items.
fn zooms(el: El, panel: Id) -> El {
    el.on_wheel(move |app: &mut App, wheel: WheelEvent, _: &mut Tx| {
        let zooms = wheel.mods.cmd;
        if zooms {
            app.wheel_zooms(panel, &wheel);
        }
        zooms
    })
}

/// The name of `item` as the person wants it: with its extension or without.
pub fn name_of(item: &Item<'_>, extensions: bool) -> String {
    let name = item.text();
    if extensions || item.is_folder() || item.is_hidden() {
        return shown(&*name);
    }
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => shown(stem),
        _ => shown(&*name),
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
pub fn name_text(app: &App, tab: &Tab, item: &Item<'_>, font: rune::TextStyle, inks: Inks) -> El {
    let (name, places) = name_found(app, tab, item);
    found(&name, &places, font, inks)
}

/// The name as it is shown, and which of its letters the filter found.
fn name_found(app: &App, tab: &Tab, item: &Item<'_>) -> (String, Vec<usize>) {
    let name = name_of(item, app.settings.show_ext);
    let typed = tab.filter.text.as_str();
    let places = (!typed.is_empty())
        .then(|| Needle::new(&tab.wanted().words).places(&name))
        .flatten()
        .map(|(_, places)| places);
    (name, places.unwrap_or_default())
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
    let active = app.list_has_keys(panel.id);
    // In the style of macOS a tile shows it at its picture and its name; see `tiles`.
    let is_mac_tile = look.is_mac() && matches!(tab.mode(), Mode::Tiles(_));
    let el = el
        .radius(row_corner(look))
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
    // Beside a name, and not at the edge of a picture. A ticked box says it by itself.
    let is_line = matches!(tab.mode(), Mode::Names | Mode::Columns);
    let has_bar = is_line && !boxes::is_ticked(app, tab, id);
    let el = if is_mac_tile || look.is_mac() && !chosen {
        // Nothing there answers to a pointer that only passes.
        el
    } else if chosen {
        let el = on_chosen(look, el, active);
        el.children(chosen_bar(look, active).filter(|_| has_bar))
    } else {
        el.hover_fill(c.hover)
    };
    let el = if active && !is_mac_tile && app.marks_cursor(tab, id) {
        at_keyboard(look, el, chosen)
    } else {
        el
    };
    let el = crate::files::lands_on_item(app, tab, id, item, el);
    pale_whole(app, tab, id, el)
}

/// The corner of the ground of an item.
pub fn row_corner(look: &Look) -> f32 {
    look.corner(if look.is_mac() {
        details::MAC_CORNER
    } else {
        style::CONTROL
    })
}

/// Whether the item `id` is paler than the others: it is hidden, was cut, or is not quite there.
fn is_pale(app: &App, tab: &Tab, id: u32) -> bool {
    tab.is_faint(id) || app.is_cut(tab, id)
}

/// `el` as it is while it `is` pale.
fn pale(el: El, is: bool) -> El {
    if is { el.opacity(0.5) } else { el }
}

/// Whether only the sign of a pale item is pale. In the manner of Windows it is: the name can be
/// read, and it is seen whether the item is chosen and where the keyboard is. So is that of a drive
/// that is locked or not mounted, since what it is called and why it is pale have to be read.
fn has_pale_sign(app: &App, tab: &Tab) -> bool {
    app.look.is_windows() || tab.shows_drives()
}

/// `el`, all that is shown of the item `id`, as it is while the item is pale.
pub fn pale_whole(app: &App, tab: &Tab, id: u32, el: El) -> El {
    pale(el, !has_pale_sign(app, tab) && is_pale(app, tab, id))
}

/// The `sign` of the item `id`, where it alone is pale when the item is.
pub fn pale_sign(app: &App, tab: &Tab, id: u32, sign: El) -> El {
    pale(sign, has_pale_sign(app, tab) && is_pale(app, tab, id))
}

/// `el`, an item that is chosen, on its ground, in a list that has the keyboard when it is `active`.
/// In the manner of Windows it answers to the pointer as the others do.
pub fn on_chosen(look: &Look, el: El, active: bool) -> El {
    let c = &look.colors;
    if look.is_mac() {
        el.continuous_corners().fill(mac_chosen(c, active))
    } else if look.is_windows() {
        el.fill(chosen_ground(c, active)).hover_fill(touched(c))
    } else {
        let share = if active { 1.0 } else { 0.6 };
        el.fill(c.selected.alpha(c.selected.a * share))
    }
}

/// The ground of a chosen item in the style of macOS: the accent in a list that has the keyboard,
/// and a grey in others.
fn mac_chosen(c: &maia_theme::Colors, active: bool) -> Color {
    if active {
        c.selected
    } else {
        c.ink.alpha(if c.dark { 0.21 } else { 0.16 })
    }
}

/// The colours of what is written of an item that `is_chosen` in a list that has the keyboard when
/// it is `active`.
pub fn inks_of(look: &Look, is_chosen: bool, active: bool) -> Inks {
    if is_chosen && !active && look.is_mac() {
        // What is chosen elsewhere is on a grey there.
        return look.resting().colors.inks(true);
    }
    look.colors.inks(is_chosen)
}

/// The ground of a chosen item in the manner of Windows. In a list without the keyboard it is
/// weaker, and still more than that of an item with the pointer on it.
fn chosen_ground(c: &maia_theme::Colors, active: bool) -> Color {
    if active {
        c.selected
    } else {
        maia_theme::between(c.sheet, c.selected, 0.82)
    }
}

/// The ground of a chosen item with the pointer on it.
fn touched(c: &maia_theme::Colors) -> Color {
    maia_theme::between(c.selected, c.ink, 0.05)
}

/// The bar at the edge of a chosen line, where the style has one. That of a list without the
/// keyboard has no colour.
fn chosen_bar(look: &Look, active: bool) -> Option<El> {
    if active {
        look.accent_bar()
    } else {
        look.quiet_bar()
    }
}

/// `el`, an item, marked as the one the keyboard is at. `on_accent` when its ground is that of
/// what is chosen.
fn at_keyboard(look: &Look, el: El, on_accent: bool) -> El {
    if look.is_windows() {
        el.border(look.seen(2.0), look.ring())
    } else if look.is_mac() {
        let ink = if on_accent {
            look.colors.on_selected
        } else {
            look.colors.cursor
        };
        let ring = rune::el()
            .pin(Some(1.0), Some(1.0), Some(1.0), Some(1.0))
            .radius(row_corner(look) - 1.0)
            .border(1.5, ink)
            .inert();
        el.child(ring)
    } else {
        el.border(1.0, look.colors.cursor)
    }
}

/// The heading of a group, across the list.
pub fn heading(look: &Rc<Look>, panel: Id, tab: &Tab, at: usize, high: f32) -> El {
    let Some(group) = tab.view.groups.get(at) else {
        return rune::el();
    };
    if look.is_mac() {
        return heading::heading(look, panel, tab, group, high);
    }
    let c = &look.colors;
    let label = group.label.clone();
    let sign = chevron(!group.closed);
    // In the manner of Windows its words begin where the signs of the items do, and in Maia's own
    // where their names do.
    let aside = if look.is_windows() {
        look.seen(boxes::ASIDE) - 13.0 - 6.0
    } else {
        7.0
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
        .child(rune::icon(sign, 13.0).color(c.faint).mr(aside))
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
pub fn handled(panel: Id, id: u32, el: El, drags: bool) -> El {
    let el = el
        .on_pressing_change(move |app: &mut App, down, tx: &mut Tx| {
            if down {
                app.item_down(panel, id, tx);
            }
        })
        .on_press(move |app: &mut App, tx: &mut Tx| app.item_pressed(panel, id, tx))
        .on_double_press(move |app: &mut App, tx: &mut Tx| app.item_opened(panel, id, tx))
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| app.item_menu(panel, id, tx));
    let el = crate::pointer::opens_aside(el, panel, id);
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

/// How much of the toolbar has to lie over black, or twice as much over a middle grey, to be called
/// dark. In Finder folders of pictures change between 0.049 and 0.061.
const DARK: f32 = 0.055;

/// What of the list of `panel` lies under the glass of the toolbar.
pub fn beneath(app: &App, panel: &Panel) -> Beneath {
    let tab = panel.tab();
    if panel.under(&app.look) <= 0.0 || tab.scroll <= 0.0 {
        return Beneath::Nothing;
    }
    match tab.mode() {
        Mode::Tiles(size) if tiles::dark_under(app, panel, size) > DARK => Beneath::Dark,
        _ => Beneath::Something,
    }
}

/// `el`, the viewport of the list in front in `panel`, keeps its place in the tab and has bars that
/// show it.
pub fn keeps_place(look: &Look, el: El, panel: &Panel, ways: Ways) -> El {
    let (tab, under, panel) = (panel.tab(), panel.under(look), panel.id);
    let (id, along, on) = (tab.id, ways == Ways::Along, panel);
    // At its top it stays there, whatever comes in above what was first.
    let el = el
        .scroll_anchor_off_top()
        .key(key(tab))
        .on_scroll_offset_state(move |app: &mut App, at: ScrollPos, tx: &mut Tx| {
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
            // Nothing drawn depends on it but the cards of a folder, which go back, and the shadow
            // of the toolbar, which waits until the list stands still: the list moves by itself.
            app.inspect.hands.leave();
            app.ribbon_moved(on, &at);
            if under > 0.0 {
                app.shade.moved(tx);
            }
            tx.live_only();
        });
    with_bars(look, el, ways, under)
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_fs::listing::{About, Builder, Listing};

    #[test]
    fn a_chosen_item_under_the_pointer_differs_and_can_be_read() {
        for id in [maia_theme::OF_WINDOWS.0, maia_theme::OF_WINDOWS.1] {
            let c = maia_theme::by_id(id).colors();
            let ground = touched(&c);
            let apart = maia_theme::contrast(ground, c.selected);
            assert!(apart > 1.05, "{id}: {apart:.3}");
            for ink in [c.on_selected, c.quiet_on_selected, c.found_on_selected] {
                let got = maia_theme::contrast(ink, ground);
                assert!(got >= 4.5, "{id}: {got:.2}");
            }
        }
    }

    #[test]
    fn each_state_of_an_item_differs_from_the_next() {
        for id in [maia_theme::OF_WINDOWS.0, maia_theme::OF_WINDOWS.1] {
            let c = maia_theme::by_id(id).colors();
            let grounds = [
                c.sheet,
                maia_theme::between(c.sheet, c.ink.alpha(1.0), c.hover.a),
                chosen_ground(&c, false),
                chosen_ground(&c, true),
                touched(&c),
            ];
            for pair in grounds.windows(2) {
                let away = |ground: &Color| maia_theme::contrast(*ground, c.sheet);
                let apart = maia_theme::contrast(pair[0], pair[1]);
                assert!(away(&pair[0]) < away(&pair[1]), "{id}: {pair:?}");
                assert!(apart > 1.035, "{id}: {apart:.3} {pair:?}");
            }
            // These two are on neighbours all the time.
            let apart = maia_theme::contrast(grounds[1], grounds[3]);
            assert!(apart > 1.08, "{id}: {apart:.3}");
        }
    }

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
