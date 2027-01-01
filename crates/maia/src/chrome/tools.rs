//! The bar of a panel: the way back, its path, its filter and how it is shown.

use std::time::{Duration, Instant};

use maia_config::Command;
use maia_fs::look::SaveScope;
use maia_ui::{IconButton, TextField, icons};
use rune::{El, Icon, Tx};

use super::commands::{has_commands, press, tools_high};
use super::path::{crumbs, least_with_box};
use crate::app::App;
use crate::find::{filter_buttons, filter_spans};
use crate::frame::Rect;
use crate::keys;
use crate::list::Mode;
use crate::menus::Where;
use crate::panel::Panel;
use crate::panels::Id;
use crate::tab::Tab;

/// The width of the filter, and while it is used.
const FILTER: f32 = 192.0;
const USED: f32 = 280.0;
/// The least width of it that has room for its own buttons beside what is typed.
const ENDS: f32 = 240.0;

/// A bar narrower than this has the filter or the way back, and not both.
const NARROW: f32 = 520.0;
/// One narrower than this leaves out what the menu and the keys have as well.
pub(super) const TIGHT: f32 = 380.0;
/// One narrower than this has only the way back, the filter and the menu beside the path.
pub const TINY: f32 = 280.0;
/// A button with the gap after it, what the bar has besides its buttons, filter and path, and
/// the room around a path.
const BUTTON: f32 = 30.0;
const EDGES: f32 = 28.0;
const AROUND: f32 = 10.0;
/// The least room for a path.
const PATH: f32 = 48.0;
/// What is left over of that, which the box around a path takes too.
const LEFT_OVER: f32 = 4.0;

/// What a bar has room for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    /// Back, and the path in this much room.
    path: Option<f32>,
    forward: bool,
    up: bool,
    refresh: bool,
    /// The filter as wide as this. With none it is a button.
    filter: Option<f32>,
    make: bool,
    view: bool,
    beside: bool,
    split: bool,
}

/// What a bar is asked to have. A page shows no list to filter, to make a folder in, to look at in
/// another way or to preview, and a bar has the buttons for the last three only where nothing else
/// has them.
#[derive(Clone, Copy, Debug)]
struct Asks {
    is_list: bool,
    /// The filter is in use.
    filters: bool,
    make: bool,
    view: bool,
    beside: bool,
    split: bool,
    refresh: bool,
    /// The filter is as wide at rest as in use, so that the box beside it does not move, unless
    /// the path needs that room.
    steady: bool,
}

impl Fit {
    /// The parts of a bar that is `wide`, whose path wants `least` for its last folder.
    fn new(wide: f32, least: f32, asks: Asks) -> Self {
        let Asks {
            is_list, filters, ..
        } = asks;
        let (is_narrow, is_roomy) = (wide < NARROW, wide >= TIGHT);
        let is_tiny = wide < TINY;
        let mut fit = Self {
            path: None,
            forward: is_roomy,
            up: !is_tiny,
            refresh: false,
            filter: None,
            // It leaves the path as much as the narrowest bar with the button for the preview does.
            make: asks.make && wide >= TIGHT + BUTTON,
            // The one that closes the panel stays longer, and in the menu are more views.
            view: asks.view && !is_tiny && !(asks.split && wide < TINY + BUTTON),
            beside: asks.beside && is_roomy,
            // Where not both have room the menu stays: the panel can be closed in it too.
            split: asks.split && wide >= EDGES + 4.0 * BUTTON + AROUND + PATH,
        };
        if is_list && filters && is_narrow {
            // Nobody types and goes back at once.
            (fit.forward, fit.up) = (false, false);
            fit.filter = Some((wide - fit.taken()).max(120.0));
            return fit;
        }
        // The last folder of the path is worth more than an empty field.
        let ways = fit.taken() + BUTTON + AROUND;
        let has_room = !is_narrow && wide - ways - FILTER >= least;
        if is_list && (filters || has_room) {
            let steady = asks.steady && (filters || wide - ways - ENDS >= least);
            fit.filter = Some(match (wide > 700.0, steady, filters) {
                (true, true, _) => ENDS,
                (true, false, true) => USED,
                _ => FILTER,
            });
        }
        let filter = match fit.filter {
            Some(wide) => wide,
            None if is_list => BUTTON,
            None => 0.0,
        };
        let mut left = wide - ways - filter;
        // It is the first to go where there is little room.
        let is_folded = is_list && fit.filter.is_none();
        if asks.refresh && !is_narrow && !is_folded && left - BUTTON >= least {
            fit.refresh = true;
            left -= BUTTON;
        }
        fit.path = Some(left.max(PATH));
        fit
    }

    /// What the menu and those buttons take that may be left out.
    fn taken(&self) -> f32 {
        let shown = [
            self.forward,
            self.up,
            self.refresh,
            self.make,
            self.view,
            self.beside,
            self.split,
        ];
        let shown = shown.into_iter().filter(|is| *is);
        shown.fold(EDGES + BUTTON, |sum, _| sum + BUTTON)
    }
}

/// The bar of `panel` over its list.
pub fn tools(app: &App, panel: &Panel, rect: Rect) -> El {
    let (look, tab, id) = (&app.look, panel.tab(), panel.id);
    let is_list = !tab.hides_list();
    let filters = is_filtered(tab) || app.underway.filtering == Some(id);
    let split = split_command(app, id);
    // What concerns the view and what is new is in the command bar where that is there.
    let is_view_here = is_list && !has_commands(app, panel, rect);
    let asks = Asks {
        is_list,
        filters,
        make: is_view_here,
        view: is_view_here,
        beside: is_view_here,
        split: split.is_some(),
        refresh: look.is_windows(),
        steady: look.is_windows(),
    };
    // Loose words end where they end, but the end of a box is seen.
    let spare = if look.is_windows() { LEFT_OVER } else { 0.0 };
    let fit = Fit::new(rect.w, least_with_box(app, panel) - spare, asks);
    let way = |command: Command, icon: &'static Icon| way(app, id, command, icon);
    let forward = || way(Command::Forward, &icons::ARROW_RIGHT);
    let up = || way(Command::Up, &icons::ARROW_UP);
    let refresh = || bar_button(app, id, Command::Refresh, &icons::REFRESH_CW).el();
    let filter = is_list.then(|| {
        fit.filter.map_or_else(
            || bar_button(app, id, Command::FocusFilter, &icons::LIST_FILTER).el(),
            |wide| filter(app, panel, wide, filters),
        )
    });
    let key = format!("{id}/more");
    let is_open = says_open(app, &key);
    let more = IconButton::new(look, key, &icons::ELLIPSIS, "Menu")
        .open(is_open)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.run(Command::MainMenu, tx);
        })
        .el();
    rune::row()
        .key(format!("tools/{id}"))
        .size(rect.w, tools_high(app, panel, rect))
        .px(8.0)
        .gap(2.0)
        .items_center()
        .children(fit.path.map(|_| way(Command::Back, &icons::ARROW_LEFT)))
        .children(fit.forward.then(forward))
        .children(fit.up.then(up))
        .children(fit.refresh.then(refresh))
        .children(
            fit.path
                .map(|room| rune::row().mx(4.0).child(crumbs(app, panel, room + spare))),
        )
        .child(rune::el().grow(1.0))
        .children(filter.map(|filter| filter.mr(6.0)))
        .children(fit.make.then(|| make_button(app, panel)))
        .children(fit.view.then(|| view_button(app, panel)))
        .children(fit.beside.then(|| beside_button(app, panel)))
        .children(
            split
                .filter(|_| fit.split)
                .map(|command| split_button(app, id, command)),
        )
        .child(more)
}

pub(super) fn is_filtered(tab: &Tab) -> bool {
    !tab.filter.text.is_empty() || tab.searches_contents()
}

/// The button that makes a folder in the one that `panel` shows.
fn make_button(app: &App, panel: &Panel) -> El {
    let (id, command) = (panel.id, Command::NewFolder);
    // The menu of the trash does not have it either.
    let is_trash = app.place_of(panel.tab()) == Where::Trash;
    bar_button(app, id, command, &icons::FOLDER_PLUS)
        .off(is_trash || !app.can_in(id, command))
        .on_press(move |app: &mut App, tx: &mut Tx| press(app, id, command, tx))
        .el()
}

/// The button for the preview beside the list of `panel`.
pub(super) fn beside_button(app: &App, panel: &Panel) -> El {
    let command = Command::ToggleInspector;
    bar_button(app, panel.id, command, &icons::PANEL_RIGHT)
        .on(panel.inspector)
        .el()
}

/// What the button for a second panel does in the panel `id`, where there is one. The first panel
/// opens another as long as it is alone, and the others close themselves. What closes the second is
/// then where the pointer has just opened it.
pub(super) fn split_command(app: &App, id: Id) -> Option<Command> {
    if !app.settings.split_button {
        None
    } else if app.panels.count() == 1 {
        Some(Command::SplitRight)
    } else {
        (!app.panels.is_first(id)).then_some(Command::ClosePanel)
    }
}

/// The button for `command`, which is one of [`split_command`]'s.
fn split_button(app: &App, id: Id, command: Command) -> El {
    let info = command.info();
    let key = format!("{id}/{}", info.id);
    // Its name is what is on or off, and its help what a press does.
    IconButton::new(&app.look, key, &icons::COLUMNS_2, "Second panel")
        .help(info.title)
        .keys(keys::caps(&app.keymap, command))
        .on(command == Command::ClosePanel)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            // Another such button comes under the pointer. The second press of a double click is
            // not for that one.
            let now = Instant::now();
            let before = app.input.split.replace(now);
            let pause = Duration::from_secs_f64(tx.double_click_interval());
            if before.is_none_or(|before| now - before > pause) {
                app.panels.focus(id);
                app.run(command, tx);
            }
        })
        .el()
}

/// The button that shows how the list of `panel` is drawn and opens the menu of its views.
fn view_button(app: &App, panel: &Panel) -> El {
    let (tab, id) = (panel.tab(), panel.id);
    let help = tab.scope.map_or("View", view_help);
    let (key, icon) = (format!("{id}/view"), mode_icon(tab.mode()));
    let is_open = says_open(app, &key);
    let button = IconButton::new(&app.look, key, icon, "View")
        .help(help)
        .open(is_open)
        .dotted(tab.scope.is_some())
        .on_press(move |app: &mut App, tx: &mut Tx| app.view_menu(id, tx));
    with_quick_menu(button.el(), id)
}

/// Whether the menu of the button `key` is open, which buttons say in the manner of Windows.
fn says_open(app: &App, key: &str) -> Option<bool> {
    app.look.is_windows().then(|| app.is_open_under(key))
}

/// What there is to say of the view of a folder that is saved for `scope`.
pub(super) fn view_help(scope: SaveScope) -> &'static str {
    match scope {
        SaveScope::ThisFolder => "View, saved for this folder",
        SaveScope::Subfolders => "View, saved for this folder and those in it",
    }
}

/// `button`, that of the views in the panel `id`, which has the quick menu for the other button of
/// the pointer.
pub(super) fn with_quick_menu(button: El, id: Id) -> El {
    button.on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
        app.panels.focus(id);
        app.run(Command::QuickMenu, tx);
    })
}

/// The field that filters the list of `panel`, with its buttons while it is `used`.
fn filter(app: &App, panel: &Panel, wide: f32, used: bool) -> El {
    field(app, panel, wide, used)
}

/// The same for a bar of another style. In that of macOS the glass around it is its ground.
pub(super) fn field(app: &App, panel: &Panel, wide: f32, used: bool) -> El {
    let (look, tab, id) = (&app.look, panel.tab(), panel.id);
    let clear = is_filtered(tab).then(|| {
        IconButton::new(look, format!("{id}/clear"), &icons::WINDOW_CLOSE, "Clear")
            .size(24.0)
            .on_press(move |app: &mut App, tx: &mut Tx| app.clear_filter(id, tx))
            .el()
    });
    let ends = (used && wide >= ENDS).then(|| filter_buttons(app, panel));
    let hint = if tab.searches_contents() {
        "Find in files…"
    } else {
        "Filter"
    };
    let field = TextField::new(look, filter_key(id), &tab.filter, "Filter")
        .hint(hint)
        .spans(filter_spans(look, tab))
        .icon(if look.is_mac() {
            &icons::SEARCH
        } else {
            &icons::LIST_FILTER
        })
        .wrong(!tab.wanted().mistakes_at.is_empty())
        .end(ends.into_iter().flatten().chain(clear));
    let field = if look.is_mac() { field.bare() } else { field };
    let field = field.el(
        move |app: &mut App| {
            // The panel is there as long as its field is.
            match app.panels.get_mut(id) {
                Some(panel) => &mut panel.tab_mut().filter,
                None => &mut app.input.nowhere,
            }
        },
        move |app: &mut App, _: &mut Tx| {
            app.panels.focus(id);
            if let Some(tab) = app.tab_of_mut(id) {
                tab.filter_changed();
            }
        },
        move |app: &mut App, tx: &mut Tx| app.filter_done(id, tx),
    );
    rune::row().w(wide).child(field.grow(1.0))
}

/// The button of `command` in the bar of the panel `id`.
fn bar_button<'a>(app: &'a App, id: Id, command: Command, icon: &'static Icon) -> IconButton<'a> {
    let key = format!("{id}/{}", command.info().id);
    IconButton::new(&app.look, key, icon, command.info().title)
        .keys(keys::caps(&app.keymap, command))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.run(command, tx);
        })
}

/// Back, Forward or Up, which says where it leads. Held or pressed with the other button, the
/// first two show all places on that way.
fn way(app: &App, id: Id, command: Command, icon: &'static Icon) -> El {
    let button = bar_button(app, id, command, icon);
    let Some(to) = app.leads(id, command) else {
        return button.off(true).el();
    };
    let to = app.name_of(&to);
    let button = button.help(format!("{} to {to}", command.info().title));
    if command == Command::Up {
        return button.el();
    }
    let menu = move |app: &mut App, tx: &mut Tx| app.way_menu(id, command == Command::Back, tx);
    button
        .el()
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| menu(app, tx))
        .on_long_press(move |app: &mut App, _, tx: &mut Tx| menu(app, tx))
}

/// The key of the filter of a panel.
pub fn filter_key(panel: u64) -> String {
    format!("filter/{panel}")
}

/// The sign of a way to show a list.
pub(super) fn mode_icon(mode: Mode) -> &'static Icon {
    match mode {
        Mode::Details => &icons::LIST,
        Mode::Tree => &icons::LIST_TREE,
        Mode::Names => &icons::ROWS_2,
        Mode::Tiles(_) => &icons::LAYOUT_GRID,
        Mode::Columns => &icons::COLUMNS_3,
        Mode::Stack => &icons::GALLERY_HORIZONTAL_END,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is on a bar of `wide` with this in it, and how wide all of that is.
    fn total(fit: Fit, is_list: bool) -> f32 {
        let back = if fit.path.is_some() {
            BUTTON + AROUND
        } else {
            0.0
        };
        let filter = if is_list { BUTTON } else { 0.0 };
        fit.taken() + back + fit.path.unwrap_or_default() + fit.filter.unwrap_or(filter)
    }

    /// A bar over a list, which has the buttons for the view or leaves them to another.
    fn asks(view: bool, filters: bool) -> Asks {
        Asks {
            is_list: true,
            filters,
            make: false,
            view,
            beside: view,
            split: false,
            refresh: false,
            steady: false,
        }
    }

    #[test]
    fn a_box_stays_as_it_is_when_the_filter_beside_it_is_used() {
        for wide in [720.0, 900.0, 1400.0] {
            let [rest, used] = [false, true].map(|filters| {
                let asks = Asks {
                    steady: true,
                    refresh: true,
                    ..asks(false, filters)
                };
                Fit::new(wide, 130.0, asks)
            });
            assert_eq!(rest, used, "{wide}");
            assert!(rest.filter.is_some_and(|wide| wide >= ENDS));
        }
    }

    #[test]
    fn refresh_is_the_first_to_go_and_takes_no_room_that_the_path_needs() {
        let with = |wide: f32, least: f32, filters: bool| {
            let asks = Asks {
                refresh: true,
                ..asks(false, filters)
            };
            Fit::new(wide, least, asks)
        };
        let wide = with(900.0, 130.0, false);
        assert!(wide.refresh && wide.forward && wide.up && wide.filter.is_some());
        for (wide, least) in [(500.0, 130.0), (600.0, 260.0), (900.0, 640.0)] {
            let fit = with(wide, least, false);
            assert!(!fit.refresh && fit.up, "{wide}: {fit:?}");
        }
        for wide in (240..1200).step_by(10) {
            let wide = f32::from(u16::try_from(wide).unwrap());
            let fit = with(wide, 220.0, false);
            assert!(!fit.refresh || fit.path.unwrap() >= 220.0, "{fit:?}");
        }
    }

    #[test]
    fn all_that_is_on_a_bar_fits_in_it() {
        for wide in (210..1600).step_by(10) {
            let wide = f32::from(u16::try_from(wide).unwrap());
            for asks in [
                asks(true, false),
                asks(true, true),
                asks(false, false),
                asks(false, true),
                Asks {
                    is_list: false,
                    ..asks(false, false)
                },
            ] {
                for on in 0..8 {
                    let [split, refresh, make] = [1, 2, 4].map(|bit| on & bit != 0);
                    let asks = Asks {
                        make,
                        split,
                        refresh,
                        ..asks
                    };
                    let fit = Fit::new(wide, 130.0, asks);
                    assert!(total(fit, asks.is_list) <= wide + 0.1, "{wide}: {fit:?}");
                    assert!((refresh || !fit.refresh) && (make || !fit.make));
                }
            }
        }
    }

    #[test]
    fn no_other_button_goes_for_that_of_a_folder_and_the_path_keeps_its_room() {
        for split in [false, true] {
            let fit = |wide: f32, make: bool| {
                let asks = Asks {
                    make,
                    split,
                    ..asks(true, false)
                };
                Fit::new(wide, 130.0, asks)
            };
            // The field beside a path leaves it 130 here.
            let least = fit(TIGHT, false).path.unwrap().min(130.0);
            for wide in (210..1600).step_by(10) {
                let wide = f32::from(u16::try_from(wide).unwrap());
                let (with, without) = (fit(wide, true), fit(wide, false));
                let others = |fit: Fit| (fit.forward, fit.up, fit.view, fit.beside, fit.split);
                assert_eq!(others(with), others(without), "{wide}");
                assert!(
                    !with.make || with.path.unwrap() >= least,
                    "{wide}: {with:?}"
                );
            }
            assert!(!fit(TIGHT, true).make && fit(TIGHT + BUTTON, true).make);
        }
    }

    #[test]
    fn a_narrow_bar_has_the_path_or_the_field() {
        let fit = Fit::new(480.0, 130.0, asks(true, false));
        assert!(fit.path.is_some() && fit.filter.is_none() && fit.up);
        let fit = Fit::new(480.0, 130.0, asks(true, true));
        assert!(fit.path.is_none() && fit.filter.is_some() && !fit.up);
        // The name of the folder is worth more than an empty field, and less than one in use.
        let fit = Fit::new(600.0, 400.0, asks(true, false));
        assert!(fit.path.is_some() && fit.filter.is_none());
        let fit = Fit::new(600.0, 400.0, asks(true, true));
        assert!(fit.path.is_some() && fit.filter == Some(FILTER));
    }

    #[test]
    fn a_button_that_is_elsewhere_leaves_its_room_to_the_path() {
        for wide in [480.0, 700.0, 1200.0] {
            let [with, without] = [true, false].map(|has_view| {
                let asks = Asks {
                    view: has_view,
                    ..asks(true, false)
                };
                let fit = Fit::new(wide, 130.0, asks);
                assert_eq!(fit.view, has_view);
                fit.path.unwrap() + fit.filter.unwrap_or(BUTTON)
            });
            assert!((without - with - BUTTON).abs() < 0.1, "{wide}");
        }
    }
}
