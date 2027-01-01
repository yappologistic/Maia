//! Signs of the system in a window that is open. Which signs are shown counts for the whole
//! program, so this runs in one of its own.

use maia_ui::{icons, sf};
use rune::{Cx, El, Env, Runtime};

fn view(_: &String, _: &mut Cx<String>) -> El {
    rune::el()
        .size(40.0, 40.0)
        .child(rune::icon(&icons::ARCHIVE, 16.0))
}

/// Where in the picture of all signs each of those that are drawn is.
fn drawn(window: &Runtime<String>) -> Vec<[f32; 4]> {
    window.instances().iter().map(|it| it.uv).collect()
}

/// Maia counts on this in `poll_font`: Rune goes on showing the old signs until the fonts are
/// other ones, and a space behind their names makes them that.
#[test]
fn a_space_behind_the_fonts_has_rune_draw_the_new_signs() {
    let mut window = Runtime::new(String::new(), view, (100.0, 100.0), Env::default());
    window.set_font_families("sans-serif", "monospace");
    window.frame(0.1);
    window.frame(0.1);
    let before = drawn(&window);
    assert_eq!(before.len(), 1, "the sign is all there is");

    sf::keep(vec![Some("M100 100L900 100L900 900Z".to_owned())], 1000.0);
    sf::show();
    window.set_font_families("sans-serif ", "monospace");
    window.frame(0.1);
    assert_ne!(drawn(&window), before);
}
