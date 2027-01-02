//! Where menus open that the keys ask for, and lists to choose from.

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
