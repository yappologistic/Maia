use std::fs;

use maia_testkit::{found, link, needs, stand_in};

use super::*;
use crate::fixture::{Fixture, has_mode, set_mode};
use crate::job::Task;
use crate::undo::Stack;

fn ffmpeg_in(folder: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let tool = found("ffmpeg", Tools::system().tool("ffmpeg").ok())?;
    let tool = tool.args(["-v", "error", "-nostdin"]).args(args);
    Some(tool.within(folder).run().unwrap().or_complaint().unwrap())
}

#[test]
fn what_ffprobe_says_is_understood() {
    let flac = "format.tags.title=\"T\"\nformat.tags.artist=\"A\"\nformat.tags.album_artist=\"AA\"\n\
                format.tags.track=\"3/12\"\nformat.tags.date=\"2020\"\nformat.tags.encoder=\"L\"\n\
                format.tags.genre=\"Cash \\$ \\\\\\\"n\\\" \\`x\\`\"\n";
    let tags = Tags::of(flac);
    let values = Tag::ALL.map(|tag| tags.get(tag).to_owned());
    assert_eq!(
        values,
        ["T", "A", "", "AA", "3/12", "2020", "Cash $ \\\"n\" `x`"]
    );
    assert!(!tags.cover);
    let opus = "streams.stream.0.tags.encoder=\"L\"\nstreams.stream.0.tags.TITLE=\"Say \\\"hi\\\"\"\n\
                streams.stream.0.tags.ALBUMARTIST=\"Band\"\nstreams.stream.0.tags.TRACKNUMBER=\"7\"\n\
                streams.stream.1.disposition.attached_pic=1\n";
    let tags = Tags::of(opus);
    let some = [Tag::Title, Tag::AlbumArtist, Tag::Track].map(|tag| tags.get(tag));
    assert_eq!(some, ["Say \"hi\"", "Band", "7"]);
    assert!(tags.cover);
    for (track, name) in [("3/12", "03"), ("12", "12"), ("A1", "A1"), ("", "")] {
        let mut tags = Tags::default();
        tags.set(Tag::Track, track);
        assert_eq!(tags.track_number(), name);
    }
    for odd in [
        "=",
        "format.tags.title",
        "format.tags.title=\"",
        "format.tags.title=\"\\",
    ] {
        assert!(Tags::of(odd).get(Tag::Title).len() < 2, "{odd}");
    }
}

#[test]
fn only_what_was_typed_and_differs_is_changed() {
    let tags = |title: &str, artist: &str| {
        let mut tags = Tags::default();
        tags.set(Tag::Title, title);
        tags.set(Tag::Artist, artist);
        tags
    };
    let all = [tags("One", "Band"), tags("Two", "Band")];
    assert_eq!(shared(&all, Tag::Title), None);
    assert_eq!(
        (shared(&all, Tag::Artist), shared(&all, Tag::Year)),
        (Some("Band"), Some(""))
    );
    let typed = [
        (Tag::Title, Some("One ".to_owned())),
        (Tag::Artist, Some(" Band".to_owned())),
        (Tag::Genre, None),
    ];
    assert_eq!(changes(&all, &typed), [(Tag::Title, "One".to_owned())]);
    assert_eq!(changes(&all[..1], &typed), []);
}

#[test]
fn a_selection_of_sounds_and_one_picture_can_be_edited() {
    let f = Fixture::new("editable");
    let of = |names: &[&str], tools: &Tools| {
        let found = editable(names.iter().map(Path::new), tools);
        found.map(|(sounds, picture)| (sounds.len(), picture.is_some()))
    };
    let none = Tools::stand_ins(f.root());
    assert_eq!(of(&["/a.MP3"], &none), Err("Editing tags needs ffmpeg"));
    for name in ["ffmpeg", "ffprobe"] {
        stand_in(f.root(), name, "");
    }
    assert_eq!(of(&["/a.MP3", "/b.opus", "/c.jpg"], &none), Ok((2, true)));
    for wrong in [
        &["/a.jpg"][..],
        &["/a.mp3", "/b.jpg", "/c.png"],
        &["/a.mp3", "/b.wav"],
        &[],
    ] {
        assert!(of(wrong, &none).is_err(), "{wrong:?}");
    }
}

#[test]
fn tags_are_written_and_the_sound_stays() {
    let f = Fixture::new("tags");
    let tone = [
        "-f",
        "lavfi",
        "-i",
        "sine=duration=1",
        "-metadata",
        "title=Tone",
        "-metadata",
        "genre=Drone",
    ];
    let names = [
        "tone.mp3",
        "tone 50%d.flac",
        "tone.m4a",
        "tone.opus",
        "tone.ogg",
    ];
    for name in names {
        let mut args = tone.to_vec();
        args.push(name);
        if ffmpeg_in(f.root(), &args).is_none() {
            return;
        }
    }
    let art = [
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=80x80",
        "-frames:v",
        "1",
        "-update",
        "1",
        "art 50%d.png",
    ];
    ffmpeg_in(f.root(), &art);
    let tools = Tools::system();
    let tags = |name: &str| read(&f.path(name), &tools, &Cancel::new()).unwrap();
    let sound = |name: &str| {
        let path = f.path(name);
        ffmpeg_in(
            f.root(),
            &[
                "-i",
                path.to_str().unwrap(),
                "-map",
                "0:a",
                "-f",
                "md5",
                "-",
            ],
        )
        .unwrap()
    };
    let before = names.map(|name| (fs::read(f.path(name)).unwrap(), sound(name)));
    // Where ffmpeg itself does not keep one kind as it is, this says how.
    let packets = |name: &str| {
        let list = ["-map", "0:a", "-c", "copy", "-f", "framehash", "-"];
        let said = ffmpeg_in(f.root(), &[&["-i", name][..], &list].concat()).unwrap();
        let said = String::from_utf8(said).unwrap();
        let lines = said.lines().filter(|line| !line.starts_with('#'));
        let cut = |line: &str| line.split(',').take(5).collect::<String>();
        lines.map(cut).collect::<Vec<_>>()
    };
    for name in ["tone.ogg", "tone.opus"] {
        ffmpeg_in(f.root(), &["-i", name, "-c", "copy", "-y", "copy.ogg"]);
        assert_eq!(packets("copy.ogg"), packets(name), "{name}");
        fs::remove_file(f.path("copy.ogg")).unwrap();
    }
    set_mode(&f.path(names[0]), 0o600);
    // A link to one of them stays a link.
    fs::rename(f.path(names[1]), f.path("real.flac")).unwrap();
    let is_link = link("real.flac", &f.path(names[1]));
    if !is_link {
        fs::rename(f.path("real.flac"), f.path(names[1])).unwrap();
    }
    let files = names.map(|name| f.path(name)).to_vec();
    let task = |tags: &[(Tag, &str)], cover| {
        let tags = tags
            .iter()
            .map(|&(tag, value)| (tag, value.to_owned()))
            .collect();
        Task::MusicTags {
            files: files.clone(),
            changes: Changes { tags, cover },
        }
    };
    let mut stack = Stack::default();
    let new = [
        (Tag::Title, "Evening $ \"Tone\"\\"),
        (Tag::Track, "4/9"),
        (Tag::Genre, ""),
    ];
    let first = task(&new, Cover::Set(f.path("art 50%d.png")));
    assert_eq!(first.label().doing(), "Changing the tags of 5 files");
    let outcome = f.done(first, &mut stack);
    assert_eq!(outcome.made, <[PathBuf; 0]>::default());
    for (name, (_, before)) in names.iter().zip(&before) {
        let after = tags(name);
        let some = [Tag::Title, Tag::Track, Tag::Genre].map(|tag| after.get(tag));
        assert_eq!(some, ["Evening $ \"Tone\"\\", "4/9", ""], "{name}");
        assert_eq!(after.cover, holds_cover(Path::new(name)), "{name}");
        assert_eq!(&sound(name), before, "{name}: the sound itself");
    }
    assert_eq!(f.path(names[1]).is_symlink(), is_link);
    assert!(has_mode(&f.path(names[0]), 0o600));
    f.done(task(&[], Cover::Remove), &mut stack);
    assert!(
        names
            .iter()
            .all(|name| !tags(name).cover && tags(name).get(Tag::Track) == "4/9")
    );
    f.undo(&mut stack);
    f.undo(&mut stack);
    for (name, (bytes, _)) in names.iter().zip(&before) {
        assert!(
            fs::read(f.path(name)).unwrap() == *bytes,
            "{name}: as it was"
        );
    }
    let all = read_for_names(
        &[f.path(names[0]), f.path("art 50%d.png")],
        &tools,
        &Cancel::new(),
    );
    assert_eq!(
        all[0].as_ref().map(|tags| tags.get(Tag::Title)),
        Some("Tone")
    );
    assert_eq!(all[1], None);
}

#[test]
fn a_file_that_is_no_sound_stays_as_it_is() {
    if !needs(&["ffmpeg"]) {
        return;
    }
    let f = Fixture::new("untaggable");
    f.write("fake.mp3", "ID3 not really");
    f.write("clip.avi", "x");
    let before = f.tree();
    let files = vec![f.path("fake.mp3"), f.path("clip.avi"), f.path("gone.mp3")];
    let changes = Changes {
        tags: vec![(Tag::Title, "x".to_owned())],
        cover: Cover::Keep,
    };
    let outcome = f.run(Task::MusicTags { files, changes });
    assert_eq!((outcome.problems.len(), outcome.record), (3, None));
    assert_eq!((f.tree(), f.trash.list().len()), (before, 0));
}
