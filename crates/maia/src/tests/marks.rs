//! Names with marks in them that are not seen and turn the text round, by which a program can read
//! as if it were a picture. Every place that shows a name writes them out.

use maia_base::text::turns;
use maia_config::Command;

use super::Stage;

const FILE: &str = "photo\u{202e}gpj.exe";
const FOLDER: &str = "plans\u{2066}exe";
const SHOWN: &str = "photo<U+202E>gpj.exe";

fn stage() -> Stage {
    let within = [
        FILE.to_owned(),
        "other.txt".to_owned(),
        format!("deep\u{200f}er/{FILE}"),
    ];
    let files = within.map(|name| format!("{FOLDER}/{name}"));
    let files = files.each_ref().map(String::as_str);
    let mut stage = Stage::prepared((1000.0, 700.0), &files, |above| {
        // What is in a file is shown as it is.
        for file in files {
            std::fs::write(above.join("home").join(file), "words").unwrap();
        }
    });
    stage.app().settings.show_ext = true;
    stage.go(FOLDER);
    stage
}

/// The texts on screen, and those that come up under the pointer, that have such a mark. What is
/// typed over is the name as it is.
fn turned(stage: &Stage) -> Vec<String> {
    let elements = stage.window.elements();
    let read = elements.iter().filter(|el| el.role != "textbox");
    let texts = read.flat_map(|el| el.text.iter().chain(&el.help));
    texts.filter(|text| text.contains(turns)).cloned().collect()
}

#[test]
fn every_view_writes_out_what_turns_a_name_round() {
    let mut stage = stage();
    for view in [
        Command::ViewDetails,
        Command::ViewTree,
        Command::ViewList,
        Command::ViewMedium,
        Command::ViewLarge,
        Command::ViewStack,
        Command::ViewColumns,
    ] {
        stage.run(view);
        stage.select(&[FILE]);
        stage.rest();
        assert!(stage.shows(SHOWN), "{view:?}");
        assert_eq!(turned(&stage), [""; 0], "{view:?}");
    }
}

#[test]
fn every_dialog_and_list_writes_out_what_turns_a_name_round() {
    let mut found = Vec::new();
    for command in [
        Command::DeletePermanent,
        Command::OpenWith,
        Command::Properties,
        Command::CompressLocked,
        Command::BatchRename,
        Command::AddToShelf,
        Command::ToggleInspector,
        Command::Timeline,
        Command::ViewCalendar,
        Command::SpaceUsed,
        Command::QuickOpen,
        Command::FindDuplicates,
        Command::PreviousVersions,
        Command::WhatsUsing,
        Command::TidyFolder,
        Command::TabSearch,
        Command::Jump,
        Command::GoTo,
        Command::NewSmart,
        Command::ContextMenu,
        Command::Duplicate,
        Command::Trash,
    ] {
        let mut stage = stage();
        stage.select(&[FILE]);
        stage.run(command);
        stage.pause();
        found.extend(turned(&stage).into_iter().map(|text| (command, text)));
    }
    assert_eq!(found, []);
}

#[test]
fn a_name_that_is_not_changed_stays_what_it_is() {
    let mut stage = stage();
    stage.select(&[FILE]);
    let there = format!("{FOLDER}/{FILE}");
    stage.run(Command::Rename);
    stage.press("enter");
    assert!(stage.is(&there));
    stage.select(&[FILE]);
    stage.run(Command::CopyName);
    assert_eq!(stage.copied(), FILE);
    stage.run(Command::CopyPathRaw);
    assert_eq!(stage.copied(), stage.path(&there).to_string_lossy());
    // One that is changed keeps the rest of it.
    stage.run(Command::Rename);
    stage.press("home");
    stage.write("my ");
    stage.press("enter");
    let new = format!("my {FILE}");
    stage.comes_to("the new name", |stage| stage.names().contains(&new));
}

#[test]
fn a_name_from_right_to_left_is_shown_as_it_is() {
    let names = ["حساب.txt", "חשבון 2024.pdf"];
    let mut stage = Stage::new(&names);
    stage.app().settings.show_ext = true;
    stage.rest();
    for name in names {
        assert!(stage.shows(name), "{name}");
    }
}

#[test]
fn a_field_takes_out_what_is_not_seen_in_a_name() {
    let mut stage = stage();
    stage.select(&["other.txt"]);
    stage.run(Command::Rename);
    let takes_out = "Take out U+202E";
    assert!(!stage.labels("button").iter().any(|it| it == takes_out));
    stage.press("escape");
    stage.select(&[FILE]);
    stage.run(Command::Rename);
    let button = stage.called("button", takes_out);
    stage.click(&button);
    // The field stays, and the name is not given before it is taken.
    let typed = stage.app().underway.rename.as_ref().unwrap();
    assert_eq!(typed.edit.text, "photogpj.exe");
    assert!(!stage.labels("button").iter().any(|it| it == takes_out));
    stage.press("enter");
    stage.comes_to("the new name", |stage| {
        stage.names().iter().any(|name| name == "photogpj.exe")
    });
}
