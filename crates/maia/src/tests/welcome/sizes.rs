//! The tour and what is new in windows and with text of every size.

use super::*;

const WINDOWS: [(f32, f32); 6] = [
    (420.0, 320.0),
    (500.0, 400.0),
    (700.0, 500.0),
    (900.0, 560.0),
    (1100.0, 720.0),
    (1920.0, 1080.0),
];
/// Sizes of text, from the least to the most.
const TEXTS: [f32; 5] = [8.4, 12.0, 16.0, 18.0, 24.0];

/// `inner` lies within `outer`, each with its left, top, width and height.
fn holds(outer: [f32; 4], inner: [f32; 4]) -> bool {
    (0..2).all(|at| {
        inner[at] >= outer[at] && inner[at] + inner[at + 2] <= outer[at] + outer[at + 2] + 0.01
    })
}

#[test]
fn every_step_fits_every_window() {
    for (size, text) in WINDOWS
        .into_iter()
        .flat_map(|size| TEXTS.map(|text| (size, text)))
    {
        let mut stage = Stage::sized(size, &["a.txt"]);
        stage.app().settings.font_size = text;
        stage.run(Command::Welcome);
        let mut next = None;
        for step in Step::ALL {
            let at = format!("{step:?} {size:?} text {text}");
            let window = stage.rect("tour");
            let on = stage.rect("tour/next");
            if step == Step::Welcome {
                // What there is of it can be scrolled to in the smallest.
                assert!(on[0] >= 0.0 && on[0] + on[2] <= window[2], "{at}: {on:?}");
            } else {
                assert!(holds(window, on), "{at}: {on:?} in {window:?}");
                assert!(holds(window, stage.rect("tour/back")), "{at}");
                // The way on stays where it is, whatever stands on it.
                let right = [on[0] + on[2], on[1]];
                let was = *next.get_or_insert(right);
                assert!((0..2).all(|to| (was[to] - right[to]).abs() < 0.01), "{at}");
            }
            if step != Step::Ready {
                assert!(holds(window, stage.rect("tour/skip")), "{at}");
            }
            // From here on all four things with their keys are in sight at once.
            let is_usual = size.0 >= 700.0 && text <= 12.0;
            if step == Step::Try && is_usual {
                for task in 0..TASKS.len() {
                    let [_, y, _, h] = stage.rect(&format!("tour/task/{task}"));
                    assert!(y + h <= on[1], "{task} {at}");
                }
            }
            if step == Step::Look && is_usual {
                let [_, y, _, h] = stage.rect("tour/theme/5");
                assert!(y + h <= on[1], "{at}");
            }
            if step == Step::Welcome {
                stage.press("enter");
            } else {
                stage.click("tour/next");
            }
        }
        assert!(!is_open(&mut stage));
    }
}

#[test]
fn what_is_new_can_be_closed_in_every_window() {
    for size in WINDOWS {
        for text in TEXTS {
            let mut stage = Stage::sized(size, &["a.txt"]);
            stage.app().settings.font_size = text;
            stage.run(Command::WhatsNew);
            let (window, done) = (stage.rect("news"), stage.rect("news/done"));
            let at = format!("{size:?} text {text}: {done:?} in {window:?}");
            assert!(holds(window, done), "{at}");
            // There is something of it to read, and nothing of that is under the buttons.
            let [_, y, _, h] = stage.rect("news/scrolls");
            assert!(h >= 48.0 && y + h <= done[1], "{at}: {y} {h}");
            stage.click("news/done");
            assert!(!tells_news(&mut stage));
        }
    }
}
