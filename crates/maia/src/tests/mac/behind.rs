//! The window while another one is being worked in. Finder draws what is around the list pale then,
//! and the list as it was, with what is chosen on a grey.

use maia_desktop::appearance::Scheme;

use super::{Stage, styled};
use crate::scenes::manner::put_on_mac;

const FILES: [&str; 3] = ["a.txt", "b.txt", "c.txt"];

/// Whether something of the item called `name` has the accent of what is chosen, and how much is
/// left of the sidebar.
fn seen(stage: &mut Stage, name: &str) -> (bool, f32) {
    stage.rest();
    let accent = stage.app().look.colors.selected;
    let item = stage.item(name);
    let elements = stage.window.elements();
    let mut of_it = elements.iter().filter(|el| el.path.contains(&item));
    let is_lit = of_it.any(|el| el.fill == accent);
    let side = elements.iter().find(|el| el.path.ends_with("/side-list"));
    (is_lit, side.expect("there is a sidebar").opacity)
}

#[test]
fn a_window_behind_another_is_pale_around_its_list() {
    for dark in [false, true] {
        let mut stage = styled((900.0, 560.0), &FILES);
        let scheme = if dark { Scheme::Dark } else { Scheme::Light };
        put_on_mac(stage.app(), scheme, false);
        stage.click(&stage.item("b.txt"));
        let front = seen(&mut stage, "b.txt");
        assert!(front.0 && front.1 > 0.99, "{dark}: {front:?}");
        stage.window.window_focus(false);
        let behind = seen(&mut stage, "b.txt");
        assert!(!behind.0, "no accent: {dark}");
        assert!((behind.1 - 0.5).abs() < 0.01, "{dark}: {}", behind.1);
        stage.window.window_focus(true);
        assert_eq!(seen(&mut stage, "b.txt"), front);
    }
}

#[test]
fn who_wants_more_contrast_keeps_it_in_a_window_behind() {
    let mut stage = styled((900.0, 560.0), &FILES);
    put_on_mac(stage.app(), Scheme::Light, true);
    stage.window.window_focus(false);
    assert!(seen(&mut stage, "b.txt").1 > 0.99);
}
