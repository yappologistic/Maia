use std::fs;

use maia_config::Command;

use crate::tests::Stage;

/// Takes a picture and makes one, as ImageMagick does.
const MAGICK: &str = "cat > /dev/null\necho made";
/// How a JPEG starts.
const JPEG: &[u8] = b"\xff\xd8\xff\xe0";

#[test]
fn what_files_cannot_become_is_said() {
    let mut stage = Stage::new(&["a.jpg", "b.jpg", "one.pdf", "song.mp3", "folder/"]);
    let mut says = |chosen: &[&str], command, words: &str| {
        stage.select(chosen);
        stage.run(command);
        assert!(stage.shows(words), "{chosen:?} did not say {words}");
        assert!(stage.app().jobs.running.is_empty());
    };
    says(
        &["folder"],
        Command::ConvertPng,
        "Choose the files to convert first",
    );
    says(
        &["a.jpg", "one.pdf"],
        Command::ConvertPng,
        "Choose files of one kind",
    );
    says(
        &["song.mp3"],
        Command::ConvertPng,
        "These files cannot become that",
    );
    says(&["one.pdf"], Command::MergePdfs, "Choose two PDFs or more");
    says(
        &["a.jpg"],
        Command::ConvertPng,
        "Converting pictures needs ImageMagick",
    );
    says(&["song.mp3"], Command::ConvertFlac, "needs ffmpeg");
}

#[test]
fn each_command_makes_the_kind_it_is_called_by() {
    let mut stage = Stage::new(&["a.jpg"]);
    if !stage.lend(&["cat"]) {
        return;
    }
    stage.tool("magick", MAGICK);
    fs::write(stage.path("a.jpg"), JPEG).unwrap();
    for (command, ending) in [(Command::ConvertPng, "png"), (Command::ConvertWebp, "webp")] {
        stage.select(&["a.jpg"]);
        stage.run(command);
        stage.rest();
        let made = stage.path(&format!("a.{ending}"));
        assert!(made.is_file(), "{ending}: {:?}", stage.app().notices.all());
        assert_eq!(fs::read(stage.path("a.jpg")).unwrap(), JPEG);
        stage.run(Command::Undo);
        assert!(!made.exists());
    }
    stage.select(&["a.jpg"]);
    stage.run(Command::ConvertJpg);
    assert!(stage.shows("They are that already"));
}

#[test]
fn sound_video_and_pdfs_go_to_their_own_programs() {
    let mut stage = Stage::new(&["one.pdf", "two.pdf", "song.wav", "film.mkv"]);
    if !stage.lend(&["cat", "touch"]) {
        return;
    }
    // Each writes down what it was asked for and fails, so that nothing else comes of it.
    let out = stage.folder.path().join("asked");
    for tool in ["ffmpeg", "pdfunite", "pdfseparate"] {
        stage.tool(
            tool,
            &format!("echo {tool} \"$@\" >> '{}'\nexit 1", out.display()),
        );
    }
    for (chosen, command, wanted) in [
        ("song.wav", Command::ConvertMp3, "mp3"),
        ("song.wav", Command::ConvertOpus, "opus"),
        ("song.wav", Command::ConvertFlac, "flac"),
        ("film.mkv", Command::ConvertMp4, "mp4"),
        ("film.mkv", Command::ConvertWebm, "webm"),
        ("film.mkv", Command::ConvertSoundMp3, "mp3"),
        ("one.pdf", Command::SplitPdf, "pdfseparate"),
    ] {
        drop(fs::remove_file(&out));
        stage.select(&[chosen]);
        stage.run(command);
        stage.rest();
        let asked = fs::read_to_string(&out).unwrap_or_default();
        assert!(asked.contains(wanted), "{command:?}: {asked}");
        stage.app().notices = crate::notice::Notices::default();
    }
    // The folder of thumbnails is listed as well where a dot hides nothing.
    let mut left = stage.names();
    left.retain(|name| name != ".cache");
    let there = ["film.mkv", "one.pdf", "song.wav", "two.pdf"];
    assert_eq!(left, there, "nothing else is left");
}

#[test]
fn one_pdf_of_several_is_given_a_name() {
    let mut stage = Stage::new(&["one.pdf", "two.pdf"]);
    if !stage.lend(&["cat"]) {
        return;
    }
    stage.tool(
        "pdfunite",
        "for last; do :; done\ncat \"$1\" \"$2\" > \"$last\"",
    );
    stage.select(&["one.pdf", "two.pdf"]);
    stage.run(Command::MergePdfs);
    assert!(stage.shows("Name of the merged PDF"));
    stage.write("both/of them");
    stage.press("enter");
    assert!(stage.shows("Type a name for the PDF"));
    stage.press("ctrl a");
    stage.write("both");
    stage.press("enter");
    let made = fs::read(stage.path("both.pdf"));
    assert_eq!(made.unwrap(), b"one.pdftwo.pdf");
    stage.run(Command::Undo);
    assert!(!stage.is("both.pdf") && stage.is("one.pdf"));
}

#[test]
fn pictures_become_the_pages_of_one_pdf() {
    let mut stage = Stage::new(&["a.jpg", "b.jpg"]);
    stage.tool("magick", "exit 1");
    stage.select(&["a.jpg", "b.jpg"]);
    stage.run(Command::ConvertPdf);
    assert!(stage.shows("Name of the PDF"));
    stage.click("name/no");
    assert_eq!(stage.names(), ["a.jpg", "b.jpg"]);
}
