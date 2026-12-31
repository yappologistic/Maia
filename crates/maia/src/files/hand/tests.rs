use std::fs;
use std::path::PathBuf;

use maia_base::can;
use maia_config::Command;

use crate::tests::Stage;

/// A photo with a place in it, as a camera writes one.
fn photo() -> Vec<u8> {
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
    // One entry: the maker of the camera, five bytes long and thus kept after the table.
    exif.extend(b"\x0f\x01\x02\0\x06\0\0\0\x1a\0\0\0\0\0\0\0Acme1\0");
    let long = u16::try_from(exif.len() + 2).unwrap().to_be_bytes();
    let mut bytes = b"\xff\xd8\xff\xe1".to_vec();
    bytes.extend(long);
    bytes.extend(exif);
    bytes.extend(b"\xff\xda\0\x02\x01\xff\xd9");
    bytes
}

/// A program for mails that writes what it is given.
fn mailer(stage: &Stage) -> Option<PathBuf> {
    stage.application("kmail", "Post", "x-scheme-handler/mailto")
}

#[test]
fn files_are_mailed_where_a_mail_can_be_opened_with_them() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.select(&["a.txt"]);
    assert_eq!(stage.app().can(Command::Email), can::MAIL_FILES);
}

#[test]
fn files_go_into_a_new_mail_and_folders_do_not() {
    let mut stage = Stage::new(&["a.txt", "folder/"]);
    let Some(out) = mailer(&stage) else { return };
    stage.select(&["folder"]);
    stage.run(Command::Email);
    assert!(stage.shows("Choose files to send first"));
    stage.select(&["a.txt", "folder"]);
    stage.run(Command::Email);
    let given = stage.written(&out);
    assert!(given.contains("/home/a.txt"), "{given}");
    assert!(!given.contains("folder"), "{given}");
    assert!(stage.shows("Opening a new mail"));
}

#[test]
fn photos_are_sent_without_their_place_when_that_is_wanted() {
    let mut stage = Stage::new(&["a.txt"]);
    fs::write(stage.path("photo.jpg"), photo()).unwrap();
    let passing = stage.folder.path().join("run");
    fs::create_dir(&passing).unwrap();
    stage.app().engines.around.folders.runtime = Some(passing.clone());
    let Some(out) = mailer(&stage) else { return };
    stage.run(Command::Refresh);
    stage.run(Command::ToggleSharePlace);
    assert!(stage.app().settings.share_without_place);
    stage.select(&["photo.jpg"]);
    stage.run(Command::Email);
    let given = stage.written(&out);
    let (_, rest) = given.split_once(passing.to_str().unwrap()).expect(&given);
    let (below, _) = rest.split_once("photo.jpg").unwrap();
    let sent = fs::read(format!("{}{below}photo.jpg", passing.display())).unwrap();
    let has_maker = |bytes: &[u8]| bytes.windows(4).any(|four| four == b"Acme");
    assert!(!has_maker(&sent));
    assert!(has_maker(&fs::read(stage.path("photo.jpg")).unwrap()));
    stage.run(Command::ToggleSharePlace);
    assert!(!stage.app().settings.share_without_place);
}

#[test]
fn the_editor_opens_what_is_chosen_at_the_line_that_was_found() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.select(&["a.txt"]);
    stage.run(Command::OpenInEditor);
    assert!(
        stage.shows("Couldn't open a.txt"),
        "{:?}",
        stage.app().notices.all()
    );
    let (_, out) = stage.noting("code");
    stage.app().settings.editor = "code".to_owned();
    let file = stage.path("a.txt");
    stage.app().note_line(file.clone(), 7);
    stage.run(Command::OpenInEditor);
    let given = stage.written(&out);
    assert!(given.contains(&format!("{}:7", file.display())), "{given}");
}

#[test]
fn only_one_picture_becomes_the_wallpaper() {
    let mut stage = Stage::new(&["a.txt", "one.png", "two.png"]);
    for chosen in [&["a.txt"][..], &["one.png", "two.png"]] {
        stage.select(chosen);
        stage.run(Command::SetWallpaper);
        assert!(stage.shows("Choose one picture first"));
    }
}

#[test]
fn a_wallpaper_is_set_by_what_the_desktop_has_for_it() {
    let mut stage = Stage::new(&["one.png"]);
    // swaybg is told of the picture on desktops that have nothing of their own.
    let out = stage.application("feh", "Feh", "image/png");
    stage.select(&["one.png"]);
    stage.run(Command::SetWallpaper);
    if !stage.shows("The wallpaper is set") {
        assert!(out.is_none_or(|out| !out.exists()));
        assert_ne!(stage.app().notices.all(), []);
    }
}
