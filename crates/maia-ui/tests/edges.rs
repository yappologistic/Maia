//! The lines at the edge of what opens over a window in the style of macOS, as they are on the
//! screen.

use std::sync::Arc;

use maia_theme::OF_MAC;
use maia_ui::{Look, Pane, Style};
use rune::render::Gpu;
use rune::tooling::HeadlessStepperConfig;
use rune::{App, AppSpec, Color, Cx, El, el};

const SIZE: (f32, f32) = (300.0, 260.0);

fn look(dark: bool) -> Look {
    let theme = maia_theme::by_id(if dark { OF_MAC.1 } else { OF_MAC.0 });
    Look {
        style: Style::Mac,
        glass: 1.0,
        ..Look::new(theme.colors())
    }
}

/// Whether a machine without a graphics card is a mistake, and not just one that has none.
fn has_card() -> bool {
    cfg!(target_os = "macos")
}

/// A menu as large as the one that was measured, over one colour.
fn view(look: &Look, _: &mut Cx<Look>) -> El {
    let menu = look.glass_ground(el(), Pane::Menu, 13.0);
    el().size(SIZE.0, SIZE.1)
        .fill(Color::BLACK)
        .child(menu.absolute(40.0, 16.0).size(118.0, 174.0))
}

/// Read from a menu of macOS 26.7 over black: the two pixels at its upper edge, a third of its
/// width from the left, and the glass below them. In the dark there is a line of a faint white over
/// the light of the glass, which a light menu does not have.
#[test]
fn the_edge_of_a_menu_is_as_bright_as_that_of_macos() {
    // Windows never draws glass, and its card refuses the programs
    if cfg!(target_os = "windows") {
        return;
    }
    let Ok(gpu) = Gpu::try_new(Gpu::instance(), None) else {
        assert!(!has_card(), "there is no graphics card");
        return;
    };
    let gpu = Arc::new(gpu);
    for (dark, edge) in [(true, [93, 83, 22]), (false, [229, 205, 177])] {
        let new: fn() -> Look = if dark { || look(true) } else { || look(false) };
        let config = HeadlessStepperConfig::default().scale(2.0).dark(dark);
        let mut window = App::new(AppSpec::new("menu", SIZE, new, view))
            .effect_compositor(maia_ui::glass::Painting::default())
            .headless_stepper_with_gpu(Arc::clone(&gpu), config)
            .unwrap();
        let (frame, _) = window.step_and_read_rgba().unwrap();
        let x = (40 + 118 / 3) * 2;
        let seen = [32, 33, 40].map(|y| frame.pixel(x, y).unwrap()[1]);
        let apart = seen
            .iter()
            .zip(edge)
            .map(|(one, other)| one.abs_diff(other));
        assert!(
            apart.max() <= Some(4),
            "dark {dark}: {seen:?} and not {edge:?}"
        );
    }
}
