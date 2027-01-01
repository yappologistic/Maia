use super::*;
use crate::tests::FRAME;

/// Every view in which items have boxes.
const VIEWS: [Command; 5] = [
    Command::ViewDetails,
    Command::ViewTree,
    Command::ViewList,
    Command::ViewMedium,
    Command::ViewColumns,
];

/// A list with boxes, and the points of the boxes of the items at these places.
fn boxes() -> (Stage, impl Fn(&Stage, usize) -> (f32, f32)) {
    let mut stage = stage_of((1000.0, 700.0), &many(12));
    stage.app().settings.selection_boxes = true;
    stage.app().input.carries_by_box = false;
    stage.rest();
    let at = |stage: &Stage, place: usize| {
        let name = format!("{place:03}.txt");
        stage.at(&format!("{}/box", stage.item(&name)))
    };
    (stage, at)
}

#[test]
fn a_drag_over_boxes_ticks_them_and_another_takes_the_ticks_away() {
    for view in VIEWS
        .into_iter()
        .filter(|view| *view != Command::ViewMedium)
    {
        let (mut stage, at) = boxes();
        stage.run(view);
        let (from, to) = (at(&stage, 2), at(&stage, 6));
        stage.carry(from, to);
        let ticked: Vec<String> = (2..7).map(|at| format!("{at:03}.txt")).collect();
        assert_eq!(stage.chosen(), ticked, "{view:?}");
        assert!(!stage.app().is_banding());
        // The first one says what the others become.
        let (from, to) = (at(&stage, 8), at(&stage, 5));
        stage.carry(from, to);
        assert_eq!(stage.chosen().len(), 7, "{view:?}");
        let (from, to) = (at(&stage, 3), at(&stage, 11));
        stage.carry(from, to);
        assert_eq!(stage.chosen(), ["002.txt"]);
        // A press is one, there and back too.
        let (x, y) = at(&stage, 4);
        stage.carry((x, y), (x, y + 1.0));
        assert_eq!(stage.chosen(), ["002.txt", "004.txt"]);
    }
}

#[test]
fn a_drag_ends_where_the_button_comes_up() {
    let (mut stage, at) = boxes();
    let (from, to) = (at(&stage, 2), at(&stage, 6));
    let quick = |stage: &mut Stage, from: (f32, f32), to: (f32, f32)| {
        stage.window.pointer_move(from.0, from.1);
        stage.window.pointer_down(from.0, from.1);
        stage.rest();
        // No move was told of on the way.
        stage.window.pointer_up(to.0, to.1);
        stage.rest();
    };
    quick(&mut stage, from, to);
    assert_eq!(stage.chosen().len(), 5);
}

/// On a Mac files are carried by their signs, and the box is where the sign was (#61).
#[test]
fn a_file_is_carried_by_its_box_where_files_are_carried_by_their_signs() {
    for view in VIEWS {
        let (mut stage, at) = boxes();
        stage.app().input.carries_by_box = true;
        stage.run(view);
        stage.select(&["005.txt"]);
        let ((x, y), to) = (at(&stage, 2), at(&stage, 6));
        stage.window.pointer_move(x, y);
        stage.window.pointer_down(x, y);
        stage.window.frame(FRAME);
        assert_eq!(stage.chosen(), ["005.txt"], "{view:?}: not turned yet");
        stage.window.pointer_move(x + 30.0, y + 2.0);
        stage.window.frame(FRAME);
        let carried = stage.app().carried_now().expect("it is carried");
        assert_eq!(carried, [stage.path("002.txt")], "{view:?}");
        stage.window.pointer_move(to.0, to.1);
        stage.window.pointer_up(to.0, to.1);
        stage.rest();
        assert_eq!(stage.chosen(), ["005.txt"], "{view:?}: nothing is ticked");
        assert!(stage.app().carried_now().is_none());
        // A press ticks it, and then all that is chosen is carried by one of them.
        let (x, y) = at(&stage, 2);
        stage.carry((x, y), (x, y + 1.0));
        assert_eq!(stage.chosen(), ["002.txt", "005.txt"], "{view:?}");
        stage.window.pointer_move(x, y);
        stage.window.pointer_down(x, y);
        stage.window.pointer_move(x + 30.0, y + 2.0);
        stage.window.frame(FRAME);
        let carried = stage.app().carried_now().expect("they are carried");
        assert_eq!(carried.len(), 2, "{view:?}");
        stage.window.pointer_up(x + 30.0, y + 2.0);
        stage.rest();
    }
}

/// Takes the first file away. Everything has another number then, and is in another row.
fn first_goes(stage: &mut Stage) {
    std::fs::remove_file(stage.path("000.txt")).unwrap();
    stage.run(Command::Refresh);
    stage.comes_to("one less", |stage| stage.names().len() == 11);
}

#[test]
fn a_drag_over_boxes_goes_on_while_files_go() {
    let (mut stage, at) = boxes();
    let (from, to) = (at(&stage, 2), at(&stage, 6));
    stage.window.pointer_move(from.0, from.1);
    stage.window.pointer_down(from.0, from.1);
    stage.rest();
    first_goes(&mut stage);
    stage.window.pointer_move(to.0, to.1);
    stage.rest();
    stage.window.pointer_up(to.0, to.1);
    stage.rest();
    let ticked: Vec<String> = (2..8).map(|at| format!("{at:03}.txt")).collect();
    assert_eq!(stage.chosen(), ticked);
}

#[test]
fn a_band_chooses_what_it_touches_and_what_was_chosen_while_files_go() {
    let (mut stage, at) = boxes();
    stage.select(&["003.txt"]);
    let end = stage.rect(&stage.item("011.txt"));
    let (x, y) = (end[0] + end[2] - 40.0, end[1] + end[3] + 40.0);
    let to = at(&stage, 10).1;
    stage.hold("ctrl");
    stage.window.pointer_move(x, y);
    stage.window.pointer_down(x, y);
    stage.rest();
    stage.window.pointer_move(x - 30.0, to);
    stage.rest();
    assert_eq!(stage.chosen(), ["003.txt", "010.txt", "011.txt"]);
    first_goes(&mut stage);
    stage.window.pointer_move(x - 31.0, to);
    stage.rest();
    // The last but one is above it now.
    assert_eq!(stage.chosen(), ["003.txt", "011.txt"]);
    // In another place there is nothing left for it to choose from.
    std::fs::create_dir(stage.path("next")).unwrap();
    std::fs::write(stage.path("next/other.txt"), "").unwrap();
    stage.go("next");
    stage.window.pointer_move(x - 32.0, 0.0);
    stage.rest();
    stage.window.pointer_up(x - 32.0, 0.0);
    stage.hold("");
    stage.rest();
    assert_eq!(stage.chosen(), [] as [&str; 0]);
}

#[test]
fn a_band_begins_on_the_empty_rest_of_a_row_that_was_not_chosen() {
    for view in [
        Command::ViewDetails,
        Command::ViewTree,
        Command::ViewList,
        Command::ViewColumns,
    ] {
        let mut stage = stage_of((1000.0, 700.0), &many(12));
        stage.run(view);
        let end = |stage: &Stage, name: &str| {
            let [x, y, wide, high] = stage.rect(&stage.item(name));
            (x + wide - 20.0, y + high / 2.0)
        };
        let (from, to) = (end(&stage, "003.txt"), end(&stage, "006.txt"));
        stage.carry(from, (to.0 - 30.0, to.1));
        let touched = ["003.txt", "004.txt", "005.txt", "006.txt"];
        assert_eq!(stage.chosen(), touched, "{view:?}");
        // A tap that is over before anything is drawn leaves nothing behind.
        stage.window.pointer_move(from.0, from.1);
        stage.window.pointer_down(from.0, from.1);
        stage.window.pointer_up(from.0, from.1);
        stage.rest();
        let panel = stage.app().panels.active();
        assert_eq!(stage.chosen(), ["003.txt"]);
        assert!(stage.app().underway.band.is_none() && !stage.app().has_band(panel));
    }
}

#[test]
fn a_drag_over_the_boxes_of_tiles_ticks_those_it_goes_over() {
    let (mut stage, at) = boxes();
    stage.run(Command::ViewMedium);
    let across = at(&stage, 1);
    let below = (0..12).find(|place| at(&stage, *place).1 > across.1 + 10.0);
    let below = below.expect("there is a second line") + 1;
    let (from, to) = (across, at(&stage, below));
    stage.carry(from, to);
    let ticked = [1, below].map(|place| format!("{place:03}.txt"));
    assert_eq!(stage.chosen(), ticked);
}

#[test]
fn a_drag_over_boxes_goes_past_the_heads_of_groups() {
    let mut stage = Stage::new(&["a1", "a2", "k1", "k2", "z1"]);
    stage.app().settings.selection_boxes = true;
    stage.app().input.carries_by_box = false;
    stage.run(Command::GroupName);
    let at = |stage: &Stage, name: &str| stage.at(&format!("{}/box", stage.item(name)));
    let (from, to) = (at(&stage, "a2"), at(&stage, "k1"));
    assert!(to.1 - from.1 > 50.0, "a head is between them");
    stage.carry(from, to);
    assert_eq!(stage.chosen(), ["a2", "k1"]);
}

/// How much of the box of `name` is seen.
fn seen(stage: &Stage, name: &str) -> f32 {
    let of_it = format!("/{}/", stage.item(name));
    let all = stage.window.elements();
    let mut boxes = all.iter().filter(|el| el.path.contains(&of_it));
    let mark = boxes.find(|el| el.key.as_deref() == Some("box"));
    mark.expect("it has a box").opacity
}

#[test]
fn a_box_is_seen_under_the_pointer_and_while_several_are_chosen() {
    for view in VIEWS {
        let (mut stage, at) = boxes();
        stage.run(view);
        stage.window.pointer_leave();
        stage.rest();
        let of = |stage: &Stage| ["001.txt", "002.txt", "003.txt"].map(|name| seen(stage, name));
        assert_eq!(of(&stage), [0.0; 3], "{view:?}");
        let name = |stage: &Stage| stage.at(&format!("{}/name", stage.item("002.txt")));
        let before = (view != Command::ViewMedium).then(|| name(&stage));
        let (x, y) = at(&stage, 2);
        stage.window.pointer_move(x, y);
        stage.rest();
        assert_eq!(of(&stage), [0.0, 1.0, 0.0], "{view:?}");
        // Nothing moves out of its way.
        assert_eq!(before, (view != Command::ViewMedium).then(|| name(&stage)));
        stage.select(&["002.txt"]);
        stage.window.pointer_leave();
        stage.rest();
        assert_eq!(of(&stage), [0.0; 3], "{view:?}");
        stage.select(&["001.txt", "002.txt"]);
        stage.window.pointer_leave();
        stage.rest();
        assert_eq!(of(&stage), [1.0, 1.0, 0.0], "{view:?}");
    }
}

#[test]
fn a_box_pressed_twice_is_as_it_was_and_opens_nothing() {
    for carries in [false, true] {
        let mut stage = Stage::new(&["one/a", "two/b"]);
        stage.app().settings.selection_boxes = true;
        stage.app().input.carries_by_box = carries;
        for view in VIEWS {
            stage.run(view);
            let point = stage.at(&format!("{}/box", stage.item("two")));
            stage.double_click(point);
            assert_eq!(stage.names(), ["one", "two"], "{view:?}");
            assert!(stage.chosen().is_empty(), "{view:?}");
        }
    }
}

#[test]
fn all_groups_are_folded_and_opened_at_once_where_there_are_any() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt"]);
    let can = |stage: &mut Stage| {
        [Command::GroupCollapseAll, Command::GroupExpandAll].map(|it| stage.app().can(it))
    };
    assert_eq!(can(&mut stage), [false, false], "there is no group");
    stage.run(Command::GroupName);
    assert_eq!(can(&mut stage), [true, false], "all are open");
    stage.run(Command::GroupCollapseAll);
    assert_eq!((stage.names(), can(&mut stage)), (vec![], [false, true]));
    assert!(stage.shows("3 in closed groups") && !stage.shows("filtered out"));
    stage.run(Command::GroupExpandAll);
    assert_eq!(stage.names(), ["a.txt", "b.txt", "c.txt"]);
}
