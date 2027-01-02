//! Tabs between panels, more windows, and the view a folder keeps.

use std::path::{Path, is_separator};

use maia_config::Command;
use maia_config::settings::Startup;
use maia_fs::look::SaveScope;

use super::Stage;
use crate::app::App;
use crate::tab::Moment;

fn tabs(stage: &mut Stage) -> Vec<Vec<String>> {
    let app = stage.app();
    let leaves = app.panels.tree.leaves();
    let panels = leaves.iter().filter_map(|id| app.panels.get(*id));
    let names = panels.map(|panel| panel.tabs().iter().map(crate::tab::Tab::title).collect());
    names.collect()
}

fn tab(stage: &mut Stage, name: &str) -> (f32, f32) {
    let key = stage.called("tab", name);
    stage.at(&key)
}

/// The key of the tab on the folder `name`.
fn tab_key(stage: &Stage, name: &str) -> String {
    let panels = &stage.window.state.panels;
    let mut tabs = panels.iter().flat_map(crate::panel::Panel::tabs);
    let is_it = |tab: &&crate::tab::Tab| tab.title() == name;
    format!("tab/{}", tabs.find(is_it).unwrap().id)
}

fn panel(stage: &mut Stage, at: usize) -> [f32; 4] {
    let id = stage.app().panels.tree.leaves()[at];
    let elements = stage.window.elements();
    let key = format!("panel/{id}");
    let found = elements.iter().find(|it| it.key.as_ref() == Some(&key));
    found.unwrap().rect
}

fn two_tabs() -> Stage {
    let mut stage = Stage::new(&["one/a.txt", "two/b.txt"]);
    stage.go("one");
    stage.run(Command::NewTab);
    stage.go("two");
    stage
}

#[test]
fn a_tab_let_go_at_a_side_becomes_a_panel_and_goes_back_into_the_other() {
    let mut stage = two_tabs();
    let [x, y, w, h] = panel(&mut stage, 0);
    let from = tab(&mut stage, "one");
    stage.carry(from, (x + w * 0.95, y + h * 0.5));
    assert_eq!(tabs(&mut stage), [["two"], ["one"]]);
    assert!(stage.app().underway.docking.is_none());

    // Into the middle of the other: the panel that was left empty is gone.
    let [x, y, w, h] = panel(&mut stage, 0);
    let from = tab(&mut stage, "one");
    stage.carry(from, (x + w * 0.5, y + h * 0.5));
    assert_eq!(tabs(&mut stage), [["two", "one"]]);
    assert_eq!(stage.app().tab().title(), "one");
}

#[test]
fn ctrl_leaves_the_tab_and_its_own_panel_takes_nothing() {
    let mut stage = two_tabs();
    let [x, y, w, h] = panel(&mut stage, 0);
    let from = tab(&mut stage, "one");
    stage.carry(from, (x + w * 0.5, y + h * 0.5));
    assert_eq!(tabs(&mut stage), [["one", "two"]], "it is there already");
    stage.hold("copying");
    stage.carry(from, (x + w * 0.5, y + h * 0.95));
    stage.hold("");
    assert_eq!(tabs(&mut stage), [vec!["one", "two"], vec!["one"]]);
}

#[test]
fn a_view_is_kept_for_a_folder_for_all_below_it_or_for_every_one() {
    let mut stage = Stage::new(&["one/inner/a.txt", "two/b.txt"]);
    stage.go("one");
    stage.run(Command::ViewLarge);
    let large = stage.app().tab().settings.zoom;
    let keep = |stage: &mut Stage, name: &str| {
        stage.run(Command::SavedView);
        let line = stage.called("menuitemcheckbox", name);
        stage.click(&line);
    };
    keep(&mut stage, "For This and All Below");
    assert_eq!(stage.app().tab().scope, Some(SaveScope::Subfolders));
    stage.go("two");
    stage.run(Command::ViewDetails);
    let plain = stage.app().tab().settings.zoom;
    assert!(plain < large);
    stage.go("one/inner");
    assert_eq!(stage.app().tab().settings.zoom, large);
    stage.go("two");
    assert_eq!(stage.app().tab().settings.zoom, plain);
    stage.go("one");
    keep(&mut stage, "Nowhere");
    assert!(stage.app().saved.views.is_empty());

    stage.run(Command::SavedView);
    let line = stage.called("menuitem", "Use for Every Folder");
    stage.click(&line);
    let usual = stage.app().saved.default_view.clone();
    assert_eq!(usual.map(|view| view.zoom), Some(large));
}

/// Also when it was chosen in a folder with a view of its own.
#[test]
fn a_view_for_every_folder_is_that_of_this_tab_a_new_one_and_a_split() {
    let mut stage = Stage::new(&["one/a.txt", "two/b.txt"]);
    stage.go("one");
    stage.run(Command::ViewLarge);
    stage.run(Command::SavedView);
    stage.click(&stage.called("menuitemcheckbox", "For This Folder"));
    stage.run(Command::ViewXL);
    let chosen = stage.app().tab().settings.clone();
    stage.run(Command::SavedView);
    stage.click(&stage.called("menuitem", "Use for Every Folder"));
    let id = stage.app().panels.active();
    let two = Moment::new(stage.path("two"));
    stage.app().new_tab(id, two.clone(), true);
    assert_eq!(stage.app().tab().settings, chosen, "a new tab");
    stage.app().panels.now_mut().show(0);
    assert_eq!(stage.window.state.tab().path, stage.path("one"));
    stage
        .app()
        .split(id, two.clone(), crate::panels::Edge::Right);
    assert_eq!(stage.app().tab().settings, chosen, "a split");
    stage.app().panels.focus(id);
    stage.app().go(id, two);
    assert_eq!(stage.app().tab().settings, chosen, "this tab");
}

#[test]
fn the_shown_folder_opens_in_a_tab_when_nothing_is_chosen() {
    let mut stage = Stage::new(&["Work/a.txt"]);
    stage.go("Work");
    stage.run(Command::OpenInNewTab);
    let tabs = tabs(&mut stage);
    assert_eq!(tabs, [["Work", "Work"]]);
}

#[test]
fn copying_to_the_other_panel_says_when_there_is_none() {
    for command in [Command::CopyToOther, Command::MoveToOther] {
        let mut stage = Stage::new(&["a.txt"]);
        stage.select(&["a.txt"]);
        assert!(!stage.app().can(command));
        stage.run(command);
        assert!(stage.shows("There is no other panel"), "{command:?}");
    }
}

#[test]
fn windows_are_opened_for_what_is_chosen() {
    let mut stage = two_tabs();
    let out = stage.folder.path().join("window.out");
    let script = format!(
        "printf '%s\\n' \"$@\" > '{0}.part'\nmv '{0}.part' '{0}'",
        out.display()
    );
    stage.tool("maia", &script);
    let home = stage.path("");
    let opened = |stage: &mut Stage, command: Command| {
        stage.run(command);
        let text = stage.written(&out);
        std::fs::remove_file(&out).unwrap();
        text.trim().trim_end_matches(is_separator).to_owned()
    };
    let of = |path: &Path| {
        format!("--window\n{}", path.display())
            .trim_end_matches(is_separator)
            .to_owned()
    };
    assert_eq!(opened(&mut stage, Command::NewWindow), of(&home));
    let two = stage.path("two");
    assert_eq!(opened(&mut stage, Command::OpenTabInWindow), of(&two));
    assert_eq!(tabs(&mut stage), [["one"]], "the tab went with it");
    stage.go("");
    stage.choose("two");
    assert_eq!(opened(&mut stage, Command::OpenInNewWindow), of(&two));
    // The last tab stays where it is.
    opened(&mut stage, Command::OpenTabInWindow);
    assert_eq!(tabs(&mut stage).len(), 1);
}

#[test]
fn the_wheel_goes_the_other_way_when_that_is_set() {
    let names: Vec<String> = (0..200).map(|at| format!("{at:03}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = Stage::new(&names);
    let first = |stage: &Stage| stage.shows("000.txt");
    let turn = |stage: &mut Stage, by: f32| {
        let (x, y) = (590.0, 400.0);
        stage.window.pointer_move(x, y);
        let wheel = rune::WheelEvent::new(0.0, by).at(x, y);
        stage.window.wheel_event(wheel);
        // Turns close together are one, and go where the first went.
        for _ in 0..60 {
            stage.window.frame(super::FRAME);
        }
        stage.rest();
    };
    for view in [Command::ViewDetails, Command::ViewList] {
        stage.run(view);
        for (reverse, down) in [(false, -2500.0), (true, 2500.0)] {
            stage.app().settings.reverse_scroll = reverse;
            stage.app().keep_settings();
            stage.rest();
            turn(&mut stage, -down);
            assert!(first(&stage), "{view:?} {reverse}: it is at the top");
            turn(&mut stage, down);
            assert!(!first(&stage), "{view:?} {reverse}: down");
            turn(&mut stage, -down);
            assert!(first(&stage), "{view:?} {reverse}: up again");
        }
    }
}

#[test]
fn an_item_is_chosen_when_the_button_goes_down_or_when_it_comes_up() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    let (x, y) = stage.at(&stage.item("b.txt"));
    let down = |stage: &mut Stage| {
        stage.window.pointer_move(x, y);
        stage.window.pointer_down(x, y);
        stage.window.frame(super::FRAME);
        stage.chosen()
    };
    assert_eq!(down(&mut stage), ["b.txt"]);
    stage.window.pointer_up(x, y);
    stage.rest();
    stage.choose("a.txt");
    stage.app().settings.act_on_press = false;
    stage.app().keep_settings();
    stage.rest();
    assert_eq!(down(&mut stage), ["a.txt"]);
    stage.window.pointer_up(x, y);
    stage.rest();
    assert_eq!(stage.chosen(), ["b.txt"]);
}

#[test]
fn what_was_opened_lately_has_a_dot() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    let dots = |stage: &mut Stage| {
        let elements = stage.window.elements();
        elements
            .iter()
            .filter(|it| it.key.as_deref() == Some("recent"))
            .count()
    };
    let path = stage.path("a.txt");
    stage.app().saved.recents = vec![path];
    stage.run(Command::Refresh);
    assert_eq!(dots(&mut stage), 1);
    stage.app().settings.highlight_recents = false;
    stage.app().keep_settings();
    stage.rest();
    assert_eq!(dots(&mut stage), 0);
}

#[test]
fn a_tab_lands_where_the_pointer_is_and_keeps_its_pin() {
    let mut stage = two_tabs();
    let [x, y, w, h] = panel(&mut stage, 0);
    let from = tab(&mut stage, "one");
    stage.carry(from, (x + w * 0.95, y + h * 0.5));
    stage.go("");
    stage.app().tab_mut().pinned = true;
    stage.rest();
    let home = stage.app().tab().title();
    // Before the one there, since the pointer is over its first half.
    let key = format!("tab/{}", stage.app().tab().id);
    let [left, top, wide, high] = stage.rect(&key);
    let from = (left + wide * 0.5, top + high * 0.5);
    let key = tab_key(&stage, "two");
    let [left, top, wide, high] = stage.rect(&key);
    stage.carry(from, (left + wide * 0.75, top + high * 0.5));
    assert_eq!(tabs(&mut stage), [[home.as_str(), "two"]], "pins are first");
    assert!(stage.app().tab().pinned);
    stage.run(Command::PinTab);

    stage.run(Command::SplitRight);
    stage.go("one");
    let from = tab(&mut stage, "one");
    let [left, top, wide, high] = stage.rect(&key);
    stage.carry(from, (left + wide * 0.25, top + high * 0.5));
    assert_eq!(tabs(&mut stage), [[home.as_str(), "one", "two"]]);
}

#[test]
fn ctrl_copies_a_tab_within_its_own_strip() {
    let mut stage = two_tabs();
    let from = tab(&mut stage, "two");
    let key = tab_key(&stage, "one");
    let [left, top, wide, high] = stage.rect(&key);
    stage.hold("copying");
    stage.carry(from, (left + wide * 0.2, top + high * 0.5));
    stage.hold("");
    assert_eq!(tabs(&mut stage), [["two", "one", "two"]]);
    assert_eq!(stage.app().panels.now().front(), 0);
}

#[test]
fn the_wheel_closes_a_tab_but_not_a_pinned_one() {
    let mut stage = two_tabs();
    stage.app().panels.now_mut().pin(0);
    stage.rest();
    let one = tab_key(&stage, "one");
    stage.press_with(&one, rune::PointerButton::Middle);
    assert_eq!(tabs(&mut stage), [["one", "two"]]);
    let two = tab_key(&stage, "two");
    stage.press_with(&two, rune::PointerButton::Middle);
    assert_eq!(tabs(&mut stage), [["one"]]);
}

#[test]
fn the_last_tab_makes_room_for_the_home_folder() {
    let mut stage = two_tabs();
    let home = stage.path("");
    stage.app().panels.now_mut().pin(0);
    stage.run(Command::CloseAllTabs);
    assert_eq!(tabs(&mut stage), [["one"]], "the pinned one stays");
    // It is all there is.
    stage.run(Command::CloseAllTabs);
    assert_eq!(stage.app().panels.now().tabs().len(), 1);
    assert_eq!(stage.app().tab().path, home);
    assert!(!stage.app().tab().pinned);
    stage.run(Command::ReopenTab);
    assert_eq!(stage.window.state.tab().path, stage.path("one"));

    // Where there is another panel, the one that is empty goes.
    stage.run(Command::SplitRight);
    stage.run(Command::CloseAllTabs);
    assert_eq!(stage.app().panels.count(), 1);
    stage.run(Command::CloseAllTabs);
    assert_eq!(stage.app().panels.count(), 1);
    stage.run(Command::CloseTab);
    assert_eq!(stage.app().tab().path, home);
}

/// A window whose last tab was closed shows what the person wants to begin with.
#[test]
fn the_last_tab_makes_room_for_the_place_that_was_chosen() {
    use maia_config::settings::{NewTabShows as Tab, Startup as First};
    let mut stage = Stage::new(&["one/", "two/", "Work/"]);
    let [home, one, two] = ["", "one", "two"].map(|name| stage.path(name));
    let (first, tab) = (First::Custom(one.clone()), Tab::Custom(two.clone()));
    for (startup, new_tab, to) in [
        (First::LastSession, Tab::Current, &home),
        (first.clone(), Tab::Current, &one),
        (First::LastSession, tab.clone(), &two),
        (first.clone(), tab, &two),
        (first, Tab::Home, &home),
    ] {
        let settings = &mut stage.app().settings;
        (settings.startup, settings.new_tab) = (startup, new_tab);
        for command in [Command::CloseTab, Command::CloseAllTabs] {
            stage.go("Work");
            stage.run(command);
            stage.rest();
            assert_eq!(&stage.app().tab().path, to, "{command:?}");
            assert_eq!(stage.app().panels.now().tabs().len(), 1);
        }
    }
}

#[test]
fn a_layout_brings_the_size_of_the_window_back() {
    use crate::keep::Placed;
    let mut stage = Stage::new(&["one/"]);
    let at = |size: (u32, u32), maximized| rune::WindowPlacement {
        content_size: size,
        scale: 1.0,
        maximized,
        ..rune::WindowPlacement::default()
    };
    stage.app().placed_at(&at((800, 600), false));
    stage.app().keep_layout("Narrow".into());
    stage.app().placed_at(&at((1900, 1000), true));
    stage.app().keep_layout("Whole".into());
    let kept = |name: &str| Placed::of_layout(&stage.window.state.saved.layouts[name]);
    let narrow = Some((800.0, 600.0));
    assert_eq!(kept("Narrow").asks(false), (false, narrow));
    assert_eq!(kept("Narrow").asks(true), (true, narrow));
    assert_eq!(kept("Whole").asks(false), (true, None));
    assert_eq!(kept("Whole").asks(true), (false, None));
    assert_eq!(Placed::default().asks(true), (false, None));

    // A window that begins with it opens like that.
    let mut stage = Stage::with((1000.0, 700.0), &[], |around, home| {
        let mut first = App::open(around.clone(), &[home]);
        first.placed_at(&at((800, 600), false));
        first.keep_layout("Narrow".into());
        first.settings.startup = Startup::Layout("Narrow".into());
        first.keep_settings();
        first.finish();
        App::open(around, &[])
    });
    assert_eq!(stage.app().placed.size(), narrow);
}

#[test]
fn a_first_window_shows_the_place_that_was_chosen_for_it() {
    // Whatever the last one did, and unless it is asked for a place.
    let begun = |chosen: fn(&Path) -> Startup, asked: Option<&'static str>| {
        let mut stage = Stage::with(
            (1000.0, 700.0),
            &["Work/", "Last/", "Asked/"],
            |around, home| {
                let mut first = App::open(around.clone(), &[]);
                first.go(first.panels.active(), Moment::new(home.join("Last")));
                first.settings.startup = chosen(&home);
                first.keep_settings();
                first.finish();
                let asked: Vec<_> = asked.iter().map(|name| home.join(name)).collect();
                App::open(around, &asked)
            },
        );
        stage.rest();
        assert_eq!(stage.app().panels.now().tabs().len(), 1);
        let home = stage.path("");
        let at = stage.app().tab().path.clone();
        at.strip_prefix(&home).map_or(at.clone(), Path::to_path_buf)
    };
    let work = |home: &Path| Startup::Custom(home.join("Work"));
    assert_eq!(begun(work, None), Path::new("Work"));
    assert_eq!(begun(work, Some("Asked")), Path::new("Asked"));
    let drives = begun(|_| Startup::Computer, None);
    assert_eq!(drives, Path::new(crate::place::COMPUTER));
    let last = begun(|_| Startup::LastSession, None);
    assert_eq!(last, Path::new("Last"));
    // For one that is gone, the nearest that is there.
    let gone = begun(|home| Startup::Custom(home.join("Gone")), None);
    assert_eq!(gone, Path::new(""));
}

#[test]
fn a_double_press_on_a_tab_says_what_its_folder_is() {
    let mut stage = two_tabs();
    let at = tab(&mut stage, "one");
    stage.double_click(at);
    assert_eq!(stage.app().tab().title(), "one", "it is in front too");
    assert_eq!(stage.labels("dialog"), ["one"]);
    stage.sees("inode/directory");
}

#[test]
fn a_double_press_between_panels_gives_both_the_same_room() {
    let mut stage = two_tabs();
    stage.run(Command::SplitRight);
    let all = stage.window.elements();
    let divider = all.iter().find(|el| {
        let key = el.key.as_deref().unwrap_or_default();
        key.starts_with("divider/")
    });
    let [x, y, w, h] = divider.unwrap().rect;
    let at = (x + w * 0.5, y + h * 0.5);
    stage.carry(at, (at.0 + 120.0, at.1));
    let [_, _, left, _] = panel(&mut stage, 0);
    let [_, _, right, _] = panel(&mut stage, 1);
    assert!(left > right + 200.0);
    stage.double_click((at.0 + 120.0, at.1));
    let [_, _, left, _] = panel(&mut stage, 0);
    let [_, _, right, _] = panel(&mut stage, 1);
    assert!((left - right).abs() < 1.0, "{left} and {right}");
}

#[test]
fn keys_go_to_the_panel_in_which_a_band_chose_something() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    let (left, key) = (stage.app().panels.active(), stage.item("b.txt"));
    stage.run(Command::SplitRight);
    assert_ne!(stage.app().panels.active(), left);
    let (x, y) = stage.at(&key);
    stage.carry((x, y + 200.0), (x + 20.0, y));
    assert_eq!(stage.app().panels.active(), left);
    assert_eq!(stage.chosen(), ["b.txt"]);
}

#[test]
fn a_tab_that_comes_to_the_front_lists_what_changed_meanwhile() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "sub/c.txt"]);
    let (id, sub) = (stage.app().panels.active(), stage.path("sub"));
    stage.app().new_tab(id, Moment::new(sub), true);
    stage.rest();
    std::fs::remove_file(stage.path("a.txt")).unwrap();
    std::fs::write(stage.path("new.txt"), "").unwrap();
    stage.rest();
    stage.run(Command::NextTab);
    assert_eq!(stage.names(), ["sub", "b.txt", "new.txt"]);
    // One that was closed and is opened again does too.
    stage.press("ctrl w");
    assert_eq!(stage.names(), ["c.txt"]);
    std::fs::remove_file(stage.path("b.txt")).unwrap();
    stage.rest();
    stage.press("ctrl shift t");
    assert_eq!(stage.names(), ["sub", "new.txt"]);
}

#[test]
fn one_button_opens_a_second_panel_and_closes_it_in_the_same_place() {
    let mut stage = two_tabs();
    let button = |stage: &Stage, command: &str| {
        let elements = stage.window.elements();
        let shown = elements.iter().filter(|el| !el.exiting);
        let keys = shown.filter_map(|el| el.key.clone());
        keys.filter(|key| key.ends_with(command))
            .collect::<Vec<_>>()
    };
    assert_eq!(button(&stage, "/split_right"), [""; 0], "nobody asked");
    stage.app().settings.split_button = true;
    stage.rest();
    let [split] = &button(&stage, "/split_right")[..] else {
        panic!("a panel that is alone has it");
    };
    let at = stage.at(split);
    let press = |stage: &mut Stage| {
        stage.app().input.split = None;
        stage.window.pointer_move(at.0, at.1);
        stage.window.pointer_down(at.0, at.1);
        stage.window.pointer_up(at.0, at.1);
        stage.rest();
    };
    press(&mut stage);
    assert_eq!(tabs(&mut stage), [vec!["one", "two"], vec!["two"]]);
    assert_eq!(button(&stage, "/split_right"), [""; 0]);
    assert_eq!(button(&stage, "/close_panel").len(), 1, "only the second");
    press(&mut stage);
    assert_eq!(tabs(&mut stage), [["one", "two"]]);
    assert_eq!(button(&stage, "/split_right").len(), 1);

    // Whoever presses twice means one thing.
    press(&mut stage);
    stage.window.pointer_down(at.0, at.1);
    stage.window.pointer_up(at.0, at.1);
    stage.rest();
    assert_eq!(stage.app().panels.count(), 2);
}

#[test]
fn a_narrow_panel_can_still_be_closed_with_the_button() {
    let mut stage = Stage::sized((700.0, 500.0), &["a.txt"]);
    stage.app().settings.split_button = true;
    stage.run(Command::SplitRight);
    let id = stage.app().panels.active();
    let [_, _, wide, _] = stage.rect(&format!("panel/{id}"));
    assert!(wide < 310.0, "{wide}");
    let close = format!("{id}/close_panel");
    stage.click(&close);
    assert_eq!(stage.app().panels.count(), 1);
}
