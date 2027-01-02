//! Where menus open that the keys ask for, and lists to choose from.

use maia_base::can;
use maia_config::Command;

use super::super::Stage;
use super::styled;
use crate::git::demo;

/// Where the menu is that is open.
fn menu(stage: &Stage) -> [f32; 4] {
    let all = stage.window.elements();
    let menu = all.iter().find(|el| !el.exiting && el.role == "menu");
    menu.expect("a menu is open").rect
}

/// The toolbar leaves buttons out in a narrow window, and a menu that hangs on one of them would be in
/// the corner of the window, over the buttons that close it.
#[test]
fn a_menu_that_keys_open_hangs_on_a_button_that_is_there() {
    for wide in [420_u16, 480, 560, 700, 1000] {
        let mut stage = styled((f32::from(wide), 400.0), &["a.txt"]);
        for open in ["the folder", "the views"] {
            if open == "the folder" {
                stage.press("menu");
            } else {
                let id = stage.app().panels.active();
                stage.window.update(|app, tx| app.view_menu(id, tx));
                stage.rest();
            }
            let [left, top, ..] = menu(&stage);
            assert!(left > 20.0 && top > 30.0, "{open} at {wide}: {left}, {top}");
            stage.press("escape");
        }
    }
}

#[test]
fn the_branches_hang_on_something_that_is_there() {
    for (size, panels) in [
        ((420.0, 320.0), 1),
        ((760.0, 500.0), 2),
        ((1100.0, 700.0), 1),
    ] {
        let mut stage = Stage::harbor_sized(size, demo::clean);
        crate::scenes::manner::put_on_mac(
            stage.app(),
            maia_desktop::appearance::Scheme::Light,
            false,
        );
        stage.rest();
        if panels == 2 {
            stage.run(Command::SplitRight);
        }
        stage.comes_to("it is known to be a repository", |stage| {
            let app = stage.app();
            app.can(Command::GitBranches)
        });
        let key = stage.app().branch_on_screen();
        assert!(
            stage.finds(&key).is_some(),
            "{key} with {panels} panels at {size:?}"
        );
    }
}

#[test]
fn the_tab_in_front_is_as_far_inside_the_bar_as_in_finder() {
    let mut stage = styled((900.0, 500.0), &["a.txt"]);
    for _ in 0..2 {
        stage.run(Command::NewTab);
    }
    let panel = stage.window.state.panels.active();
    let tabs = stage.app().panels.now().tabs().iter();
    let tabs: Vec<_> = tabs.map(|tab| format!("tab/{}", tab.id)).collect();
    let bar = stage.rect(&format!("tabs/{panel}"));
    let [first, last] = [tabs.first(), tabs.last()].map(|key| stage.rect(key.unwrap()));
    let edges = [
        first[0] - bar[0],
        first[1] - bar[1],
        bar[0] + bar[2] - last[0] - last[2],
        bar[1] + bar[3] - last[1] - last[3],
    ];
    assert!(edges.iter().all(|it| (it - 2.0).abs() < 0.3), "{edges:?}");
    let [x, _, wide, high] = stage.rect(&format!("new-tab/{panel}"));
    assert_eq!([x - bar[0] - bar[2], wide, high], [4.0, 28.0, 28.0]);
}

#[test]
fn a_name_stays_where_it_is_while_it_is_changed_in_a_list() {
    let mut stage = styled((900.0, 500.0), &["holiday.txt", "other.txt"]);
    stage.run(Command::ViewTree);
    let item = stage.item("holiday.txt");
    stage.click(&item);
    let row = stage.rect(&item);
    // The sign, and the name to its end.
    let [x, _, wide, _] = stage.rect("name");
    stage.press("enter");
    let field = stage.rect("rename/field");
    let text = stage.rect("rename");
    let middle = |it: [f32; 4]| it[1] + it[3] / 2.0;
    // What Finder of macOS 26 has: 16 points in the middle of the row, and 1.5 beside the name.
    for (what, is, should_be) in [
        ("the name ends", text[0] + text[2], x + wide),
        ("the height", field[3], 16.0),
        ("the height of what is marked", text[3], 16.0),
        ("before the name", text[0] - field[0], 1.5),
        ("the middle", middle(field), middle(row)),
    ] {
        assert!((is - should_be).abs() < 0.3, "{what}: {is}, {should_be}");
    }
}

/// macOS and Windows have icons to give. Elsewhere Maia's own stands there.
#[test]
fn what_is_known_of_a_file_has_an_icon_of_the_system() {
    let has_icons = can::MAC_STYLE || can::OWN_LOOK;
    for name in ["folder", "a.txt"] {
        let mut stage = styled((900.0, 560.0), &["folder/in.txt", "a.txt"]);
        // Those in the list and at the foot are smaller.
        let has_large = |stage: &mut Stage| {
            let all = stage.window.elements();
            let mut icons = all
                .iter()
                .filter(|el| el.key.as_deref() == Some("icon/theme"));
            icons.any(|el| !el.exiting && el.rect[3] > 24.0)
        };
        stage.click(&stage.item(name));
        stage.rest();
        assert!(!has_large(&mut stage));
        stage.run(Command::Properties);
        stage.rest();
        if has_icons {
            stage.wait_until(has_large);
        }
        assert_eq!(has_large(&mut stage), has_icons, "{name}");
    }
}
