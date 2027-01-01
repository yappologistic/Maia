//! Pictures with their names, and the slider below them.

use maia_config::Command;

use super::super::Stage;
use super::styled;
use crate::list::Mode;

const FILES: [&str; 9] = [
    "a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt", "h.txt", "i.txt",
];

fn size(stage: &mut Stage) -> f32 {
    match stage.app().tab().mode() {
        Mode::Tiles(size) => size,
        other => panic!("{other:?} has no pictures"),
    }
}

#[test]
fn pictures_are_as_far_apart_as_in_finder_however_wide_the_window_is() {
    for wide in [620.0, 700.0, 777.0, 901.0, 1180.0] {
        let mut stage = styled((wide, 600.0), &FILES);
        stage.run(Command::ViewMedium);
        assert_eq!(size(&mut stage).round(), 64.0);
        let list = stage.rect(&crate::list::key(stage.window.state.tab()));
        // The middle of an item, and its top, which is that of the picture.
        let at = |name: &str| {
            let [x, y, w, _] = stage.rect(&stage.item(name));
            [x + w / 2.0, y]
        };
        let [x, y] = at("a.txt");
        // As measured in macOS 26, whose toolbar is 52 points high.
        assert_eq!([x - list[0], y], [66.0, 52.0 + 14.0], "{wide}");
        let [next, same] = at("b.txt");
        assert_eq!([next - x, same - y], [112.0, 0.0], "{wide}");
        let across = ((list[2] - 10.0) / 112.0).floor() as usize;
        let below = at(FILES[across]);
        assert_eq!([below[0] - x, below[1] - y], [0.0, 112.0], "{wide}");
    }
}

#[test]
fn the_slider_below_the_pictures_changes_their_size() {
    let mut stage = styled((900.0, 560.0), &FILES);
    let slider = format!("icon-size-{}", stage.app().panels.active());
    stage.run(Command::ViewDetails);
    assert!(stage.finds(&slider).is_none(), "rows have no size");
    stage.run(Command::ViewMedium);
    let [x, y, w, h] = stage.rect(&slider);
    let at = |share: f32| (x + 1.0 + (w - 2.0) * share, y + h / 2.0);
    stage.carry(at(0.3), at(1.0));
    assert_eq!(size(&mut stage), 144.0);
    stage.carry(at(1.0), at(0.0));
    assert_eq!(size(&mut stage), 48.0);
    // By keys too, once it has the keyboard.
    stage.window.update(|_, tx| tx.focus(slider, true));
    stage.press("right");
    assert!(size(&mut stage) > 48.0);
    // The button of the view that is on keeps the size.
    let chosen = size(&mut stage);
    let icons = format!("{}/view_medium", stage.app().panels.active());
    stage.click(&icons);
    assert_eq!(size(&mut stage), chosen);
}

#[test]
fn what_is_between_two_pictures_belongs_to_the_list() {
    let mut stage = styled((900.0, 560.0), &FILES);
    stage.run(Command::ViewMedium);
    let [x, y, w, h] = stage.rect(&stage.item("b.txt"));
    let between = (x + w / 2.0 - 56.0, y + h / 2.0);
    stage.click(&stage.item("b.txt"));
    assert_eq!(stage.chosen(), ["b.txt"]);
    // A press there lets go of what is chosen, and a band can begin there and touch nothing yet.
    stage.carry(between, (between.0 + 12.0, between.1 + 12.0));
    assert_eq!(stage.chosen(), [""; 0]);
    stage.carry(between, (x + w / 2.0, between.1 + 12.0));
    assert_eq!(stage.chosen(), ["b.txt"]);
    stage.carry(between, (x + w / 2.0 - 112.0, between.1 + 12.0));
    assert_eq!(stage.chosen(), ["a.txt"]);
}

#[test]
fn a_long_name_has_two_lines_and_keeps_its_ending() {
    let long = "Meeting notes of the second week of March and what came after it.txt";
    let mut stage = styled((900.0, 560.0), &[long, "short.txt"]);
    stage.run(Command::ViewMedium);
    let item = stage.item(long);
    let elements = stage.window.elements();
    let words = elements.iter().filter(|el| el.path.contains(&item));
    let is_of_name = |text: &String| long.contains(text.as_str());
    let lines: Vec<_> = words
        .filter(|el| el.text.as_ref().is_some_and(is_of_name))
        .collect();
    let said: String = lines.iter().filter_map(|el| el.text.as_deref()).collect();
    assert_eq!((lines.len(), said.as_str()), (2, long));
    let [first, second] = [lines[0].rect, lines[1].rect];
    assert!(
        second[1] >= first[1] + first[3] - 0.5,
        "one is below the other"
    );
    let [x, _, w, _] = stage.rect(&item);
    for line in [first, second] {
        assert!(line[0] >= x && line[0] + line[2] <= x + w, "{line:?}");
    }
}
