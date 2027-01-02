//! A window that fills the screen in the style of macOS, whose menus and title bar come down over it.

use maia_config::Command;

use super::styled;

const SIZE: (f32, f32) = (1000.0, 640.0);
const BARS: f32 = 62.0;

#[test]
fn nothing_is_below_the_bars_of_the_system_while_they_are_there() {
    let mut stage = styled(SIZE, &["a.txt", "b.txt"]);
    stage.run(Command::ViewTree);
    let rows = ["a.txt", "b.txt"].map(|name| stage.item(name));
    let keys = ["side", "side-head", rows[0].as_str(), rows[1].as_str()];
    let before = keys.map(|key| stage.rect(key));
    stage.app().ground.posed_cover = BARS;
    stage.rest();
    for (key, was) in keys.iter().zip(before) {
        let [x, y, wide, high] = stage.rect(key);
        assert!(y >= BARS, "{key} at {y}");
        assert!(y + high <= SIZE.1, "{key} ends at {}", y + high);
        assert_eq!([x, y, wide], [was[0], was[1] + BARS, was[2]], "{key}");
    }
    stage.app().ground.posed_cover = 0.0;
    stage.rest();
    assert_eq!(keys.map(|key| stage.rect(key)), before);
}

#[test]
fn quick_look_stays_below_the_bars_and_the_buttons_of_the_window() {
    /// How far down the buttons of a window reach under macOS's title bar or without one.
    const BUTTONS: f32 = 36.0;
    let mut stage = styled(SIZE, &["a.txt", "b.txt"]);
    stage.click(&stage.item("a.txt"));
    stage.press("space");
    for is_whole in [false, true] {
        if is_whole {
            stage.click("quick/fill");
        }
        for bars in [0.0, BARS, 0.0] {
            stage.app().ground.posed_cover = bars;
            stage.rest();
            let [_, y, _, high] = stage.rect("quick");
            assert!(y >= bars + BUTTONS, "{y} with bars of {bars}");
            assert!(y + high <= SIZE.1, "{y} and {high} with bars of {bars}");
            assert!(stage.finds("quick/close").is_some());
        }
    }
    stage.click("quick/close");
    stage.rest();
    assert!(stage.finds("quick").is_none());
}
