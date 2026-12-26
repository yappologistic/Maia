//! The bar of a panel: the way back, its path, its filter and how it is shown.

use maia_config::Command;
use maia_fs::look::SaveScope;
use maia_ui::{IconButton, TextField, icons, style};
use rune::{El, Icon, Tx};

use super::path::{crumbs, least};
use crate::app::App;
use crate::find::{filter_buttons, filter_note, filter_spans};
use crate::frame::Rect;
use crate::keys;
use crate::list::Mode;
use crate::panel::Panel;
use crate::panels::Id;

/// The width of the filter, and while it is used.
const FILTER: f32 = 190.0;
const USED: f32 = 280.0;
/// The least width of it that has room for its own buttons beside what is typed.
const ENDS: f32 = 240.0;

/// A bar narrower than this leaves out what the menu and the keys have as well.
const TIGHT: f32 = 380.0;
/// One narrower than this has only the way back, the filter and the menu beside the path.
pub const TINY: f32 = 280.0;
/// One button with the room after it.
const BUTTON: f32 = 34.0;

/// The bar of `panel` over its list.
pub fn tools(app: &App, panel: &Panel, rect: Rect) -> El {
    let (look, tab, id) = (&app.look, panel.tab(), panel.id);
    let button = |command: Command, icon: &'static Icon| bar_button(app, id, command, icon);
    let way = |command: Command, icon: &'static Icon| way(app, id, command, icon);
    let narrow = rect.w < 520.0;
    let back = way(Command::Back, &icons::ARROW_LEFT);
    let on = way(Command::Forward, &icons::ARROW_RIGHT);
    let up = way(Command::Up, &icons::ARROW_UP);
    let saved = match tab.scope {
        None => "View",
        Some(SaveScope::ThisFolder) => "View, saved for this folder",
        Some(SaveScope::Subfolders) => "View, saved for this folder and those in it",
    };
    let view = IconButton::new(look, format!("{id}/view"), mode_icon(tab.mode()), "View")
        .help(saved)
        .dotted(tab.scope.is_some())
        .on_press(move |app: &mut App, tx: &mut Tx| app.view_menu(id, tx))
        .el()
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
            app.panels.focus(id);
            app.run(Command::QuickMenu, tx);
        });
    let beside = button(Command::ToggleInspector, &icons::PANEL_RIGHT)
        .on(panel.inspector)
        .el();
    let more = IconButton::new(look, format!("{id}/more"), &icons::ELLIPSIS, "Menu")
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.run(Command::MainMenu, tx);
        })
        .el();
    // A page shows no list to filter, to look at in another way or to preview.
    let is_list = tab.page.is_none();
    let inside = tab.searches_contents();
    let filtering = !tab.filter.text.is_empty() || inside;
    let in_use = filtering || app.filtering == Some(id);
    let (tight, tiny) = (rect.w < TIGHT, rect.w < TINY);
    let buttons = |count: f32| count * 32.0 + 36.0;
    let beside_path = buttons(6.0) + FILTER + 2.0;
    // The last folder of the path is worth more than an empty field.
    let folded = !in_use && (narrow || rect.w - beside_path < least(app, panel));
    // A narrow bar that is being typed in has no room for the way back.
    let ways = !narrow || folded || !is_list;
    // The buttons, the filter, and what is between them.
    let rest = match (ways, tight) {
        // A page has no filter and no views, only the ways and the rest.
        _ if !is_list => buttons(4.0) - f32::from(u8::from(tight) + u8::from(tiny)) * BUTTON,
        (true, false) => buttons(6.0),
        (true, true) if tiny => buttons(6.0) - 4.0 * BUTTON,
        (true, true) => buttons(6.0) - 2.0 * BUTTON,
        (false, false) => buttons(3.0),
        (false, true) if tiny => buttons(3.0) - 2.0 * BUTTON,
        (false, true) => buttons(3.0) - BUTTON,
    };
    let box_wide = if !is_list {
        0.0
    } else if folded {
        32.0
    } else if narrow {
        (rect.w - rest).max(120.0)
    } else if in_use && rect.w > 700.0 {
        USED
    } else {
        FILTER + 2.0
    };
    let filter = if folded {
        button(Command::FocusFilter, &icons::LIST_FILTER).el()
    } else {
        let clear = filtering.then(|| {
            IconButton::new(look, format!("{id}/clear"), &icons::WINDOW_CLOSE, "Clear")
                .size(24.0)
                .on_press(move |app: &mut App, tx: &mut Tx| app.clear_filter(id, tx))
                .el()
        });
        let wrong = !tab.wanted().mistakes_at.is_empty();
        let ends = if in_use && box_wide >= ENDS {
            filter_buttons(app, panel)
        } else {
            Vec::new()
        };
        let hint = if inside { "Find in files…" } else { "Filter" };
        let field = TextField::new(look, filter_key(id), &tab.filter, "Filter")
            .hint(hint)
            .spans(filter_spans(look, tab))
            .icon(&icons::LIST_FILTER)
            .wrong(wrong)
            .end(ends.into_iter().chain(clear))
            .el(
                move |app: &mut App| {
                    // The panel is there as long as its field is.
                    match app.panels.get_mut(id) {
                        Some(panel) => &mut panel.tab_mut().filter,
                        None => &mut app.nowhere,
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
        rune::row().w(box_wide).child(field.grow(1.0))
    };
    let room = (rect.w - rest - box_wide).max(80.0);
    let path = match &app.typing_path {
        Some((typed, edit)) if *typed == id => TextField::new(look, path_key(id), edit, "Path")
            .bare()
            .el(
                |app: &mut App| match &mut app.typing_path {
                    Some((_, edit)) => edit,
                    None => &mut app.nowhere,
                },
                |_: &mut App, _: &mut Tx| {},
                move |app: &mut App, tx: &mut Tx| app.path_done(id, tx),
            )
            .w(room),
        _ => crumbs(app, panel, room),
    };
    rune::row()
        .key(format!("tools/{id}"))
        .size(rect.w, style::TOOLS)
        .px(8.0)
        .gap(2.0)
        .items_center()
        .children(ways.then_some(back))
        .children((ways && !tight).then_some(on))
        .children((ways && !tiny).then_some(up))
        .children(ways.then(|| rune::row().mx(4.0).child(path)))
        .child(rune::el().grow(1.0))
        .children(
            is_list
                .then(|| [filter, rune::el().w(4.0)])
                .into_iter()
                .flatten(),
        )
        .children((is_list && !tiny).then_some(view))
        .children((is_list && !tight).then_some(beside))
        .child(more)
        .children(filter_note(app, panel).filter(|_| is_list))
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
    let to = app.name_of_path(&to);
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

/// The key of the field a path is typed in.
pub fn path_key(panel: u64) -> String {
    format!("path/{panel}")
}

fn mode_icon(mode: Mode) -> &'static Icon {
    match mode {
        Mode::Details => &icons::LIST,
        Mode::Tree => &icons::LIST_TREE,
        Mode::Names => &icons::ROWS_2,
        Mode::Tiles(_) => &icons::LAYOUT_GRID,
        Mode::Columns => &icons::COLUMNS_3,
        Mode::Stack => &icons::GALLERY_HORIZONTAL_END,
    }
}
