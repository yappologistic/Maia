//! How many clicks open something.

use super::*;

/// Files and folders, and what a program that opens the files was given, a line for each time.
/// `None` where a test starts no program.
fn begun(single: bool, only_folders: bool) -> Option<(Stage, std::path::PathBuf)> {
    let mut stage = Stage::new(&["one/a.txt", "one/b.txt", "one/inner/deep.txt"]);
    let out = stage.application("reader", "Reader", "text/plain")?;
    let script = format!("printf '%s\\n' \"$@\" >> '{}'", out.display());
    stage.tool("reader", &script);
    let settings = &mut stage.app().settings;
    (settings.single_click, settings.single_click_folders_only) = (single, only_folders);
    stage.go("one");
    Some((stage, out))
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

#[test]
fn two_clicks_open_a_file_once_whatever_one_click_does() {
    for (single, only_folders) in [(false, false), (false, true), (true, true), (true, false)] {
        let Some((mut stage, out)) = begun(single, only_folders) else {
            return;
        };
        let file = stage.item("a.txt");
        let at = stage.at(&file);
        stage.double_click(at);
        stage.written(&out);
        let all = opened(&mut stage, &out);
        assert_eq!(all, ["a.txt"], "{single} {only_folders}");
    }
}

#[test]
fn one_click_opens_folders_only_where_that_is_chosen() {
    let Some((mut stage, out)) = begun(true, true) else {
        return;
    };
    let file = stage.item("a.txt");
    stage.click(&file);
    assert_eq!(stage.chosen(), ["a.txt"]);
    assert_eq!(opened(&mut stage, &out), Vec::<String>::new());
    let folder = stage.item("inner");
    stage.click(&folder);
    assert_eq!(stage.names(), ["deep.txt"]);
}

#[test]
fn two_clicks_on_a_folder_that_one_opens_leave_alone_what_is_in_it() {
    for only_folders in [true, false] {
        let Some((mut stage, out)) = begun(true, only_folders) else {
            return;
        };
        let folder = stage.item("inner");
        let (x, y) = stage.at(&folder);
        // The folder is there before the second click, as on a quick disk.
        stage.window.pointer_move(x, y);
        stage.window.pointer_down(x, y);
        stage.window.pointer_up(x, y);
        stage.window.frame(0.01);
        stage.soon("the folder", |stage| stage.names() == ["deep.txt"]);
        let file = stage.item("deep.txt");
        assert!((stage.at(&file).1 - y).abs() < 12.0, "it is under the hand");
        stage.window.pointer_down(x, y);
        stage.window.pointer_up(x, y);
        stage.rest();
        assert_eq!(opened(&mut stage, &out), Vec::<String>::new());
    }
}
