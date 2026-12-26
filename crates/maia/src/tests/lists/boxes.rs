use super::*;

/// A list with boxes, and the points of the boxes of the items at these places.
fn boxes() -> (Stage, impl Fn(&Stage, usize) -> (f32, f32)) {
    let mut stage = stage_of((1000.0, 700.0), &many(12));
    stage.app().settings.selection_boxes = true;
    stage.rest();
    let at = |stage: &Stage, place: usize| {
        let name = format!("{place:03}.txt");
        stage.at(&format!("{}/box", stage.item(&name)))
    };
    (stage, at)
}

#[test]
fn a_drag_over_boxes_ticks_them_and_another_takes_the_ticks_away() {
    for view in [Command::ViewDetails, Command::ViewColumns] {
        let (mut stage, at) = boxes();
        stage.run(view);
        let (from, to) = (at(&stage, 2), at(&stage, 6));
        stage.carry(from, to);
        let ticked: Vec<String> = (2..7).map(|at| format!("{at:03}.txt")).collect();
        assert_eq!(stage.chosen(), ticked);
        assert!(!stage.app().is_banding());
        // The first one says what the others become.
        let (from, to) = (at(&stage, 8), at(&stage, 5));
        stage.carry(from, to);
        assert_eq!(stage.chosen().len(), 7);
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
fn a_drag_over_boxes_goes_past_the_heads_of_groups() {
    let mut stage = Stage::new(&["a1", "a2", "k1", "k2", "z1"]);
    stage.app().settings.selection_boxes = true;
    stage.run(Command::GroupName);
    let at = |stage: &Stage, name: &str| stage.at(&format!("{}/box", stage.item(name)));
    let (from, to) = (at(&stage, "a2"), at(&stage, "k1"));
    assert!(to.1 - from.1 > 50.0, "a head is between them");
    stage.carry(from, to);
    assert_eq!(stage.chosen(), ["a2", "k1"]);
}
