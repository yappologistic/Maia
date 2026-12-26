use std::fs;

use maia_base::the_bin;
use maia_config::Command;

use crate::tests::Stage;

/// Reads the tags of a file from the file beside it, as `ffprobe` prints them.
const PROBE: &str = r#"for last; do :; done
last="${last#file:}"
cat "$last""#;

/// Writes the tags it is given to the new file. Of the sound in a file it says always the same.
const FFMPEG: &str = r#"for last; do :; done
[ "$last" = - ] && exit
last="${last#file:}"
while [ $# -gt 0 ]; do
  if [ "$1" = "-metadata" ]; then
    echo "format.tags.${2%%=*}=\"${2#*=}\""
  fi
  shift
done > "$last""#;

fn stage() -> Option<Stage> {
    let mut stage = Stage::new(&["note.txt"]);
    if !stage.lend(&["cat"]) {
        return None;
    }
    stage.tool("ffprobe", PROBE);
    stage.tool("ffmpeg", FFMPEG);
    let tags = |title: &str| {
        format!("format.tags.title=\"{title}\"\nformat.tags.artist=\"The Example\"\n")
    };
    fs::write(stage.path("one.flac"), tags("First")).unwrap();
    fs::write(stage.path("two.flac"), tags("Second")).unwrap();
    fs::write(stage.path("cover.jpg"), "picture").unwrap();
    stage.run(Command::Refresh);
    Some(stage)
}

#[test]
fn only_music_has_tags() {
    let Some(mut stage) = stage() else { return };
    stage.select(&["note.txt"]);
    stage.run(Command::EditTags);
    assert!(stage.shows("MP3, FLAC, M4A, Ogg or Opus"));
}

#[test]
fn what_several_files_share_is_shown_and_the_rest_is_left_alone() {
    let Some(mut stage) = stage() else { return };
    stage.select(&["one.flac", "two.flac"]);
    stage.run(Command::EditTags);
    assert!(stage.shows("2 files"));
    assert!(stage.shows("The Example"));
    assert!(!stage.shows("First") && !stage.shows("Second"));
    // Nothing is written while nothing was changed.
    stage.press("enter");
    assert!(stage.shows("Music Tags"));
    stage.click("music/6");
    stage.write("Folk");
    stage.press("enter");
    assert!(stage.shows("Saved the tags of 2 items"));
    for name in ["one.flac", "two.flac"] {
        let now = fs::read_to_string(stage.path(name)).unwrap();
        assert!(now.contains("genre=\"Folk\""), "{now}");
        assert!(!now.contains("title"), "{now}");
    }
    stage.run(Command::Undo);
    let now = fs::read_to_string(stage.path("one.flac")).unwrap();
    assert!(now.contains("First"), "{now}");
}

#[test]
fn a_picture_chosen_with_them_becomes_their_cover() {
    let Some(mut stage) = stage() else { return };
    stage.select(&["one.flac", "cover.jpg"]);
    stage.run(Command::EditTags);
    assert!(stage.shows("Use cover.jpg") && stage.shows("First"));
    assert!(stage.shows(concat!("The files as they were go to ", the_bin!())));
    stage.click("music/cover/0");
    assert!(!stage.shows(concat!("The files as they were go to ", the_bin!())));
}
