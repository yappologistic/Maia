//! Pictures and columns go on beneath the toolbar. What a person works with is never hidden by it,
//! and what is pressed on it is not pressed in the list.

use maia_config::Command;

use super::super::Stage;
use super::styled;

/// More than a window has room for.
fn many() -> Vec<String> {
    (10..90).map(|at| format!("file {at}.txt")).collect()
}

fn stage(view: Command) -> Stage {
    let names = many();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = styled((900.0, 520.0), &names);
    stage.run(view);
    let app = stage.app();
    assert!(app.panels.now().under(&app.look) >= 52.0, "{view:?}");
    stage
}

/// Whether the item that the keyboard is at is seen as a whole, and not under the toolbar.
fn see_cursor(stage: &Stage, when: &str) {
    let app = &stage.window.state;
    let tab = app.tab();
    let at = tab.choice.cursor.expect("the keyboard is somewhere");
    let [_, top, _, high] = stage.rect(&crate::list::item_key(tab, at));
    let under = app.panels.now().under(&app.look);
    let foot = 520.0 - crate::chrome::foot_high(&app.look);
    assert!(top >= under - 0.5, "{when}: {top} is under {under}");
    assert!(
        top + high <= foot + 0.5,
        "{when}: {} is below {foot}",
        top + high
    );
}

#[test]
fn the_keyboard_is_never_at_something_under_the_toolbar() {
    for view in [
        Command::ViewMedium,
        Command::ViewLarge,
        Command::ViewColumns,
    ] {
        for tabs in [1, 2] {
            let mut stage = stage(view);
            if tabs == 2 {
                stage.run(Command::DuplicateTab);
            }
            for (key, times) in [
                ("down", 30),
                ("up", 29),
                ("end", 1),
                ("up", 20),
                ("home", 1),
                ("pagedown", 3),
                ("pageup", 2),
                ("down", 9),
                ("up", 12),
            ] {
                for time in 0..times {
                    stage.press(key);
                    see_cursor(&stage, &format!("{view:?}, {tabs} tabs, {key} {time}"));
                }
            }
        }
    }
}

#[test]
fn a_press_on_the_toolbar_is_not_one_on_what_is_beneath_it() {
    for view in [Command::ViewLarge, Command::ViewColumns] {
        let mut stage = stage(view);
        stage.press("end");
        stage.press("home");
        let list = crate::list::key(stage.app().tab());
        let [left, top, wide, high] = stage.rect(&list);
        stage.wheel((left + wide / 2.0, top + high / 2.0), -2.0, "");
        assert!(stage.app().tab().scroll > 30.0, "{view:?}");
        let before = stage.chosen();
        assert!(top < 1.0, "{view:?}: the list begins at {top}");
        // All along the bar, where there is a button and where there is none.
        for step in 0..40_u8 {
            let at = (left + wide * f32::from(step) / 40.0, 4.0);
            stage.window.pointer_move(at.0, at.1);
            stage.window.pointer_down(at.0, at.1);
            stage.window.pointer_up(at.0, at.1);
            stage.rest();
            assert_eq!(stage.chosen(), before, "{view:?} {at:?}");
        }
    }
}

#[test]
fn a_band_and_the_wheel_are_about_what_is_under_the_pointer() {
    let mut stage = stage(Command::ViewLarge);
    // The items are picked by their places beside a sidebar that is this wide.
    stage.app().sidebar.set_width(220.0);
    stage.rest();
    // So far that the list can go both ways at every size.
    stage.wheel((600.0, 300.0), -24.0, "");
    let scrolled = stage.app().tab().scroll;
    assert!(scrolled > 600.0, "{scrolled}");
    // An item in the middle of what is seen.
    let found = many().into_iter().rev().find_map(|name| {
        let [x, y, w, h] = stage.finds(&stage.item(&name))?;
        (x > 400.0 && y > 60.0 && y + h / 2.0 < 400.0).then_some((name, [x, y, w, h]))
    });
    let (name, [x, y, w, h]) = found.expect("one is in the middle");
    // The band begins in the room between this item and the one before, near its lower end: one that
    // is reckoned from somewhere else is in the next line.
    let low = y + h - 24.0;
    stage.carry((x - 4.0, low), (x + w / 2.0, low + 10.0));
    assert_eq!(stage.chosen(), [name.as_str()]);
    // It stays under the pointer while the size changes, and when the list becomes one of rows.
    let at = (x + w / 2.0, y + h / 2.0);
    for _ in 0..30 {
        stage.wheel(at, -1.0, "ctrl");
        let Some([left, top, wide, high]) = stage.finds(&stage.item(&name)) else {
            panic!("{name} went away at {:?}", stage.app().tab().mode());
        };
        let is_across = stage.app().tab().mode().is_rows() || (left..left + wide).contains(&at.0);
        if is_across {
            let apart = (top - at.1).max(at.1 - top - high).max(0.0);
            assert!(
                apart < 40.0,
                "{name} is {apart} away at {:?}",
                stage.app().tab().mode()
            );
        }
    }
}
