//! What pictures, films and music say about themselves, for the columns of a listing: when a
//! photo was taken or a film was made, how large its picture is and how long it plays.
//!
//! A picture tells it in its first kilobytes, which are quick to read again. For films and music
//! `ffprobe` is asked, or else the system, which takes tens of milliseconds, so its answers are
//! kept on the disk.

use std::path::{Path, PathBuf};

use maia_base::tool::Tools;
use maia_base::work::Cancel;
use maia_base::{Wake, files, time};

use crate::answers::{Answers, Kept, Reader, stamp};
use crate::{exif, media, picture, sys};

/// Threads for each kind. Pictures wait for the disk, and a second `ffprobe` is as much as one
/// should notice of this.
const WORKERS: usize = 2;
/// How much of a picture is read first, and at most: a photo with a large preview in it says its
/// size behind that.
const START: u64 = 64 << 10;
const MORE: u64 = 1 << 20;

/// What a file says about itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fact {
    /// When it was taken, in seconds since 1970.
    pub taken: Option<i64>,
    /// Width and height as it is shown.
    pub size: Option<[u32; 2]>,
    /// How long it plays, in seconds.
    pub duration: Option<f64>,
}

impl Fact {
    /// The number it sorts by for its size: how many pixels it has.
    pub fn pixels(&self) -> Option<u64> {
        self.size
            .map(|[width, height]| u64::from(width) * u64::from(height))
    }

    /// The number it sorts by for how long it plays: milliseconds.
    pub fn milliseconds(&self) -> Option<u64> {
        self.duration.map(|seconds| (seconds * 1000.0) as u64)
    }
}

/// A size as a person reads it: `4032 × 3024`.
pub fn dimensions([width, height]: [u32; 2]) -> String {
    format!("{width} × {height}")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Picture,
    Media,
}

fn kind(path: &Path) -> Option<Kind> {
    let end = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match end.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" => Kind::Picture,
        // Not "ts" or "mts": in a folder of code those are TypeScript.
        "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "3gp" | "mpg" | "mpeg" | "ogv" | "wmv"
        | "flv" | "m2ts" | "mp3" | "flac" | "ogg" | "oga" | "opus" | "m4a" | "aac" | "wav"
        | "wma" | "aiff" | "aif" | "ape" | "wv" | "mka" => Kind::Media,
        _ => return None,
    })
}

/// What files say about themselves, read by threads as it is asked for.
#[derive(Debug)]
pub struct Facts {
    pictures: Answers<Pictures>,
    media: Answers<Media>,
}

impl Facts {
    /// `kept` is the file that the answers about films and music are kept in.
    pub fn new(tools: &Tools, kept: PathBuf, wake: Wake) -> Self {
        let media = Media {
            tools: tools.for_strangers(),
            kept: Kept::new(kept),
        };
        Self {
            pictures: Answers::new("picture facts", WORKERS, Pictures, wake.clone()),
            media: Answers::new("media facts", WORKERS, media, wake),
        }
    }

    /// Whether the name is one of a file that can say something.
    pub fn can(path: &Path) -> bool {
        kind(path).is_some()
    }

    /// What is known of a file. None while it is being read, which begins with this. Of a file
    /// that has nothing to say, a fact without anything in it. Never blocks.
    pub fn get(&self, path: &Path) -> Option<Fact> {
        match kind(path) {
            None => Some(Fact::default()),
            Some(Kind::Picture) => self.pictures.get(path),
            Some(Kind::Media) => self.media.get(path),
        }
    }

    /// The folders on show, each with everything under it. What was asked about files elsewhere
    /// is dropped, and a program that runs for one is ended.
    pub fn focus(&self, folders: &[PathBuf]) {
        self.pictures.focus(folders);
        self.media.focus(folders);
    }

    /// Forgets what is known of a file that has changed.
    pub fn forget(&self, path: &Path) {
        match kind(path) {
            None => {}
            Some(Kind::Picture) => self.pictures.forget(path),
            Some(Kind::Media) => self.media.forget(path),
        }
    }

    /// Another number whenever something new is known.
    pub fn generation(&self) -> u64 {
        self.pictures.generation() + self.media.generation()
    }
}

#[derive(Debug)]
struct Pictures;

impl Reader for Pictures {
    type Answer = Fact;

    fn read(&self, path: &Path, _: &Cancel) -> Option<Fact> {
        Some(stamp(path).map_or(Fact::default(), |_| picture(path)))
    }
}

/// What a picture says about itself. Blocks.
pub fn picture(path: &Path) -> Fact {
    let start = |most| files::read_start(path, most).unwrap_or_default();
    let mut bytes = start(START);
    let mut size = picture::size(&bytes);
    if size.is_none() && bytes.len() as u64 == START && bytes.starts_with(&[0xFF, 0xD8]) {
        bytes = start(MORE);
        size = picture::size(&bytes);
    }
    let exif = exif::block(&bytes).map(exif::parse).unwrap_or_default();
    Fact {
        taken: exif.taken.and_then(by_the_wall),
        size: size.map(|size| exif.turn.size(size)),
        duration: None,
    }
}

/// The clock of a camera knows no zone. It is read as local time, as it was on its display.
fn by_the_wall(clock: [u32; 6]) -> Option<i64> {
    let [year, month, day, hour, minute, second] = clock.map(u32::cast_signed);
    time::from_local(year, month, day, hour, minute, second)
}

#[derive(Debug)]
struct Media {
    tools: Tools,
    kept: Kept,
}

impl Reader for Media {
    type Answer = Fact;

    fn read(&self, path: &Path, cancel: &Cancel) -> Option<Fact> {
        let probes = self.tools.have("ffprobe");
        let Some(stamp) = stamp(path).filter(|_| probes || sys::facts::CAN) else {
            return Some(Fact::default());
        };
        // Nothing known may mean a slow disk, or that Maia was closed: it is asked again then.
        let is_worth_keeping = |fact: &Fact| *fact != Fact::default();
        let kept = self.kept.get(path, stamp).as_deref().and_then(parse);
        if let Some(fact) = kept.filter(is_worth_keeping) {
            return Some(fact);
        }
        let fact = if probes {
            media::probe(path, &self.tools, cancel).map_or(Fact::default(), |probe| Fact {
                taken: probe.video.and(probe.created),
                size: probe.video,
                duration: Some(probe.duration).filter(|&duration| duration > 0.0),
            })
        } else {
            sys::facts::read(path, &self.tools, cancel)
        };
        if cancel.is_cancelled() {
            return None;
        }
        if is_worth_keeping(&fact) {
            self.kept.put(path, stamp, written(&fact));
        }
        Some(fact)
    }
}

/// A fact in one line: when, width, height and how long.
fn written(fact: &Fact) -> String {
    let taken = fact.taken.map_or("-".to_owned(), |taken| taken.to_string());
    let [width, height] = fact.size.unwrap_or_default();
    format!("{taken} {width} {height} {}", fact.duration.unwrap_or(0.0))
}

fn parse(line: &str) -> Option<Fact> {
    let mut parts = line.split(' ');
    let taken = parts.next()?.parse().ok();
    let size = [parts.next()?.parse().ok()?, parts.next()?.parse().ok()?];
    let duration: f64 = parts.next()?.parse().ok()?;
    Some(Fact {
        taken,
        size: Some(size).filter(|size| !size.contains(&0)),
        duration: Some(duration).filter(|duration| duration.is_finite() && *duration > 0.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Folder, is_running, sample, shell, wait};
    use std::fs;
    use std::time::{Duration, Instant};

    fn facts(folder: &Folder) -> Facts {
        let tools = Tools::stand_ins(&folder.join("bin"));
        Facts::new(&tools, folder.join("cache/facts"), Wake::none())
    }

    #[test]
    fn pictures_say_their_size_as_shown_and_when_they_were_taken() {
        let folder = Folder::new();
        let facts = facts(&folder);
        for (name, size) in [
            ("grey.jpg", [96, 64]),
            ("photo.webp", [96, 64]),
            ("exact.webp", [96, 64]),
            ("passes.png", [24, 16]),
            ("moving.gif", [16, 8]),
        ] {
            let path = folder.file(name, sample(name));
            let fact = wait(|| facts.get(&path));
            assert_eq!((fact.size, fact.taken), (Some(size), None), "{name}");
        }
        // Stored lying down, shown upright.
        let camera = folder.file("camera.jpg", sample("camera.jpg"));
        let fact = wait(|| facts.get(&camera));
        assert_eq!(fact.size, Some([64, 96]));
        assert_eq!(fact.taken, time::from_local(2024, 6, 1, 14, 3, 22));
        assert_eq!(facts.get(Path::new("/notes.txt")), Some(Fact::default()));
        let gone = wait(|| facts.get(&folder.join("gone.png")));
        assert_eq!(gone, Fact::default());
    }

    #[test]
    fn a_photo_with_a_large_preview_says_its_size_further_on() {
        let folder = Folder::new();
        let photo = sample("grey.jpg");
        let (start, rest) = photo.split_at(2);
        // Two blocks of notes before the picture, 120 KB in all.
        let block = [&[0xFF, 0xEB, 0xEA, 0x62][..], &vec![0; 60_000]].concat();
        let path = folder.file("a.jpg", [start, &block, &block, rest].concat());
        assert_eq!(picture(&path).size, Some([96, 64]));
    }

    #[test]
    fn films_are_asked_about_once_until_they_change() {
        let folder = Folder::new();
        let script = "echo '
streams.stream.0.codec_type=\"video\"
streams.stream.0.width=320
streams.stream.0.height=240
format.duration=\"2.5\"
format.tags.creation_time=\"2024-05-01T10:00:00.000000Z\"'";
        let log = folder.join("log");
        folder.program("ffprobe", &format!("echo run >> {}\n{script}", shell(&log)));
        let film = folder.file("clip.MP4", "film");
        let expected = Fact {
            taken: Some(1_714_557_600),
            size: Some([320, 240]),
            duration: Some(2.5),
        };
        for _ in 0..2 {
            let facts = facts(&folder);
            assert_eq!(wait(|| facts.get(&film)), expected);
        }
        let runs = || fs::read_to_string(&log).unwrap().lines().count();
        assert_eq!(runs(), 1, "the second time it was kept");
        let facts = facts(&folder);
        wait(|| facts.get(&film));
        fs::write(&film, "a longer film").unwrap();
        facts.forget(&film);
        wait(|| facts.get(&film));
        assert_eq!(runs(), 2);
        assert_eq!(
            (expected.pixels(), expected.milliseconds()),
            (Some(76_800), Some(2500))
        );
    }

    #[test]
    fn a_probe_that_was_stopped_is_no_answer_to_keep() {
        let folder = Folder::new();
        let log = folder.join("log");
        // The first time it goes on for longer than it may.
        folder.program(
            "ffprobe",
            &format!(
                "[ -e {0} ] || {{ touch {0}; exec yes; }}\necho 'format.duration=\"2.5\"
streams.stream.0.codec_type=\"audio\"'",
                shell(&log)
            ),
        );
        let song = folder.file("song.mp3", "song");
        let get = || {
            let facts = facts(&folder);
            wait(|| facts.get(&song)).duration
        };
        assert_eq!(get(), None);
        assert_eq!(get(), Some(2.5), "it is asked again the next time");
    }

    #[test]
    fn a_probe_ends_when_its_folder_is_left() {
        let folder = Folder::new();
        let number = folder.join("number");
        let script = format!(
            "echo $$ > {0}.new; mv {0}.new {0}; exec sleep 30",
            shell(&number)
        );
        folder.program("ffprobe", &script);
        let film = folder.file("films/long.mkv", "film");
        let facts = facts(&folder);
        facts.focus(&[folder.join("films")]);
        assert_eq!(facts.get(&film), None);
        let process = wait(|| fs::read_to_string(&number).ok());
        assert!(is_running(&process));
        let begun = Instant::now();
        facts.focus(&[folder.join("elsewhere")]);
        wait(|| (!is_running(&process)).then_some(()));
        assert!(begun.elapsed() < Duration::from_secs(5));
        // That was no answer: shown again, it is asked again.
        fs::remove_file(&number).unwrap();
        wait(|| (facts.media.generation() > 0).then_some(()));
        facts.focus(&[folder.join("films")]);
        assert_eq!(facts.get(&film), None);
        wait(|| number.exists().then_some(()));
    }
}
