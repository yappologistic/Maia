use super::*;

/// The middle of the list in front.
const MIDDLE: (f32, f32) = (600.0, 420.0);

/// The item whose row or tile is under a point.
fn under(stage: &Stage, (x, y): (f32, f32)) -> Option<String> {
    let all = stage.window.elements();
    let mut found = all.iter().filter(|el| {
        let [left, top, wide, high] = el.rect;
        !el.exiting
            && matches!(el.role, "row" | "option")
            && (left..left + wide).contains(&x)
            && (top..top + high).contains(&y)
    });
    found.next().and_then(|el| el.label.clone())
}

#[test]
fn the_wheel_with_ctrl_zooms_around_the_pointer() {
    let mut stage = stage_of((1000.0, 700.0), &many(600));
    let mode = |stage: &Stage| stage.window.state.tab().mode();
    stage.wheel(MIDDLE, -30.0, "");
    let first = under(&stage, MIDDLE).unwrap();
    assert!(!stage.shows("000.txt") && mode(&stage) == Mode::Details);
    stage.wheel(MIDDLE, 1.0, "ctrl");
    assert_eq!(mode(&stage), Mode::Tree);
    assert_eq!(under(&stage, MIDDLE).unwrap(), first);
    // Among the names and the pictures it is in the same line, as columns are not of its choice.
    let near = |stage: &Stage| {
        let key = stage.item(&first);
        stage.window.find(&key).is_some()
    };
    stage.wheel(MIDDLE, 1.0, "ctrl");
    assert_eq!(mode(&stage), Mode::Names);
    assert!(near(&stage), "{first} went out of sight");
    stage.wheel(MIDDLE, 4.0, "ctrl");
    assert!(matches!(mode(&stage), Mode::Tiles(size) if size > 60.0));
    let (_, y) = stage.at(&stage.item(&first));
    assert!((y - MIDDLE.1).abs() < 90.0, "{first} went to {y}");
    // The other way round, as far as it goes.
    stage.wheel(MIDDLE, -20.0, "ctrl");
    assert_eq!(mode(&stage), Mode::Details);
    assert_eq!(under(&stage, MIDDLE).unwrap(), first);
}

#[test]
fn a_finely_turned_wheel_zooms_by_whole_notches() {
    let mut stage = stage_of((1000.0, 700.0), &many(5));
    stage.wheel(MIDDLE, 0.4, "ctrl");
    stage.wheel(MIDDLE, 0.4, "ctrl");
    assert_eq!(stage.app().tab().mode(), Mode::Details);
    stage.wheel(MIDDLE, 0.4, "ctrl");
    assert_eq!(stage.app().tab().mode(), Mode::Tree);
}

#[test]
fn the_panel_under_the_pointer_zooms_and_no_other() {
    let mut stage = stage_of((1200.0, 700.0), &many(5));
    let left = stage.app().panels.active();
    stage.run(Command::SplitRight);
    let right = stage.app().panels.active();
    assert_ne!(left, right);
    let (x, y) = stage.at(&format!("body/{left}"));
    stage.wheel((x, y), 1.0, "ctrl");
    let mode = |stage: &Stage, id| stage.window.state.tab_of(id).unwrap().mode();
    assert_eq!(mode(&stage, left), Mode::Tree);
    assert_eq!(mode(&stage, right), Mode::Details);
}

#[test]
fn columns_and_the_stack_have_one_size() {
    let mut stage = stage_of((1000.0, 700.0), &many(60));
    for (command, mode) in [
        (Command::ViewColumns, Mode::Columns),
        (Command::ViewStack, Mode::Stack),
    ] {
        stage.run(command);
        stage.run(Command::ZoomIn);
        stage.press("ctrl -");
        stage.wheel(MIDDLE, 3.0, "ctrl");
        assert_eq!(stage.app().tab().mode(), mode);
        assert_eq!(stage.app().tab().settings.zoom, 0.0);
        assert!(!stage.app().can(Command::ZoomIn));
        assert_eq!(stage.app().tab().scroll, 0.0);
    }
    stage.run(Command::ViewStack);
    stage.run(Command::ZoomIn);
    assert_eq!(stage.app().tab().mode(), Mode::Tree);
}
