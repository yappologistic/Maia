//! The toolbar of a panel: the way back, the name of the folder, how it is shown and the field to
//! find something in it, on glass. What there is no room for is in the menu at its end.

use maia_config::Command;
use maia_fs::look::GroupBy;
use maia_ui::{Look, icons, line};
use rune::{El, Icon, TextStyle, Tx};

use super::{ABOVE, GLASS, TOOL, Tool, bar_inks, on_glass, said_ink, toggle};
use crate::app::App;
use crate::chrome::commands::press;
use crate::chrome::tools::{self, is_filtered, split_command};
use crate::frame::Rect;
use crate::frame::mac::BAR;
use crate::list::Mode;
use crate::menus::Where;
use crate::panel::Panel;
use crate::panels::Id;

/// The name of the folder.
const TITLE: TextStyle = TextStyle::new(15.0, 600.0).lh(20.0);
/// The room that a name has at least before a group gives way, and what is before it.
const NAME: f32 = 90.0;
const BEFORE: f32 = 12.0;
/// Between two groups.
const APART: f32 = 18.0;
/// The same after the buttons for the ways to show a folder, which Finder has closer to their menu.
const APART_VIEWS: f32 = 16.25;
/// The button of the menu of views, which has an arrow too.
const MENU: f32 = 43.5;
/// The button that brings the field, which is as wide as it is high.
const ROUND: f32 = 37.0;
/// The field, and the least of it that can be typed in.
const FIELD: f32 = 220.0;
const LEAST: f32 = 120.0;

/// How the buttons of a group stand: the room at its ends, and between two.
type Stand = [f32; 2];
/// Of buttons that are parts of one choice.
const CHOICE: Stand = [3.0, 2.0];
/// Of Back and Forward.
const WAYS: Stand = [1.5, 2.0];
/// How large the signs of these two are, which Finder has smaller than the others, and how far
/// those of macOS stand from the middle of their square, to the side they point to.
const WAY_SIGN: f32 = 17.0;
const WAY_ASIDE: f32 = 1.45;
/// Of one by itself.
const ALONE: Stand = [1.5, 0.0];
/// Of buttons that each do something else.
const DEEDS: Stand = [1.0, 3.0];

/// How wide a group of buttons with these widths is.
fn group_of(widths: &[f32], [around, between]: Stand) -> f32 {
    let gaps = widths.len().saturating_sub(1) as f32 * between;
    widths.iter().sum::<f32>() + gaps + 2.0 * around
}

/// What a toolbar has room for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Fit {
    /// Back and Forward.
    ways: bool,
    /// The buttons for the ways to show a folder.
    modes: bool,
    /// The menu of these.
    view: bool,
    make: bool,
    beside: bool,
    split: bool,
    /// The field as wide as this. With none it is a button.
    field: Option<f32>,
}

/// What a toolbar is asked to have.
#[derive(Clone, Copy, Debug)]
struct Asks {
    is_list: bool,
    /// The field is in use.
    filters: bool,
    split: bool,
}

impl Fit {
    /// The parts of a toolbar with `room` points between its start and its end.
    fn new(room: f32, asks: Asks) -> Self {
        let mut it = Self::default();
        if asks.is_list && asks.filters {
            // What is typed is worth more than all the buttons.
            it.field = Some(LEAST);
            let left = room - it.taken(asks);
            it.field = Some((LEAST + left).clamp(TOOL[0], FIELD).floor());
        }
        // From what is missed most to what the menu of views has as well.
        let parts: [fn(&mut Self, Asks); 7] = [
            |fit, _| fit.ways = true,
            |fit, asks| fit.view = asks.is_list,
            |fit, asks| fit.split = asks.split,
            |fit, asks| fit.beside = asks.is_list,
            |fit, asks| fit.make = asks.is_list,
            |fit, asks| fit.modes = asks.is_list,
            |fit, asks| {
                if asks.is_list && !asks.filters {
                    fit.field = Some(FIELD);
                }
            },
        ];
        for add in parts {
            let mut with = it;
            add(&mut with, asks);
            // What comes after it does not take its place, even where that is smaller: it would go
            // again when the window is made wider.
            if with.taken(asks) > room {
                break;
            }
            it = with;
        }
        it
    }

    /// How many buttons are in the group with the menu, which is always there.
    fn deeds(&self) -> usize {
        let shown = [self.make, self.beside, self.split];
        1 + shown.into_iter().filter(|is| *is).count()
    }

    /// The least that all of it takes, with the name of the folder.
    fn taken(&self, asks: Asks) -> f32 {
        let [tool, _] = TOOL;
        let ways = if self.ways {
            group_of(&[tool; 2], WAYS)
        } else {
            0.0
        };
        let name = if self.field.is_some() && !self.ways {
            0.0
        } else {
            NAME
        };
        let mut all = ways + BEFORE + name + group_of(&vec![tool; self.deeds()], DEEDS) + APART;
        if self.modes {
            all += group_of(&[tool; 4], CHOICE) + APART;
        }
        if self.view {
            all += group_of(&[MENU], CHOICE) + APART;
        }
        if asks.is_list {
            all += self.field.unwrap_or(ROUND) + APART;
        }
        all
    }
}

/// The toolbar of `panel` at `rect`. `lead` is where one begins that has the window's buttons at
/// its start, as there is no sidebar for them.
pub fn bar(app: &App, panel: &Panel, rect: Rect, lead: f32) -> El {
    let (look, tab, id) = (&app.look, panel.tab(), panel.id);
    let is_first = rect.x <= 0.0 && rect.y <= 0.0;
    let own = is_first.then(|| group(app, ALONE, [toggle(app)]));
    let start = if is_first { lead } else { ABOVE };
    let used = start + ABOVE + if is_first { ROUND + ABOVE } else { 0.0 };
    let is_list = !tab.hides_list();
    let filters = is_filtered(tab) || app.underway.filtering == Some(id);
    let split = split_command(app, id);
    let asks = Asks {
        is_list,
        filters,
        split: split.is_some(),
    };
    let fit = Fit::new((rect.w - used).max(0.0), asks);
    panel.shows_views.set(fit.view);
    let ways = fit.ways.then(|| {
        let back = way(app, id, Command::Back, &icons::CHEVRON_LEFT);
        let forward = way(app, id, Command::Forward, &icons::CHEVRON_RIGHT);
        group(app, WAYS, [back.child(parting(look)), forward]).key("ways")
    });
    let deeds = [
        fit.make.then(|| make(app, panel)),
        fit.beside.then(|| beside(app, panel)),
        split.filter(|_| fit.split).map(|command| {
            Tool {
                on: Some(command == Command::ClosePanel),
                ..Tool::of(app, id, command, &icons::COLUMNS_2)
            }
            .el()
            .on_press(move |app: &mut App, tx: &mut Tx| press(app, id, command, tx))
        }),
        Some(more(app, id)),
    ];
    let search = is_list.then(|| search(app, panel, fit.field, filters));
    rune::row()
        .key(format!("tools/{id}"))
        .size(rect.w, BAR)
        .pl(start)
        .pr(ABOVE)
        .items_center()
        .role("toolbar")
        .window_drag()
        .children(own.map(|own| own.key("own").mr(ABOVE)))
        .children(ways)
        .child(title(app, panel))
        .children(
            fit.modes
                .then(|| stays(look, "modes", modes(app, panel)).ml(APART)),
        )
        .children(
            fit.view.then(|| {
                stays(look, "view", group(app, CHOICE, [view(app, panel)])).ml(APART_VIEWS)
            }),
        )
        .child(
            stays(
                look,
                "deeds",
                group(app, DEEDS, deeds.into_iter().flatten()),
            )
            .ml(APART),
        )
        .children(search.map(|search| stays(look, "search", search).ml(APART)))
}

/// `group`, the one called `key` of those at the end of the toolbar. It goes to its other place and
/// size when the field takes more room or less, and stays where it is when the sidebar comes or goes:
/// it does this as the panel does that, so that one makes up for the other.
fn stays(look: &Look, key: &str, group: El) -> El {
    look.moves(group.key(key.to_owned()))
}

/// The field that filters the list, `wide` points wide and in use while it `filters`, or the
/// button that brings it.
fn search(app: &App, panel: &Panel, wide: Option<f32>, filters: bool) -> El {
    if let Some(wide) = wide {
        let field = tools::field(app, panel, wide - 20.0, filters);
        let field = field.instant_changes();
        let field = rune::row().h(GLASS).px(10.0).items_center().child(field);
        return on_glass(&app.look, field);
    }
    let (id, command) = (panel.id, Command::FocusFilter);
    let tool = Tool {
        name: "Filter".into(),
        ..Tool::of(app, id, command, &icons::SEARCH)
    };
    let tool = tool.el().on_press(move |app: &mut App, tx: &mut Tx| {
        app.panels.focus(id);
        app.run(command, tx);
    });
    group(app, ALONE, [tool])
}

/// Buttons on one piece of glass.
fn group(app: &App, [around, between]: Stand, tools: impl IntoIterator<Item = El>) -> El {
    let row = rune::row()
        .h(GLASS)
        .px(around)
        .gap(between)
        .items_center()
        .children(tools.into_iter().map(El::instant_changes));
    on_glass(&app.look, row)
}

/// The line between a button and the next, which neither of them covers.
fn parting(look: &Look) -> El {
    rune::el()
        .pin(None, Some(4.0), Some(-1.5), Some(4.0))
        .w(1.0)
        .inert()
        .fill(look.colors.hover)
}

/// The name of the folder. All of it moves the window, and its menu has what the path has.
fn title(app: &App, panel: &Panel) -> El {
    let (tab, id) = (panel.tab(), panel.id);
    let path = tab.path.clone();
    let ink = said_ink(&app.look, bar_inks(&app.look)[0]);
    let name = line(app.title_of(tab), TITLE, ink).truncate().min_w(0.0);
    let row = rune::row()
        .key(format!("title/{id}"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(GLASS)
        .pl(BEFORE)
        .items_center()
        .role("heading")
        .window_drag()
        .child(name);
    if tab.hides_list() {
        return row;
    }
    row.on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
        app.crumb_menu(id, path.clone(), tx);
    })
}

/// Back or Forward, which says where it leads. Held or pressed with the other button it shows all
/// places on that way.
fn way(app: &App, id: Id, command: Command, icon: &'static Icon) -> El {
    let aside = match command {
        _ if !maia_ui::sf::is_read() => 0.0,
        Command::Back => WAY_ASIDE,
        _ => -WAY_ASIDE,
    };
    let tool = Tool {
        sign: WAY_SIGN,
        aside,
        ..Tool::of(app, id, command, icon)
    };
    let Some(to) = app.leads(id, command) else {
        return Tool { off: true, ..tool }.el();
    };
    let tool = Tool {
        name: format!("{} to {}", command.info().title, app.name_of(&to)),
        ..tool
    };
    let menu = move |app: &mut App, tx: &mut Tx| app.way_menu(id, command == Command::Back, tx);
    tool.el()
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.run(command, tx);
        })
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| menu(app, tx))
        .on_long_press(move |app: &mut App, _, tx: &mut Tx| menu(app, tx))
}

/// The four ways to show a folder that Finder has too.
fn modes(app: &App, panel: &Panel) -> El {
    let (id, mode) = (panel.id, panel.tab().mode());
    // The list of Finder has an arrow at each folder, and none with groups.
    let list = match panel.tab().settings.group {
        GroupBy::None => Command::ViewTree,
        _ => Command::ViewDetails,
    };
    let all = [
        (
            Command::ViewMedium,
            &icons::LAYOUT_GRID,
            matches!(mode, Mode::Tiles(_)),
        ),
        (
            list,
            &icons::LIST,
            matches!(mode, Mode::Details | Mode::Tree | Mode::Names),
        ),
        (
            Command::ViewColumns,
            &icons::COLUMNS_3,
            mode == Mode::Columns,
        ),
        (
            Command::ViewStack,
            &icons::GALLERY_HORIZONTAL_END,
            mode == Mode::Stack,
        ),
    ];
    let chosen = all.iter().position(|(_, _, is_on)| *is_on);
    let tools = all.into_iter().enumerate();
    let tools = tools.map(|(at, (command, icon, is_on))| {
        let tool = Tool {
            on: Some(is_on),
            ..Tool::of(app, id, command, icon)
        };
        let tool = tool.el().on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            // The one that is on stays so, and keeps the size that was chosen.
            if !is_on || command == Command::ViewTree && mode != Mode::Tree {
                app.run(command, tx);
            }
        });
        // There is a line between two of which neither is the chosen one.
        let is_last = at + 1 == 4;
        let has_line = !is_last && chosen != Some(at) && chosen != Some(at + 1);
        tool.children(has_line.then(|| parting(&app.look)))
    });
    group(app, CHOICE, tools)
}

/// The button of the menu of all views, of the order and of the groups.
fn view(app: &App, panel: &Panel) -> El {
    let (tab, id) = (panel.tab(), panel.id);
    let tool = Tool {
        wide: MENU,
        menu: true,
        on: app.is_open_under(&format!("{id}/view")).then_some(true),
        ..Tool::new(
            &app.look,
            format!("{id}/view"),
            &icons::GROUP,
            tab.scope.map_or("View", tools::view_help),
        )
    };
    let button = tool
        .el()
        .on_press(move |app: &mut App, tx: &mut Tx| app.view_menu(id, tx));
    tools::with_quick_menu(button, id)
}

/// The button that makes a folder in the one that `panel` shows.
fn make(app: &App, panel: &Panel) -> El {
    let (id, command) = (panel.id, Command::NewFolder);
    let is_trash = app.place_of(panel.tab()) == Where::Trash;
    let off = is_trash || !app.can_in(id, command);
    let tool = Tool {
        off,
        ..Tool::of(app, id, command, &icons::FOLDER_PLUS)
    };
    if off {
        return tool.el();
    }
    tool.el()
        .on_press(move |app: &mut App, tx: &mut Tx| press(app, id, command, tx))
}

/// The button of the preview beside the list.
fn beside(app: &App, panel: &Panel) -> El {
    let (id, command) = (panel.id, Command::ToggleInspector);
    let tool = Tool {
        on: Some(panel.inspector),
        ..Tool::of(app, id, command, &icons::PANEL_RIGHT)
    };
    tool.el().on_press(move |app: &mut App, tx: &mut Tx| {
        app.panels.focus(id);
        app.run(command, tx);
    })
}

/// The button of the menu, which has everything that is not in the toolbar.
fn more(app: &App, id: Id) -> El {
    let key = format!("{id}/more");
    let tool = Tool {
        on: app.is_open_under(&key).then_some(true),
        ..Tool::new(&app.look, key, &icons::ELLIPSIS, "Menu")
    };
    tool.el().on_press(move |app: &mut App, tx: &mut Tx| {
        app.panels.focus(id);
        app.run(Command::MainMenu, tx);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_that_is_in_a_toolbar_has_room_in_it() {
        for room in 0..1600_u16 {
            let room = f32::from(room);
            for bits in 0..8 {
                let [is_list, filters, split] = [1, 2, 4].map(|bit| bits & bit != 0);
                let asks = Asks {
                    is_list,
                    filters: filters && is_list,
                    split,
                };
                let fit = Fit::new(room, asks);
                assert_eq!(
                    fit.field.is_some(),
                    asks.filters || fit.field == Some(FIELD)
                );
                assert!(!fit.split || split);
                assert!(is_list || !(fit.modes || fit.view || fit.make || fit.beside));
                // The narrowest toolbar of a panel has the menu and the field or its button.
                if room >= 260.0 {
                    assert!(fit.taken(asks) <= room, "{room}: {fit:?}");
                }
            }
        }
    }

    /// A window that is made wider takes no button away.
    #[test]
    fn a_wider_toolbar_has_no_less() {
        for bits in 0..8 {
            let [is_list, filters, split] = [1, 2, 4].map(|bit| bits & bit != 0);
            let asks = Asks {
                is_list,
                filters: filters && is_list,
                split,
            };
            let parts = |room: u16| {
                let fit = Fit::new(f32::from(room), asks);
                let has = [
                    fit.ways, fit.view, fit.split, fit.modes, fit.beside, fit.make,
                ];
                (has, fit.field.unwrap_or_default())
            };
            for room in 1..1600 {
                let ((before, field), (now, wider)) = (parts(room - 1), parts(room));
                let is_less = before.iter().zip(now).any(|(had, has)| *had && !has);
                assert!(!is_less, "{asks:?} at {room}: {before:?}, {now:?}");
                assert!(wider >= field, "{asks:?} at {room}: {field}, {wider}");
            }
            let all = [true, is_list, split, is_list, is_list, is_list];
            let field = if is_list { FIELD } else { 0.0 };
            assert_eq!(parts(1600), (all, field), "all of it has room at last");
        }
    }
}
