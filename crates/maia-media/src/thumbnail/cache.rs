//! The thumbnails that all programs of the desktop share, as freedesktop.org's Thumbnail
//! Managing Standard keeps them: one PNG for each file and size, named after the file's
//! address, with the time the file was changed inside.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use maia_base::{files, time};

use super::md5::md5_hex;
use crate::picture::{Picture, decode_whole_png, encode_png, words};
use crate::pixels::Pixels;

/// The sides of the sizes that are shared, and their folders.
const SIZES: [(u32, &str); 4] = [
    (128, "normal"),
    (256, "large"),
    (512, "x-large"),
    (1024, "xx-large"),
];
/// The largest size that is shared.
pub(crate) const LARGEST: u32 = 1024;
/// The largest file read from the cache: the largest size without any compression, and words.
const LARGEST_FILE: u64 = 5 << 20;

/// Which file a thumbnail is of: another time makes it another one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Subject<'a> {
    pub(crate) path: &'a Path,
    pub(crate) modified: Option<SystemTime>,
}

impl Subject<'_> {
    /// The standard counts whole seconds, none before 1970.
    fn seconds(&self) -> Option<i64> {
        self.modified
            .map(time::seconds)
            .filter(|&seconds| seconds >= 0)
    }
}

/// The folder of shared thumbnails.
#[derive(Clone, Debug)]
pub(crate) struct Cache {
    root: PathBuf,
}

impl Cache {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// The side of the size that serves `side` pixels.
    pub(crate) fn side_for(side: u32) -> u32 {
        size_for(side).0
    }

    fn place(&self, folder: &str, address: &str) -> PathBuf {
        let name = md5_hex(address.as_bytes()) + ".png";
        self.root.join(folder).join(name)
    }

    /// The thumbnail of a size that serves `side` pixels, when there is one of the file as it
    /// is now.
    pub(crate) fn find(&self, subject: Subject<'_>, side: u32) -> Option<Picture> {
        let address = address(subject.path);
        let place = self.place(size_for(side).1, &address);
        let (png, words) = read(&place, subject, &address)?;
        // Some programs write more than the size of the folder.
        let pixels = decode_whole_png(&png, 2 * LARGEST)?;
        let number = |name: &str| says(&words, name)?.parse::<u32>().ok();
        let size = number("Thumb::Image::Width").zip(number("Thumb::Image::Height"));
        let size = size.map_or(pixels.size(), |(width, height)| [width, height]);
        Some(Picture { pixels, size })
    }

    /// Keeps a thumbnail that serves `side` pixels, for other programs and for the next time.
    pub(crate) fn keep(&self, subject: Subject<'_>, side: u32, picture: &Picture) {
        // The cache's own files have no thumbnails, or it would never stop growing.
        if subject.path.starts_with(&self.root) {
            return;
        }
        let length = fs::metadata(subject.path).map_or(0, |about| about.len());
        let [width, height] = picture.size.map(|side| side.to_string());
        let more = [
            ("Thumb::Size", length.to_string()),
            ("Thumb::Image::Width", width),
            ("Thumb::Image::Height", height),
        ];
        self.write(subject, size_for(side).1, &picture.pixels, &more);
    }

    /// Whether it was found after `since`, and not long ago, that no thumbnail can be made of the
    /// file as it is now.
    pub(crate) fn has_failed(&self, subject: Subject<'_>, since: SystemTime) -> bool {
        let address = address(subject.path);
        let place = self.place(FAILED, &address);
        let noted = fs::metadata(&place).and_then(|about| about.modified());
        // A note from the future is from a clock that was wrong.
        let holds = noted.is_ok_and(|noted| {
            noted >= since && noted.elapsed().is_ok_and(|age| age < FAILURE_HOLDS)
        });
        holds && read(&place, subject, &address).is_some()
    }

    /// Remembers for a while that no thumbnail can be made, unless the file changes.
    pub(crate) fn mark_failed(&self, subject: Subject<'_>) {
        if let Some(blank) = Pixels::new(1, 1, [0; 4]) {
            self.write(subject, FAILED, &blank, &[]);
        }
    }

    fn write(&self, subject: Subject<'_>, folder: &str, pixels: &Pixels, more: &[(&str, String)]) {
        let Some(seconds) = subject.seconds() else {
            return;
        };
        let address = address(subject.path);
        let seconds = seconds.to_string();
        let mut words = vec![
            ("Thumb::URI", address.as_str()),
            ("Thumb::MTime", seconds.as_str()),
            ("Software", "Maia"),
        ];
        words.extend(more.iter().map(|(name, says)| (*name, says.as_str())));
        if let Some(png) = encode_png(pixels, &words) {
            // A cache that cannot be written, on a full disk say, is a slower one and no error.
            let _ = write_private(&self.place(folder, &address), &png);
        }
    }
}

/// How long a failure is believed. It can have had a reason that is gone since: a system that had
/// too much to do, or a codec that was not there yet.
pub(super) const FAILURE_HOLDS: Duration = Duration::from_hours(1);
/// Where failures are kept. The standard gives every program a folder of its own for them.
const FAILED: &str = "fail/maia";

fn size_for(side: u32) -> (u32, &'static str) {
    let [.., largest] = SIZES;
    SIZES
        .into_iter()
        .find(|&(known, _)| side <= known)
        .unwrap_or(largest)
}

type Words = Vec<(String, String)>;

fn says<'a>(words: &'a Words, name: &str) -> Option<&'a str> {
    let (_, says) = words.iter().find(|(known, _)| known == name)?;
    Some(says)
}

/// The file at `place`, when it speaks of the subject as it is now.
fn read(place: &Path, subject: Subject<'_>, address: &str) -> Option<(Vec<u8>, Words)> {
    let seconds = subject.seconds()?;
    let png = files::read_start(place, LARGEST_FILE)?;
    let words = words(&png);
    let same = says(&words, "Thumb::URI") == Some(address)
        && says(&words, "Thumb::MTime")?.parse() == Ok(seconds);
    same.then_some((png, words))
}

/// Writes a file for the person alone, in folders for the person alone, and moves it to its
/// place once it is whole. It is not forced to the disk: a thumbnail lost in a crash is made
/// again, and waiting for the disk with each one takes longer than making it.
fn write_private(place: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let Some(folder) = place.parent() else {
        return Ok(());
    };
    files::private_folder(folder)?;
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let part = folder.join(format!(".maia-{}-{number}.png", std::process::id()));
    let mut options = OpenOptions::new();
    let written = files::private(options.write(true).create_new(true))
        .open(&part)
        .and_then(|mut file| file.write_all(bytes))
        .and_then(|()| fs::rename(&part, place));
    if written.is_err() {
        // The part is of no use to anyone.
        let _ = fs::remove_file(&part);
    }
    written
}

/// The address of a file exactly as `GLib` writes it, for that is what names the thumbnail.
fn address(path: &Path) -> String {
    const PLAIN: &[u8] = b"-._~!$&'()*+,;=:@/";
    let mut out = String::from("file://");
    let mut rest = path.as_os_str().as_encoded_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte.is_ascii_alphanumeric() || PLAIN.contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&maia_base::uri::escape(&[byte]));
        }
        rest = after;
    }
    out
}

/// The address for a program that is told what to show.
pub(super) fn address_of(path: &Path) -> String {
    address(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Folder, is_private, plain};

    #[test]
    fn addresses_are_written_as_glib_does() {
        let odd = "/home/a b/ä#?%[x]!$&'()*+,;=:@~";
        assert_eq!(
            address(Path::new(odd)),
            "file:///home/a%20b/%C3%A4%23%3F%25%5Bx%5D!$&'()*+,;=:@~"
        );
        // A name that is no text keeps its bytes.
        if cfg!(unix) {
            let bytes = maia_base::names::from_bytes(b"/\xff".to_vec());
            assert_eq!(address(Path::new(&bytes)), "file:///%FF");
        }
        // The example of the standard.
        assert_eq!(
            md5_hex(address(Path::new("/home/jens/photos/me.png")).as_bytes()),
            "c6ee772d9e49320e97ec29a7eb5b1697"
        );
    }

    #[test]
    fn a_thumbnail_comes_back_until_the_file_changes() {
        let folder = Folder::new();
        let cache = Cache::new(folder.join("thumbnails"));
        let path = folder.file("photo one.png", "x");
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let at = |later: u64| Subject {
            path: &path,
            modified: Some(modified + Duration::from_secs(later)),
        };
        let picture = Picture {
            pixels: plain(3, 2, [10, 200, 30, 128]),
            size: [4000, 3000],
        };
        cache.keep(at(0), 100, &picture);
        assert_eq!(cache.find(at(0), 64), Some(picture.clone()));
        assert_eq!(cache.find(at(0), 512), None, "another size");
        assert_eq!(cache.find(at(5), 100), None, "the file has changed");
        // Only the person can read what the files look like.
        let name = md5_hex(address(&path).as_bytes()) + ".png";
        let place = folder.join("thumbnails/normal").join(name);
        assert!(is_private(&place) && is_private(place.parent().unwrap()));
        assert_eq!(fs::read_dir(place.parent().unwrap()).unwrap().count(), 1);
        // One that says it is of another file is none, whatever it is called.
        let other = folder.file("another.png", "x");
        let other = Subject {
            path: &other,
            ..at(0)
        };
        let copy = folder
            .join("thumbnails/normal")
            .join(md5_hex(address(other.path).as_bytes()) + ".png");
        fs::copy(&place, copy).unwrap();
        assert_eq!(cache.find(other, 100), None);
        // One cut short is none.
        let whole = fs::read(&place).unwrap();
        fs::write(&place, &whole[..whole.len() - 20]).unwrap();
        assert_eq!(cache.find(at(0), 100), None);
        // The cache has no thumbnails of itself.
        let own = Subject {
            path: &place,
            ..at(0)
        };
        cache.keep(own, 100, &picture);
        assert_eq!(cache.find(own, 100), None);
    }

    #[test]
    fn a_failure_is_remembered_until_the_file_changes() {
        let folder = Folder::new();
        let cache = Cache::new(folder.join("thumbnails"));
        let path = folder.file("broken.mp4", "x");
        let at = |seconds: u64| Subject {
            path: &path,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)),
        };
        let ever = SystemTime::UNIX_EPOCH;
        assert!(!cache.has_failed(at(100), ever));
        cache.mark_failed(at(100));
        assert!(cache.has_failed(at(100), ever));
        assert!(!cache.has_failed(at(101), ever));
    }

    #[test]
    fn a_failure_is_not_believed_for_good() {
        let folder = Folder::new();
        let cache = Cache::new(folder.join("thumbnails"));
        let path = folder.file("busy.mp4", "x");
        let subject = Subject {
            path: &path,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(100)),
        };
        let ever = SystemTime::UNIX_EPOCH;
        let now = SystemTime::now();
        cache.mark_failed(subject);
        let note = cache.place(FAILED, &address(&path));
        let noted = |at| {
            let note = fs::File::options().write(true).open(&note).unwrap();
            note.set_modified(at).unwrap();
        };
        let (minute, day) = (Duration::from_mins(1), Duration::from_hours(24));
        noted(now - minute);
        assert!(cache.has_failed(subject, ever));
        assert!(!cache.has_failed(subject, now), "it is to be tried again");
        noted(now - day);
        assert!(!cache.has_failed(subject, ever));
        noted(now + day);
        assert!(
            !cache.has_failed(subject, ever),
            "of a clock that was wrong"
        );
    }

    #[test]
    fn each_side_has_its_size() {
        let sides = [1, 128, 129, 512, 900, 5000].map(size_for);
        let folders = sides.map(|(_, folder)| folder);
        assert_eq!(
            folders,
            [
                "normal", "normal", "large", "x-large", "xx-large", "xx-large"
            ]
        );
    }
}
