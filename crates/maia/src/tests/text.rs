//! Previews of text, and what one can do in them.

use maia_config::Command;

use super::Stage;

/// A window with the preview of a file `name` that has this text.
fn preview(name: &str, text: &str) -> Stage {
    let mut stage = Stage::new(&[]);
    std::fs::write(stage.path(name), text).unwrap();
    stage.run(Command::Refresh);
    stage.choose(name);
    stage.press("space");
    stage
}

/// Runs a command that turns something on or off, and gives what it is now.
fn turned(stage: &mut Stage, command: Command) -> Option<bool> {
    assert!(stage.app().can(command), "{command:?}");
    stage.run(command);
    stage.app().is_on(command)
}

#[test]
fn numbers_of_lines_come_and_go() {
    let mut stage = preview("a.rs", "fn main() {}\n// here\n");
    let numbers = |stage: &Stage| {
        let is = |number: &str| {
            let elements = stage.window.elements();
            elements.iter().any(|el| el.text.as_deref() == Some(number))
        };
        is("1") && is("2")
    };
    let before = stage.app().is_on(Command::InspectorLineNumbers);
    let seen = numbers(&stage);
    let after = turned(&mut stage, Command::InspectorLineNumbers);
    assert_ne!(before, after);
    assert_eq!((Some(seen), Some(numbers(&stage))), (before, after));
}

#[test]
fn a_long_line_is_wrapped_when_that_is_wanted() {
    let mut stage = preview("a.rs", &format!("// {}\n", "word ".repeat(80)));
    let rows = |stage: &Stage| {
        let elements = stage.window.elements();
        let has = |text: &String| text.contains("word word");
        elements
            .iter()
            .filter(|el| el.text.as_ref().is_some_and(has))
            .count()
    };
    let one = rows(&stage);
    assert_eq!(turned(&mut stage, Command::InspectorWrap), Some(true));
    assert!(rows(&stage) > one, "{one} before");
}

#[test]
fn a_document_shows_its_source() {
    let mut stage = preview("a.md", "# Lamp\n\nIt is *warm*.\n");
    assert!(!stage.shows("# Lamp") && stage.shows("Lamp"));
    assert_eq!(turned(&mut stage, Command::InspectorSource), Some(true));
    assert!(stage.shows("# Lamp") && stage.shows("*warm*"));
    assert_eq!(turned(&mut stage, Command::InspectorSource), Some(false));
}

#[test]
fn a_log_is_followed_to_its_end() {
    let lines = |range: std::ops::Range<u32>| -> String {
        let all: Vec<String> = range.map(|at| format!("INFO line number {at}\n")).collect();
        all.concat()
    };
    let mut stage = preview("a.log", &lines(0..300));
    if stage.app().is_on(Command::InspectorFollow) == Some(true) {
        stage.run(Command::InspectorFollow);
    }
    assert_eq!(turned(&mut stage, Command::InspectorFollow), Some(true));
    assert!(stage.shows("number 299"));
    std::fs::write(stage.path("a.log"), lines(0..600)).unwrap();
    stage.wait_until(|stage| {
        stage.run(Command::Refresh);
        stage.shows("number 599")
    });
}

#[test]
fn words_are_looked_for_from_the_keyboard() {
    let mut stage = preview("a.txt", "one lamp\ntwo lamps\nthree\n");
    stage.run(Command::FindInPreview);
    stage.write("lamp");
    assert!(stage.shows("1 of 2"));
    stage.press("enter");
    assert!(stage.shows("2 of 2"));
    stage.press("escape");
    assert!(!stage.shows("2 of 2"));
}

#[test]
fn who_wrote_each_line_is_shown_beside_it() {
    let mut stage = Stage::new(&["lamp/a.rs"]);
    if !stage.lend(&["git"]) {
        return;
    }
    let folder = stage.path("lamp");
    let git = |args: &[&str]| {
        let mut git = maia_base::tool::Tools::system().tool("git").unwrap();
        git = git.arg("-C").arg(&folder);
        for arg in args {
            git = git.arg(arg);
        }
        git.run().unwrap()
    };
    git(&["init", "-q"]);
    git(&["add", "a.rs"]);
    git(&[
        "-c",
        "user.name=Ada",
        "-c",
        "user.email=ada@example.org",
        "commit",
        "-q",
        "-m",
        "Light",
    ]);
    stage.window.update(|app, _| {
        let id = app.panels.active();
        let there = app.tab().path.join("lamp");
        app.go(id, crate::tab::Moment::new(there));
    });
    stage.rest();
    stage.choose("lamp/a.rs");
    stage.press("space");
    stage.wait_until(|stage| stage.app().can(Command::InspectorBlame));
    let told = |stage: &Stage| {
        let labels = stage.labels("button");
        labels.iter().any(|label| label.starts_with("Light\nAda, "))
    };
    assert!(!told(&stage));
    stage.run(Command::InspectorBlame);
    stage.wait_until(|stage| told(stage));
}

#[test]
fn values_open_and_close() {
    let mut stage = preview(
        "a.json",
        r#"{"rooms": {"hall": {"lamps": 2}}, "name": "x"}"#,
    );
    assert!(stage.shows("rooms") && stage.shows("name"));
    assert_eq!(turned(&mut stage, Command::InspectorSource), Some(true));
    assert!(stage.shows("{\"rooms\": {\"hall\""));
}

#[test]
fn a_table_has_columns_and_bytes_have_numbers() {
    let mut stage = preview("a.csv", "name,watt\nhall,40\nkitchen,60\n");
    assert!(stage.shows("watt") && stage.shows("kitchen"));
    let made = [0_u8, 1, 0xde, 0xad].repeat(20);
    std::fs::write(stage.path("b.bin"), made).unwrap();
    stage.run(Command::Refresh);
    stage.choose("b.bin");
    stage.wait_until(|stage| stage.shows("000010"));
}

#[test]
fn the_wheel_with_ctrl_sizes_text_code_and_tables() {
    // How high the drawn words are.
    let high = |stage: &Stage, words: &str| {
        let all = stage.window.elements();
        let mut found = all.iter().filter(|el| {
            let text = el.text.as_ref().is_some_and(|text| text.contains(words));
            !el.exiting && text && el.path.contains("inspector")
        });
        found.next_back().map(|el| el.rect[3]).unwrap()
    };
    for (name, text) in [
        ("a.txt", "a lamp\n"),
        ("a.rs", "let lamp = 1;\n"),
        ("a.csv", "name,lamp\n1,2\n"),
        ("a.json", "{\"lamp\": 1}"),
    ] {
        let mut stage = preview(name, text);
        let at = stage.at("inspector/2");
        let before = high(&stage, "lamp");
        stage.wheel(at, 0.4, "ctrl");
        assert_eq!(stage.app().inspect.options.step(), 0, "less than a notch");
        stage.wheel(at, 6.6, "ctrl");
        assert_eq!(stage.app().inspect.options.step(), 7, "{name}");
        let after = high(&stage, "lamp");
        assert!(after > before * 1.2, "{name}: {before} to {after}");
        stage.wheel(at, -8.0, "ctrl");
        assert_eq!(stage.app().inspect.options.step(), -1, "{name}");
    }
    let mut stage = preview("a.bin", &"\0\u{1}lamp".repeat(400));
    let bytes = stage.called("document", "Bytes");
    let at = stage.at(&bytes);
    stage.wheel(at, 2.0, "ctrl");
    assert_eq!(stage.app().inspect.options.step(), 2, "bytes too");
}

#[test]
fn ctrl_f_looks_in_the_text() {
    let mut stage = preview("a.txt", &"a lamp\n".repeat(300));
    stage.click("inspector/2");
    stage.press("ctrl f");
    stage.write("lamp");
    assert!(stage.shows("1 of 300"));
}

#[test]
fn text_is_chosen_and_copied_with_the_keys_for_it() {
    let mut stage = preview("a.txt", "one\ntwo\n");
    stage.click("inspector/2");
    stage.press("ctrl a");
    stage.press("ctrl c");
    assert!(stage.shows("Copied"));
}

#[test]
fn a_tree_is_one_stop_of_the_keyboard() {
    let mut stage = preview("a.json", r#"{"one": {"two": 2}, "three": 3}"#);
    let elements = stage.window.elements();
    let tree = elements.iter().find(|el| el.role == "tree").unwrap();
    let tree = tree.key.clone().unwrap();
    assert!(stage.shows("3 rows") || stage.shows("2 rows"));
    stage.window.update(|_, tx| tx.focus(&tree, true));
    stage.rest();
    stage.press("down");
    assert!(!stage.shows("3 rows") && !stage.shows("2 rows"));
    stage.press("end");
    stage.press("ctrl c");
    assert!(stage.copied().contains('3'));
}

#[test]
fn a_small_window_gives_a_preview_all_its_room() {
    let mut stage = Stage::sized((420.0, 320.0), &["a.txt"]);
    stage.choose("a.txt");
    stage.run(Command::ToggleInspector);
    stage.sees("a.txt");
    assert_eq!(stage.count("row/"), 0);
    let (_, high) = {
        let elements = stage.window.elements();
        let body = |el: &&rune::runtime::ElementInfo| {
            el.key.as_deref().is_some_and(|key| key.ends_with("/body"))
        };
        let rect = elements.iter().find(body).unwrap().rect;
        (rect[2], rect[3])
    };
    assert!(high > 120.0, "{high}");
    stage.run(Command::ToggleInspector);
    assert_eq!(stage.names(), ["a.txt"]);
}
