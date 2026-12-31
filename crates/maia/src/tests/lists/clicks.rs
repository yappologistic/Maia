//! How many clicks open something.

use super::*;

const FILES: [&str; 6] = [
    "one/a.txt",
    "one/b.txt",
    "one/inner/deep.txt",
    "many/in/a/",
    "many/in/b/",
    "many/in/c/",
];
/// What is opened by one click: nothing, folders, and everything.
const WAYS: [(bool, bool); 3] = [(false, false), (true, true), (true, false)];

/// Files and folders in a window where one click opens this.
fn begun((single, only_folders): (bool, bool)) -> Stage {
    let mut stage = Stage::new(&FILES);
    let settings = &mut stage.app().settings;
    (settings.single_click, settings.single_click_folders_only) = (single, only_folders);
    stage.go("one");
    stage
}

/// What a program that opens the files is given, a line for each time. `None` where a test starts
/// no program.
fn reader(stage: &Stage) -> Option<std::path::PathBuf> {
    let out = stage.application("reader", "Reader", "text/plain")?;
    let script = format!("printf '%s\\n' \"$@\" >> '{}'", out.display());
    stage.tool("reader", &script);
    Some(out)
}

/// The names of what was opened, once there was time for more.
fn opened(stage: &mut Stage, out: &std::path::Path) -> Vec<String> {
    for _ in 0..10 {
        stage.pause();
    }
    let all = std::fs::read_to_string(out).unwrap_or_default();
    let name = |line: &str| line.rsplit('/').next().unwrap_or_default().to_owned();
    all.lines().map(name).collect()
}

/// The folder that is shown.
fn here(stage: &mut Stage) -> String {
    let path = stage.app().tab().path.clone();
    path.file_name().unwrap().display().to_string()
}

/// A hand with a clock.
struct Hand {
    stage: Stage,
    now: f64,
}

impl Hand {
    /// Does nothing until `then`, in steps in which folders are read.
    fn until(&mut self, then: f64) {
        while self.now + 0.001 < then {
            let step = (then - self.now).min(0.01);
            self.stage.window.frame(step);
            self.now += step;
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
    }

    /// Presses from `down` to `up`.
    fn press(&mut self, (x, y): (f32, f32), [down, up]: [f64; 2]) {
        self.until(down);
        self.stage.window.pointer_move(x, y);
        self.stage.window.pointer_down(x, y);
        self.until(up);
        self.stage.window.pointer_up(x, y);
        self.until(up + 0.01);
    }
}

#[test]
fn two_clicks_open_a_file_once_whatever_one_click_does() {
    for way in WAYS {
        let mut stage = begun(way);
        let Some(out) = reader(&stage) else {
            return;
        };
        let file = stage.item("a.txt");
        let at = stage.at(&file);
        stage.double_click(at);
        stage.written(&out);
        let all = opened(&mut stage, &out);
        assert_eq!(all, ["a.txt"], "{way:?}");
    }
}

#[test]
fn a_hand_that_slips_a_little_still_clicks_twice() {
    let stage = begun((false, false));
    let folder = stage.item("inner");
    let (x, y) = stage.at(&folder);
    let mut hand = Hand { stage, now: 0.0 };
    hand.press((x, y), [0.0, 0.05]);
    hand.press((x + 3.5, y - 3.5), [0.3, 0.35]);
    assert_eq!(here(&mut hand.stage), "inner");
}

#[test]
fn two_clicks_open_a_file_beside_the_list_once_too() {
    // At its name and at the end of its row. Its sign is a box once it is chosen.
    for share in [0.25, 0.9] {
        for way in WAYS {
            let mut stage = begun(way);
            let Some(out) = reader(&stage) else {
                return;
            };
            stage.run(Command::ViewColumns);
            stage.go("one/inner");
            let file = stage.called("option", "a.txt");
            let all = stage.window.elements();
            let row = all.iter().find(|el| el.path == file).unwrap().rect;
            let at = (row[0] + row[2] * share, row[1] + row[3] * 0.5);
            let mut hand = Hand { stage, now: 0.0 };
            hand.press(at, [0.0, 0.05]);
            hand.press(at, [0.25, 0.3]);
            let mut stage = hand.stage;
            let all = opened(&mut stage, &out);
            assert_eq!(all, ["a.txt"], "{share} {way:?}");
        }
    }
}

#[test]
fn one_click_opens_folders_only_where_that_is_chosen() {
    let mut stage = begun((true, true));
    let file = stage.item("a.txt");
    stage.click(&file);
    assert_eq!(stage.chosen(), ["a.txt"]);
    assert_eq!(here(&mut stage), "one");
    let folder = stage.item("inner");
    stage.click(&folder);
    assert_eq!(stage.names(), ["deep.txt"]);
}

#[test]
fn the_second_of_two_clicks_does_nothing_in_the_folder_that_the_first_opened() {
    // Quick ones, and slow ones of which the second is held down for longer.
    for second in [[0.15, 0.2], [0.42, 0.62]] {
        for way in [(true, true), (true, false)] {
            for view in [Command::ViewDetails, Command::ViewColumns] {
                let mut stage = begun(way);
                stage.run(view);
                stage.go("many");
                let folder = stage.item("in");
                let at = stage.at(&folder);
                let mut hand = Hand { stage, now: 0.0 };
                hand.press(at, [0.0, 0.05]);
                hand.press(at, second);
                let mut stage = hand.stage;
                stage.rest();
                let what = format!("{view:?} {second:?} {way:?}");
                assert_eq!(here(&mut stage), "in", "{what}");
                // What came under the hand is chosen, and with columns that is beside the list.
                let under: &[&str] = if view == Command::ViewColumns {
                    &[]
                } else {
                    &["a"]
                };
                assert_eq!(stage.chosen(), under, "{what}");
            }
        }
    }
}

#[test]
fn a_quick_click_elsewhere_is_meant() {
    let mut stage = begun((true, false));
    stage.go("many");
    let folder = stage.item("in");
    let (x, y) = stage.at(&folder);
    let mut hand = Hand { stage, now: 0.0 };
    hand.press((x, y), [0.0, 0.05]);
    hand.until(0.15);
    let other = hand.stage.item("c");
    let other = hand.stage.at(&other);
    assert!(other.1 - y > 20.0);
    hand.press(other, [0.2, 0.25]);
    let mut stage = hand.stage;
    stage.rest();
    assert_eq!(here(&mut stage), "c");
}

#[test]
fn who_goes_on_clicking_goes_on_into_folders() {
    let mut stage = Stage::new(&["1/2/3/4/5/"]);
    stage.app().settings.single_click = true;
    let folder = stage.item("1");
    let at = stage.at(&folder);
    let mut hand = Hand { stage, now: 0.0 };
    for (count, wanted) in ["1", "1", "2", "2", "3"].iter().enumerate() {
        let down = count as f64 * 0.3;
        hand.press(at, [down, down + 0.05]);
        hand.until(down + 0.2);
        assert_eq!(here(&mut hand.stage), *wanted, "after {}", count + 1);
    }
}
