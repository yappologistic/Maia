//! The shadow of the toolbar's glass, by what lies under it.

use maia_config::Command;
use maia_desktop::appearance::Scheme;
use maia_media::Pixels;
use maia_ui::glass::Beneath;

use super::super::Stage;
use super::styled;

/// Turns the wheel and waits until the list stands still. What lies under the toolbar then, which
/// every piece of glass in it has to have the shadow for.
fn turned(stage: &mut Stage, notches: f32) -> Beneath {
    stage.wheel((450.0, 300.0), notches, "");
    stage.pause();
    let beneath = stage.app().shade.beneath();
    let all = drawn(stage);
    assert!(all.len() >= 4, "{all:?}");
    let light = !stage.app().look.colors.dark;
    let black = match beneath {
        Beneath::Nothing if light => 0.053,
        Beneath::Something => 0.069,
        Beneath::Dark => 0.133,
        Beneath::Nothing => 0.046,
    };
    for one in all {
        assert!((one - black).abs() < 1e-3, "{beneath:?}: {one}");
    }
    beneath
}

/// How black the shadows are around what is as high as the toolbar's glass.
fn drawn(stage: &Stage) -> Vec<f32> {
    let all = stage.window.instances().iter();
    // 36 points and what the shadow is larger by, and 8 above it that it falls down
    let is_one = |rect: [f32; 4]| (rect[1] - 8.0).abs() < 0.1 && (rect[3] - 52.0).abs() < 0.1;
    all.filter(|it| is_one(it.rect) && it.fill[..3] == [0.0; 3])
        .map(|it| it.fill[3])
        .collect()
}

/// A window of pictures that are all of this colour.
fn pictures(colour: [u8; 3]) -> Stage {
    let names: Vec<String> = (10..90).map(|at| format!("photo {at}.png")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = styled((900.0, 520.0), &names);
    let [red, green, blue] = colour;
    let rgba = [red, green, blue, 255].repeat(90 * 60);
    let picture = Pixels::new(90, 60, rgba).unwrap();
    let picture = maia_media::picture::encode_png(&picture, &[]).unwrap();
    for name in &names {
        std::fs::write(stage.path(name), &picture).unwrap();
    }
    stage.run(Command::ViewMedium);
    stage.rest();
    stage
}

#[test]
fn the_shadow_of_the_toolbar_is_dark_while_dark_pictures_lie_under_it() {
    let mut stage = pictures([40, 60, 30]);
    assert_eq!(turned(&mut stage, 1.0), Beneath::Nothing);
    let seen: Vec<_> = (0..6).map(|_| turned(&mut stage, -1.0)).collect();
    assert!(seen.contains(&Beneath::Dark), "{seen:?}");
    assert!(!seen.contains(&Beneath::Nothing), "{seen:?}");

    // While the list moves nothing is done for it
    let now = stage.app().shade.beneath();
    for _ in 0..8 {
        let turn = rune::WheelEvent::new(0.0, -17.0).at(450.0, 300.0);
        stage.window.wheel_event(turn);
        stage.window.frame(0.016);
        assert_eq!(stage.app().shade.beneath(), now);
    }
    assert_eq!(turned(&mut stage, 100.0), Beneath::Nothing);

    // A dark window has one shadow for all
    crate::scenes::manner::put_on_mac(stage.app(), Scheme::Dark, false);
    stage.rest();
    for _ in 0..3 {
        assert_eq!(turned(&mut stage, -1.0), Beneath::Nothing);
    }
}

/// Once the list goes on beneath the toolbar its shadow is a little darker, and no more.
fn see_light(stage: &mut Stage) {
    for _ in 0..6 {
        assert_eq!(turned(stage, -1.0), Beneath::Something);
    }
    // Rows end below the toolbar
    stage.run(Command::ViewTree);
    assert_eq!(turned(stage, -1.0), Beneath::Nothing);
}

#[test]
fn light_pictures_darken_the_shadow_of_the_toolbar_a_little() {
    see_light(&mut pictures([235, 240, 230]));
}

#[test]
fn letters_darken_the_shadow_of_the_toolbar_a_little() {
    let names: Vec<String> = (10..90).map(|at| format!("file {at}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = styled((900.0, 520.0), &names);
    stage.run(Command::ViewMedium);
    see_light(&mut stage);
}
