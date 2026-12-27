use maia_fs::look::{Column, SortKey};

use super::*;

/// Where the first of these words begins, and whether any of it is in sight.
fn left(stage: &Stage, words: &str) -> (f32, bool) {
    let all = stage.window.elements();
    let said = |text: &String| text == words;
    let found = all.iter().find(|el| {
        !el.exiting
            && el
                .text
                .as_deref()
                .map(str::to_owned)
                .as_ref()
                .is_some_and(said)
    });
    let el = found.unwrap_or_else(|| panic!("no {words}"));
    (el.rect[0], el.visible[2] > 1.0)
}

fn narrow() -> Stage {
    let mut stage = stage_of((720.0, 500.0), &many(200));
    stage.app().tab_mut().settings.columns = vec![
        (Column::Name, 300.0),
        (Column::Created, 160.0),
        (Column::Accessed, 200.0),
        (Column::Size, 110.0),
    ];
    stage.app().tab_mut().refresh();
    stage.rest();
    stage
}

#[test]
fn columns_that_are_too_wide_move_with_their_titles() {
    let mut stage = narrow();
    let before = ["Name", "Size", "7 B"].map(|words| left(&stage, words));
    assert!(before[0].1 && !before[1].1 && !before[2].1, "{before:?}");
    // Shift turns the wheel to the side.
    let list = stage.at("rows");
    stage.wheel((list.0, 200.0), -20.0, "shift");
    let after = ["Name", "Size", "7 B"].map(|words| left(&stage, words));
    assert!(after[1].1 && after[2].1, "{after:?}");
    let moved = before[0].0 - after[0].0;
    assert!(moved > 100.0, "{moved}");
    for (before, after) in before.iter().zip(after) {
        assert!((before.0 - after.0 - moved).abs() < 0.6, "one moved less");
    }
    // A title is pressed where it is drawn, and choosing another item leaves the columns.
    let (x, y) = stage.at("title/Size");
    stage.window.pointer_move(x, y);
    stage.window.pointer_down(x, y);
    stage.window.pointer_up(x, y);
    stage.rest();
    assert_eq!(stage.app().tab().settings.sort, SortKey::Size);
    stage.press("end");
    assert!((left(&stage, "Size").0 - after[1].0).abs() < 0.6);
    let rows = stage.window.elements();
    let rows = rows.iter().filter(|el| el.role == "row").count();
    assert!(rows < 60, "{rows} rows are drawn");
}

#[test]
fn a_column_of_a_wide_list_grows_to_the_right() {
    let mut stage = narrow();
    let (x, y) = stage.at("grip/Created");
    stage.carry((x, y), (x + 50.0, y));
    let columns = &stage.app().tab().settings.columns;
    assert!(columns.contains(&(Column::Created, 210.0)), "{columns:?}");
    assert!((stage.at("grip/Created").0 - x - 50.0).abs() < 0.6);
}
