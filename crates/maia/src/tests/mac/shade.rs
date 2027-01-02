//! The shadow of the toolbar's glass, by what lies under it.

use maia_config::Command;
use maia_desktop::appearance::Scheme;

use super::super::Stage;
use super::styled;

/// Turns the wheel and waits until the list stands still. How dark the shadow is then, from 0 to 1,
/// which is what is drawn around every piece of glass in the toolbar.
fn turned(stage: &mut Stage, notches: f32) -> f32 {
    stage.wheel((450.0, 300.0), notches, "");
    stage.pause();
    let share = stage.app().shade.share();
    let all = drawn(stage);
    assert!(all.len() >= 4, "{all:?}");
    let [light, dark] = [0.046, 0.115];
    for black in all {
        assert!((black - light - share * (dark - light)).abs() < 1e-3);
    }
    share
}

/// How black the shadows are around what is as high as the toolbar's glass.
fn drawn(stage: &Stage) -> Vec<f32> {
    let all = stage.window.instances().iter();
    // 36 points and what the shadow is larger by, and 8 above it that it falls down
    let is_one = |rect: [f32; 4]| [rect[1], rect[3]] == [8.0, 52.0];
    all.filter(|it| is_one(it.rect) && it.fill[..3] == [0.0; 3])
        .map(|it| it.fill[3])
        .collect()
}

#[test]
fn the_shadow_of_the_toolbar_is_dark_while_pictures_lie_under_it() {
    let photo = include_bytes!("../../../../maia-media/samples/full-colour.jpg");
    let names: Vec<String> = (10..90).map(|at| format!("photo {at}.jpg")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = styled((900.0, 520.0), &names);
    for name in &names {
        std::fs::write(stage.path(name), photo).unwrap();
    }
    stage.run(Command::ViewMedium);
    stage.rest();
    assert!(turned(&mut stage, 1.0) <= 0.0, "nothing is under it yet");
    let most = (0..6).map(|_| turned(&mut stage, -1.0)).fold(0.0, f32::max);
    assert!(most > 0.5, "pictures are under it: {most}");

    // While the list moves nothing is done for it
    let now = stage.app().shade.share();
    for _ in 0..8 {
        let turn = rune::WheelEvent::new(0.0, -17.0).at(450.0, 300.0);
        stage.window.wheel_event(turn);
        stage.window.frame(0.016);
        assert!((stage.app().shade.share() - now).abs() < f32::EPSILON);
    }
    assert!(turned(&mut stage, 100.0) <= 0.0, "the list is at its top");

    // A dark window has one shadow for all
    crate::scenes::manner::put_on_mac(stage.app(), Scheme::Dark, false);
    stage.rest();
    for _ in 0..3 {
        assert!(turned(&mut stage, -1.0) <= 0.0);
    }
}

#[test]
fn letters_leave_the_shadow_of_the_toolbar_as_it_is() {
    let names: Vec<String> = (10..90).map(|at| format!("file {at}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = styled((900.0, 520.0), &names);
    for view in [Command::ViewMedium, Command::ViewTree, Command::ViewColumns] {
        stage.run(view);
        for _ in 0..3 {
            assert!(turned(&mut stage, -1.0) <= 0.0, "{view:?}");
        }
    }
}
