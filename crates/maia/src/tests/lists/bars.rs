use super::*;

/// Drags from one point to another.
fn drag(stage: &mut Stage, from: (f32, f32), to: (f32, f32)) {
    stage.window.pointer_move(from.0, from.1);
    stage.rest();
    stage.carry(from, to);
}

#[test]
fn the_bar_at_the_edge_moves_a_long_list() {
    for (zoom, role) in [(0.0, "row"), (0.3, "option")] {
        let mut stage = stage_of((1000.0, 700.0), &many(3000));
        stage.app().set_zoom(zoom);
        stage.rest();
        let seen = |stage: &Stage, name: &str| {
            let mut labels = stage.labels(role).into_iter();
            labels.any(|label| label.starts_with(name))
        };
        assert!(seen(&stage, "000.txt"));
        let right = 1000.0 - 14.0;
        let top = if zoom == 0.0 { 130.0 } else { 100.0 };
        drag(&mut stage, (right, top), (right, 690.0));
        assert!(seen(&stage, "2999.txt"), "the end is there at {zoom}");
        assert!(
            stage.app().tab().choice.marks.is_empty(),
            "nothing is chosen"
        );
    }
}

#[test]
fn names_have_their_bar_below() {
    let mut stage = stage_of((1000.0, 700.0), &many(3000));
    stage.app().set_zoom(0.2);
    stage.rest();
    let (left, low) = (240.0, 658.0);
    drag(&mut stage, (left, low), (990.0, low));
    assert!(stage.shows("2999.txt"));
}
