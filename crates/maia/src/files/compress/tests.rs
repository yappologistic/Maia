use maia_config::Command;

use super::*;
use crate::tests::Stage;

fn stage() -> Option<Stage> {
    let stage = Stage::new(&["photo.png", "notes.txt", "letters/a.txt"]);
    stage.lend(&["bsdtar", "7z"]).then_some(stage)
}

#[test]
fn an_archive_is_made_as_the_dialog_says() {
    let Some(mut stage) = stage() else { return };
    let photo = stage.path("photo.png");
    stage.app().tab_mut().choose_path(&photo);
    for (command, made) in [
        (Command::CompressZip, "photo.zip"),
        (Command::CompressTarGz, "photo.tar.gz"),
        (Command::CompressTarXz, "photo.tar.xz"),
        (Command::Compress7z, "photo.7z"),
    ] {
        stage.app().tab_mut().choose_path(&photo);
        stage.run(command);
        assert!(stage.shows("Compress “photo.png”"));
        stage.press("enter");
        stage.rest();
        assert!(stage.is(made), "{made}");
        assert!(stage.shows(&format!("Made {made}")));
    }
    stage.run(Command::Undo);
    assert!(!stage.is("photo.7z") && stage.is("photo.png"));
}

#[test]
fn each_kind_says_what_it_is_good_for() {
    let Some(mut stage) = stage() else { return };
    stage.run(Command::SelectAll);
    stage.run(Command::CompressZip);
    let says = |key: &str, words: &str| {
        let all = stage.window.elements();
        let one = all.iter().find(|el| el.key.as_deref() == Some(key));
        let help = one.and_then(|el| el.help.clone()).unwrap_or_default();
        assert!(help.contains(words), "{key} says {help:?}");
    };
    says("compress/format/2", "Smaller and slower");
    says("compress/level/2", "for the smallest archive");
}

#[test]
fn the_name_and_the_format_follow_each_other() {
    let Some(mut stage) = stage() else { return };
    stage.run(Command::SelectAll);
    stage.run(Command::CompressZip);
    // The name is chosen up to its ending, so typing replaces only that.
    stage.write("all");
    assert_eq!(
        stage.app().dialog_as::<Compress>().unwrap().name.text,
        "all.zip"
    );
    stage.click("compress/format/1");
    let open = stage.app().dialog_as::<Compress>().unwrap();
    assert_eq!(open.name.text, "all.tar.gz");
    open.name.text = "all.7z".into();
    open.named();
    assert_eq!(open.format, Format::Seven);
    stage.click("compress/level/2");
    stage.click("compress/yes");
    assert!(stage.is("all.7z"));
    assert_eq!(stage.app().files.level, Level::Smallest);
}

#[test]
fn a_name_that_is_taken_is_said_and_not_written_over() {
    let Some(mut stage) = stage() else { return };
    std::fs::write(stage.path("mine.zip"), "mine").unwrap();
    let photo = stage.path("photo.png");
    stage.app().tab_mut().choose_path(&photo);
    stage.run(Command::CompressZip);
    stage.write("mine");
    assert!(stage.shows("It will be called “mine (1).zip”."));
    stage.press("enter");
    stage.rest();
    assert_eq!(std::fs::read(stage.path("mine.zip")).unwrap(), b"mine");
    assert!(stage.is("mine (1).zip"));
}

#[expect(
    clippy::disallowed_methods,
    reason = "another program says whether it opens"
)]
#[test]
fn passwords_have_to_agree() {
    let Some(mut stage) = stage() else { return };
    let notes = stage.path("notes.txt");
    stage.app().tab_mut().choose_path(&notes);
    stage.run(Command::CompressLocked);
    stage.write("one");
    stage.press("enter");
    assert!(!stage.is("notes.zip"), "the second is still to be typed");
    stage.write("two");
    assert!(stage.shows("The two passwords are not the same."));
    stage.press("enter");
    assert!(!stage.is("notes.zip"));
    for _ in 0..3 {
        stage.press("backspace");
    }
    stage.write("one");
    stage.press("enter");
    stage.rest();
    assert!(stage.is("notes.zip"));
    let look = std::process::Command::new("7z")
        .args(["t", "-pnot-it"])
        .arg(stage.path("notes.zip"))
        .output()
        .unwrap();
    assert!(!look.status.success(), "it opens with any password");
}

#[test]
fn a_tar_has_no_password_and_the_dialog_says_so() {
    let Some(mut stage) = stage() else { return };
    let notes = stage.path("notes.txt");
    stage.app().tab_mut().choose_path(&notes);
    stage.run(Command::CompressTarGz);
    assert!(stage.shows("Only Zip and 7-Zip archives can have one."));
}
