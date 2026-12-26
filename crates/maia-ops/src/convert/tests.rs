use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use maia_base::work::Cancel;

use super::*;
use crate::ffmpeg;
use crate::fixture::{Fixture, over, until};
use crate::job::{Outcome, Task, name_of};
use crate::undo::Stack;

fn tool(name: &str, f: &Fixture, args: &[&str]) -> Option<String> {
    let tool = Tools::system().tool(name).ok()?.args(args);
    let tool = tool.within(f.root()).timeout(Duration::from_secs(300));
    let answer = tool.run().unwrap();
    Some(String::from_utf8(answer.or_complaint().unwrap()).unwrap())
}

fn magick(f: &Fixture, args: &[&str]) -> Option<String> {
    tool(magick::command(&Tools::system())?, f, args)
}

fn ffmpeg(f: &Fixture, args: &[&str]) -> Option<String> {
    tool("ffmpeg", f, &[&["-v", "error", "-nostdin"], args].concat())
}

fn task(f: &Fixture, names: &[&str], to: Target) -> Task {
    Task::Convert(Conversion {
        sources: names.iter().map(|name| f.path(name)).collect(),
        to,
        name: None,
    })
}

/// What was made, by its name.
fn made(outcome: &Outcome) -> Vec<String> {
    outcome.made.iter().map(name_of).collect()
}

/// Codec, kind and whether it is a cover, of each stream.
fn streams(f: &Fixture, name: &str) -> Vec<String> {
    let entries = "stream=codec_name,codec_type:stream_disposition=attached_pic";
    let args = [
        "-v",
        "error",
        "-show_entries",
        entries,
        "-of",
        "csv=p=0",
        name,
    ];
    let said = tool("ffprobe", f, &args).unwrap();
    said.lines().map(str::to_owned).collect()
}

#[test]
fn files_of_one_kind_can_become_what_there_are_programs_for() {
    use Target::*;
    let f = Fixture::new("offered");
    let all = Tools::stand_ins(f.root());
    let of = |names: &[&str]| {
        let paths: Vec<PathBuf> = names
            .iter()
            .map(|name| Path::new("/x").join(name))
            .collect();
        offered(&paths, &all)
    };
    let one_of_each = [
        &["a.png"][..],
        &["a.mp3"],
        &["a.mp4"],
        &["a.pdf"],
        &["a.pdf", "b.pdf"],
    ];
    assert!(
        one_of_each.iter().all(|names| of(names).is_empty()),
        "no program is there"
    );
    for name in ["convert", "ffmpeg", "pdfunite", "pdfseparate"] {
        fs::write(f.path(name), "").unwrap();
        fs::set_permissions(f.path(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert_eq!(of(&["a.PNG"]), [Jpg, Webp, PicturePdf]);
    assert_eq!(of(&["a.jpeg", "b.jpg"]), [Png, Webp, PicturePdf]);
    assert_eq!(
        of(&["a.png", "b.jpg", "c.heic"]),
        [Jpg, Png, Webp, PicturePdf]
    );
    assert_eq!(of(&["a.flac"]), [Mp3, Opus]);
    assert_eq!(of(&["a.mp3", "b.wav"]), [Mp3, Opus, Flac]);
    assert_eq!(of(&["a.mkv"]), [Mp4, Webm, SoundOnly]);
    assert_eq!(
        (of(&["a.pdf"]), of(&["a.pdf", "b.pdf"])),
        (vec![Pages], vec![MergedPdf])
    );
    for none in [&["a.mp3", "b.pdf"][..], &["a.txt"], &[".png"], &[]] {
        assert_eq!(of(none), [], "{none:?}");
    }
}

#[test]
fn a_conversion_is_named() {
    let label = |names: &[&str], to: Target| {
        let sources = names
            .iter()
            .map(|name| Path::new("/x").join(name))
            .collect();
        let name = None;
        Conversion { sources, to, name }.label()
    };
    assert_eq!(
        label(&["song.flac"], Target::Mp3).doing(),
        "Converting song.flac to MP3"
    );
    assert_eq!(
        label(&["a.png", "b.png"], Target::Webp).change(),
        "Convert 2 files to WebP"
    );
    assert_eq!(
        label(&["a.pdf", "b.pdf", "c.pdf"], Target::MergedPdf).doing(),
        "Merging 3 PDFs"
    );
    assert_eq!(
        label(&["a.pdf"], Target::Pages).change(),
        "Split a.pdf into pages"
    );
    assert_eq!(
        label(&["a.mkv"], Target::SoundOnly).doing(),
        "Converting a.mkv to sound only"
    );
    assert_eq!(Target::named(" Album ").unwrap(), "Album.pdf");
    assert_eq!(Target::named("Album.PDF").unwrap(), "Album.PDF");
    for wrong in ["", "a/b", ".."] {
        assert!(Target::named(wrong).is_err());
    }
    let f = Fixture::new("named");
    let one = [f.write("photo.png", "")];
    f.write("photo.pdf", "");
    assert_eq!(Target::PicturePdf.name_for(&one), "photo (1).pdf");
    let two = [f.path("photo.png"), f.path("b.png")];
    assert_eq!(Target::PicturePdf.name_for(&two), "Pictures.pdf");
    assert_eq!(Target::MergedPdf.name_for(&two), "Merged.pdf");
}

#[test]
fn pictures_become_others() {
    let f = Fixture::new("pictures");
    let clear = [
        "-size",
        "120x80",
        "xc:none",
        "-fill",
        "red",
        "-draw",
        "rectangle 0,0 59,79",
        "clear.png",
    ];
    if magick(&f, &clear).is_none() {
        eprintln!("ImageMagick is not installed: skipped");
        return;
    }
    let moving = [
        "-size",
        "64x48",
        "xc:red",
        "xc:blue",
        "xc:green",
        "moving.gif",
    ];
    magick(&f, &moving);
    f.write("clear.jpg", "taken");
    let mut stack = Stack::default();
    let outcome = f.done(
        task(&f, &["clear.png", "moving.gif"], Target::Jpg),
        &mut stack,
    );
    assert_eq!(made(&outcome), ["clear (1).jpg", "moving.jpg"]);
    assert_eq!(f.read("clear.jpg"), "taken");
    let colour = |name: &str, x: u32| {
        let at = format!("%[fx:int(255*p{{{x},40}}.r)] %[fx:int(255*p{{{x},40}}.g)]\n");
        let said = magick(&f, &[name, "-format", &at, "info:"]).unwrap();
        let mut parts = said
            .split_whitespace()
            .map(|part| part.parse::<u32>().unwrap());
        (parts.next().unwrap(), parts.next().unwrap())
    };
    let (seen_through, red) = (colour("clear (1).jpg", 100), colour("clear (1).jpg", 20));
    assert!(
        seen_through.0 > 240 && seen_through.1 > 240,
        "white, not black: {seen_through:?}"
    );
    assert!(red.0 > 200 && red.1 < 60, "{red:?}");
    let first = colour("moving.jpg", 10);
    assert!(
        first.0 > 200 && first.1 < 60,
        "the first of the moving ones: {first:?}"
    );
    f.undo(&mut stack);
    assert!(!f.path("moving.jpg").exists());
    let outcome = f.run(task(&f, &["moving.gif", "clear.jpg"], Target::Webp));
    assert_eq!(
        (made(&outcome), outcome.problems.len()),
        (vec!["moving.webp".to_owned()], 1)
    );
    assert!(!f.tree().iter().any(|line| line.contains("maia-part")));
}

#[test]
fn a_heic_goes_through_libheif_when_imagemagick_can_not() {
    let f = Fixture::new("heif");
    if magick(&f, &["-size", "90x60", "xc:red", "decoded.png"]).is_none() {
        return;
    }
    let bin = f.folder("bin");
    let name = magick::command(&Tools::system()).unwrap();
    let real = Tools::system().find(name).unwrap();
    std::os::unix::fs::symlink(real, bin.join(name)).unwrap();
    let decoded = f.path("decoded.png");
    fs::write(f.path("phone.heic"), b"\0\0\0\x18ftypheic\0\0\0\0mif1heic").unwrap();
    let engine = crate::Engine::new(
        f.trash.clone(),
        Tools::stand_ins(&bin),
        maia_base::Wake::none(),
    );
    let run = || {
        engine
            .start(task(&f, &["phone.heic"], Target::Jpg), false)
            .wait()
    };
    assert_eq!(run().problems.len(), 1);
    let script = format!("#!/bin/sh\n/bin/cp '{}' \"$2\"\n", decoded.display());
    fs::write(bin.join("heif-dec"), script).unwrap();
    fs::set_permissions(bin.join("heif-dec"), fs::Permissions::from_mode(0o755)).unwrap();
    let outcome = run();
    assert_eq!(made(&outcome), ["phone.jpg"], "{:?}", outcome.problems);
    assert!(
        fs::read(f.path("phone.jpg"))
            .unwrap()
            .starts_with(b"\xff\xd8")
    );
}

#[test]
fn pictures_become_the_pages_of_a_pdf() {
    let f = Fixture::new("album");
    if magick(&f, &["-size", "120x80", "xc:red", "wide.png"]).is_none() {
        return;
    }
    magick(
        &f,
        &[
            "-size",
            "80x120",
            "xc:gray50",
            "-colorspace",
            "Gray",
            "tall.png",
        ],
    );
    let sources = vec![f.path("wide.png"), f.path("tall.png")];
    let album = |sources: Vec<PathBuf>, name: &str| {
        Task::Convert(Conversion {
            sources,
            to: Target::PicturePdf,
            name: Some(name.into()),
        })
    };
    let outcome = f.run(album(sources.clone(), "Album.pdf"));
    assert_eq!(made(&outcome), ["Album.pdf"], "{:?}", outcome.problems);
    if let Some(said) = tool("pdfinfo", &f, &["-f", "1", "-l", "9", "Album.pdf"]) {
        let sizes = said
            .lines()
            .filter(|line| line.starts_with("Page ") && line.contains("size:"));
        let sizes: Vec<&str> = sizes
            .filter_map(|line| Some(line.split_once("size:")?.1.trim()))
            .collect();
        assert_eq!(sizes.len(), 2, "{said}");
        assert!(sizes[0].starts_with("841.89 x 595.28"), "{sizes:?}");
        assert!(sizes[1].starts_with("595.28 x 841.89"), "{sizes:?}");
    }
    f.write("bad.png", "no picture");
    let mut more = sources;
    more.push(f.path("bad.png"));
    let outcome = f.run(album(more, "Other.pdf"));
    assert_eq!((outcome.problems.len(), outcome.record), (2, None));
    assert!(!f.path("Other.pdf").exists());
}

#[test]
fn pdfs_are_merged_and_split() {
    let f = Fixture::new("pdf");
    if magick(&f, &["-size", "10x20", "xc:red", "a.jpg"]).is_none()
        || !Tools::system().have("pdfunite")
    {
        eprintln!("needs ImageMagick and poppler: skipped");
        return;
    }
    let pages = |name: &str, count: usize| {
        let out = fs::File::create(f.path(name)).unwrap();
        pdf::write(&vec![f.path("a.jpg"); count], out).unwrap();
    };
    pages("50% off.pdf", 3);
    pages("two.pdf", 2);
    f.folder("50% off pages");
    let outcome = f.run(task(&f, &["50% off.pdf"], Target::Pages));
    assert_eq!(
        made(&outcome),
        ["50% off pages (1)"],
        "{:?}",
        outcome.problems
    );
    let folder = f.path("50% off pages (1)");
    let mut names: Vec<String> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| name_of(entry.unwrap().path()))
        .collect();
    names.sort();
    assert_eq!(names, ["50% off 1.pdf", "50% off 2.pdf", "50% off 3.pdf"]);
    let both = ["50% off.pdf", "two.pdf"];
    let outcome = f.run(task(&f, &both, Target::MergedPdf));
    assert_eq!(made(&outcome), ["Merged.pdf"], "{:?}", outcome.problems);
    // Split again to count them.
    let outcome = f.run(task(&f, &["Merged.pdf"], Target::Pages));
    assert_eq!(fs::read_dir(&outcome.made[0]).unwrap().count(), 5);
    f.write("broken.pdf", "%PDF-1.4 nothing");
    let before = f.tree().len();
    for (names, to) in [
        (&["broken.pdf"][..], Target::Pages),
        (&["broken.pdf", "two.pdf"], Target::MergedPdf),
    ] {
        let outcome = f.run(task(&f, names, to));
        assert_eq!(
            (outcome.problems.len(), f.tree().len()),
            (1, before),
            "{outcome:?}"
        );
    }
}

#[test]
fn sound_and_video_become_others() {
    let f = Fixture::new("media");
    let tone = ["-f", "lavfi", "-i", "sine=duration=1"];
    let art = [
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=80x80",
        "-frames:v",
        "1",
        "-update",
        "1",
        "art.png",
    ];
    if ffmpeg(&f, &art).is_none() {
        eprintln!("ffmpeg is not installed: skipped");
        return;
    }
    let song = [
        "-i",
        "art.png",
        "-map",
        "0",
        "-map",
        "1",
        "-c:v",
        "copy",
        "-disposition:v",
        "attached_pic",
    ];
    let song = [
        &tone[..],
        &song,
        &["-metadata", "title=Tone", "tone 5%d.mp3"],
    ]
    .concat();
    ffmpeg(&f, &song);
    let video = [
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=97x61:rate=10:duration=1",
        "-shortest",
        "clip.avi",
    ];
    ffmpeg(&f, &[&tone[..], &video].concat());
    f.write("broken.wav", "RIFF but not really");
    let outcome = f.run(task(&f, &["broken.wav", "tone 5%d.mp3"], Target::Flac));
    assert_eq!(
        made(&outcome),
        ["tone 5%d.flac"],
        "the next one is still converted"
    );
    assert_eq!(outcome.problems.len(), 1);
    assert!(outcome.problems[0].text.len() > 5, "{:?}", outcome.problems);
    let kept = streams(&f, "tone 5%d.flac");
    assert!(
        kept[0].starts_with("flac,audio") && kept[1].starts_with("png,video,1"),
        "{kept:?}"
    );
    let outcome = f.run(task(&f, &["tone 5%d.flac"], Target::Mp3));
    assert_eq!(
        made(&outcome),
        ["tone 5%d (1).mp3"],
        "beside the first, not over it"
    );
    assert_eq!(streams(&f, "tone 5%d (1).mp3").len(), 2);
    f.run(task(&f, &["tone 5%d.flac"], Target::Opus));
    assert_eq!(
        streams(&f, "tone 5%d.opus").len(),
        1,
        "there is no room for the cover"
    );
    for (to, name, codec) in [
        (Target::Mp4, "clip.mp4", "h264"),
        (Target::Webm, "clip.webm", "vp9"),
        (Target::SoundOnly, "clip.mp3", "mp3"),
    ] {
        let outcome = f.run(task(&f, &["clip.avi"], to));
        assert_eq!(made(&outcome), [name], "{:?}", outcome.problems);
        assert!(
            streams(&f, name)[0].starts_with(codec),
            "{:?}",
            streams(&f, name)
        );
    }
    let size = [
        "-v",
        "error",
        "-show_entries",
        "stream=width,height",
        "-of",
        "csv=p=0",
        "clip.mp4",
    ];
    assert_eq!(tool("ffprobe", &f, &size).unwrap().trim(), "96,60");
    assert!(!f.path("broken.flac").exists());
    let length = |name: &str| ffmpeg::length(&Tools::system(), &f.path(name), &Cancel::new());
    assert!(length("clip.avi").is_some_and(|length| (length - 1.0).abs() < 0.3));
    assert_eq!(length("broken.wav"), None);
}

#[test]
fn a_long_conversion_tells_how_far_it_is_and_can_be_cancelled() {
    let f = Fixture::new("long");
    let long = "testsrc=duration=60:size=640x480:rate=30";
    let long = [
        "-f", "lavfi", "-i", long, "-c:v", "mpeg4", "-q:v", "20", "long.avi",
    ];
    if ffmpeg(&f, &long).is_none() {
        return;
    }
    let before = f.tree().len();
    let job = f.engine.start(task(&f, &["long.avi"], Target::Webm), false);
    until("some progress", || {
        job.progress().within.is_some_and(|part| part > 0.0)
    });
    assert!(job.progress().pace().ends_with('%') && !job.is_finished());
    job.cancel();
    let outcome = over(&job);
    assert!(outcome.cancelled && outcome.problems.is_empty() && outcome.made.is_empty());
    assert_eq!(f.tree().len(), before);
}
