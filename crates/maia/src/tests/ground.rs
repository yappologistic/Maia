//! What the window lies on, with a system that has materials, takes them away or has none.

use maia_base::can;
use maia_config::settings::WindowGround;
use maia_desktop::appearance::{Appearance, Watch};
use maia_ui::Style;
use rune::WindowBackdrop;

use super::Stage;
use crate::manner;
use crate::options::Options;

/// What this system has, if it has any.
fn chosen() -> Option<(WindowGround, WindowBackdrop)> {
    if can::MATERIALS {
        Some((WindowGround::Mica, WindowBackdrop::Mica))
    } else {
        can::BLUR.then_some((WindowGround::Blur, WindowBackdrop::Blur))
    }
}

fn desktop(stage: &mut Stage, translucent: bool, high_contrast: bool) {
    stage.app().engines.appearance = Some(Watch::stand_in(Appearance {
        translucent,
        high_contrast,
        ..Appearance::default()
    }));
}

/// What the window is filled with when `there` is behind it.
fn fill(stage: &mut Stage, there: WindowBackdrop) -> rune::Color {
    let app = stage.app();
    app.ground(there, &app.engines.bell.wake())
}

fn grant(stage: &mut Stage, there: WindowBackdrop) {
    stage.window.set_window_backdrop(there);
    stage.rest();
    stage.pause();
}

#[test]
fn the_ground_lets_through_only_what_the_system_gives_and_wants() {
    let Some((ground, there)) = chosen() else {
        return;
    };
    let mut stage = Stage::new(&["a.txt"]);
    desktop(&mut stage, true, false);
    stage.pause();
    let solid = (*stage.app().look).clone();
    assert!(solid.colors.ground.a >= 1.0);
    // Chosen, and not there: nothing at all looks different.
    stage.app().settings.window_ground = ground;
    stage.app().keep_settings();
    stage.pause();
    assert_eq!(*stage.app().look, solid);
    assert!(stage.app().ground.is_refused());
    grant(&mut stage, there);
    assert!(fill(&mut stage, there).a < 1.0);
    assert!(!stage.app().ground.is_refused());
    // The person turns transparency off in the system, or asks for more contrast.
    for (translucent, contrast) in [(false, false), (true, true)] {
        desktop(&mut stage, translucent, contrast);
        stage.pause();
        assert_eq!(*stage.app().look, solid);
        assert!(fill(&mut stage, there).a >= 1.0);
        desktop(&mut stage, true, false);
        stage.pause();
        assert!(fill(&mut stage, there).a < 1.0);
    }
    // The graphics card is gone.
    assert!(fill(&mut stage, WindowBackdrop::None).a >= 1.0);
    grant(&mut stage, WindowBackdrop::None);
    assert_eq!(*stage.app().look, solid);
}

#[test]
fn a_material_is_not_drawn_behind_a_window_without_the_keyboard() {
    let Some((ground, there)) = chosen() else {
        return;
    };
    let mut stage = Stage::new(&["a.txt"]);
    desktop(&mut stage, true, false);
    stage.app().settings.window_ground = ground;
    grant(&mut stage, there);
    stage.window.window_focus(false);
    stage.rest();
    // Windows shows one grey there. The desktop of Linux blurs on.
    let is_solid = fill(&mut stage, there).a >= 1.0;
    assert_eq!(is_solid, can::MATERIALS);
    stage.window.window_focus(true);
    stage.rest();
    assert!(fill(&mut stage, there).a < 1.0);
}

#[test]
fn options_say_when_the_system_has_nothing_to_let_through() {
    let Some((ground, there)) = chosen() else {
        return;
    };
    let mut stage = Stage::new(&["a.txt"]);
    desktop(&mut stage, true, false);
    stage.app().settings.window_ground = ground;
    stage.pause();
    stage.window.update(|app, _| {
        let options = Options::finding(app, "window background");
        app.show(options);
    });
    stage.rest();
    assert!(
        stage.shows("Solid for now: the system can't do it here, or transparency is turned off.")
    );
    grant(&mut stage, there);
    assert!(
        !stage.shows("Solid for now: the system can't do it here, or transparency is turned off.")
    );
}

#[test]
fn the_title_is_quieter_while_another_window_has_the_keyboard() {
    let quieter = |mut stage: Stage| {
        let before = stage.app().title_ink();
        stage.window.window_focus(false);
        stage.rest();
        let is_quiet = stage.app().title_ink() == stage.app().look.colors.quiet;
        stage.window.window_focus(true);
        stage.rest();
        assert_eq!(stage.app().title_ink(), before);
        is_quiet
    };
    assert!(quieter(super::command_bar::styled(
        (1000.0, 700.0),
        &["a.txt"]
    )));
    assert!(!quieter(Stage::new(&["a.txt"])), "Maia's own stays");
}

#[test]
fn glass_goes_with_the_transparency_of_the_system_and_only_the_style_of_macos_has_it() {
    let mut stage = Stage::new(&["a.txt"]);
    for (style, translucent, glass) in [
        (Style::Mac, true, 1.0),
        (Style::Mac, false, 0.0),
        (Style::Own, true, 0.0),
    ] {
        manner::play(Some(Style::Mac));
        stage.app().settings.mac_style = style == Style::Mac;
        desktop(&mut stage, translucent, false);
        stage.app().settings_changed();
        stage.pause();
        assert_eq!(stage.app().look.glass, glass, "{style:?} {translucent}");
    }
    manner::play(None);
}
