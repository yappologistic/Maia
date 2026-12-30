//! A file manager answers at once: what a key or the pointer causes is on the screen whole in the
//! next picture.

use std::collections::HashMap;

use super::*;

/// Every key that opens, closes or moves something.
pub(super) const KEYS: &str = "down, end, home, shift end, ctrl a, escape, ctrl shift 5, right, end, \
    ctrl shift 1, ctrl i, down, ctrl i, ctrl t, ctrl w, ctrl p, a, escape, ctrl shift p, down, \
    escape, ctrl b, ctrl b, f1, escape, f2, escape, enter, alt up, ctrl j, ctrl j";

#[test]
fn nothing_goes_on_moving_after_a_key_or_under_the_pointer() {
    let names: Vec<String> = (10..99).map(|n| format!("{n}/a.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = Stage::new(&names);
    for key in KEYS.split(", ") {
        stage.strike(key);
        assert_eq!(gliding(&mut stage), [""; 0], "after {key}");
        stage.rest();
    }
    for at in [(300.0, 200.0), (300.0, 240.0), (60.0, 200.0), (300.0, 20.0)] {
        stage.window.pointer_move(at.0, at.1);
        assert_eq!(gliding(&mut stage), [""; 0], "with the pointer at {at:?}");
    }
}

/// What takes more than two steps to its place or its look within a quarter of a second. What has
/// to be read first takes one or two, what glides ten. Bars that show how far a list is come and
/// go by themselves, and so does the ring of what takes long.
pub(super) fn gliding(stage: &mut Stage) -> Vec<String> {
    let mut last = HashMap::new();
    let mut steps: HashMap<String, usize> = HashMap::new();
    for _ in 0..15 {
        stage.window.frame(FRAME);
        let all = stage.window.elements().into_iter();
        let own = ["/scroll-bar", "spinner"];
        let all = all.filter(|el| !own.iter().any(|own| el.path.contains(own)));
        let now = all.map(|el| (el.path, (el.rect, el.effective_fill, el.opacity)));
        let now: HashMap<_, _> = now.collect();
        for (path, look) in &now {
            if last.get(path).is_some_and(|last| last != look) {
                *steps.entry(path.clone()).or_default() += 1;
            }
        }
        last = now;
    }
    let glides = steps.into_iter().filter(|(_, steps)| *steps > 2);
    glides.map(|(path, _)| path).collect()
}

#[test]
fn a_ring_says_only_that_something_takes_long() {
    let view = |waits: &bool, cx: &mut rune::Cx<bool>| {
        let look = maia_ui::Look::new(maia_theme::by_id("").colors());
        cx.reduced_motion(true);
        let ring = maia_ui::spinner(&look, 20.0, look.colors.ink);
        rune::el()
            .instant_changes()
            .children(waits.then(|| ring.key("ring")))
    };
    let mut window = Runtime::new(false, view, (100.0, 100.0), Env::new(false, 1.0));
    let seen = |window: &Runtime<bool>| {
        let ring = window.elements().into_iter();
        let mut ring = ring.filter(|el| el.key.as_deref() == Some("ring"));
        ring.next().unwrap().opacity
    };
    window.frame(FRAME);
    window.update(|waits, _| *waits = true);
    window.frame(FRAME);
    window.frame(0.1);
    assert_eq!(seen(&window), 0.0);
    for _ in 0..20 {
        window.frame(FRAME);
    }
    assert_eq!(seen(&window), 1.0);
}
