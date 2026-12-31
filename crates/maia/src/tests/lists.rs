//! Lists: their sizes, their columns, the tree, and what the pointer does in them.

use maia_config::Command;

use super::Stage;
use crate::list::Mode;

mod aside;
mod bars;
mod boxes;
mod clicks;
mod foot;
mod ribbon;
mod sizes;
mod titles;
mod tree;
mod wide;

/// Names that come one after the other: `000.txt` and so on.
fn many(count: usize) -> Vec<String> {
    (0..count).map(|at| format!("{at:03}.txt")).collect()
}

fn stage_of(size: (f32, f32), names: &[String]) -> Stage {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    Stage::sized(size, &names)
}

#[test]
fn what_comes_in_above_is_seen_from_the_top() {
    for view in [Command::ViewDetails, Command::ViewList, Command::ViewMedium] {
        let mut names = many(400);
        names.extend((0..50).map(|at| format!(".{at:03}")));
        let mut stage = stage_of((900.0, 600.0), &names);
        stage.run(view);
        assert!(stage.shows("000.txt"));
        stage.run(Command::ToggleHidden);
        assert!(stage.shows(".000"), "{view:?}");
        assert_eq!(stage.app().tab().scroll, 0.0, "{view:?}");
    }
}

#[test]
fn what_the_keyboard_is_at_stays_in_sight_when_the_list_changes() {
    for count in [400, 6000] {
        let mut stage = stage_of((900.0, 600.0), &many(count));
        let lists = |stage: &mut Stage, wanted: &'static str| {
            stage.app().tab_mut().set_filter(wanted);
            stage.comes_to("all of them", move |stage| {
                let tab = stage.window.state.tab();
                let is_whole = tab.view.items.len() == count;
                tab.is_ordered() && is_whole == wanted.is_empty()
            });
        };
        lists(&mut stage, "350");
        stage.press("down");
        assert_eq!(stage.chosen(), ["350.txt"]);
        lists(&mut stage, "");
        assert!(stage.shows("350.txt"), "{count}");
        for command in [Command::SortSize, Command::SortName, Command::GroupName] {
            stage.run(command);
            stage.comes_to("the new order", |stage| {
                stage.window.state.tab().is_ordered()
            });
            assert!(stage.shows("350.txt"), "{count} {command:?}");
        }
    }
}

#[test]
fn a_name_that_turns_text_round_is_not_read_as_another() {
    let mut stage = Stage::new(&["invoice_\u{202e}gpj.exe"]);
    for view in [
        Command::ViewDetails,
        Command::ViewList,
        Command::ViewMedium,
        Command::ViewColumns,
    ] {
        stage.run(view);
        assert!(stage.shows("invoice_<U+202E>gpj"), "{view:?}");
    }
}
