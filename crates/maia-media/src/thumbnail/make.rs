//! One thumbnail: from the shared cache, from a decoder of ours, from the system, or from a
//! program.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use maia_base::tool::{self, NOWHERE, Tools};
use maia_base::work::{Cancel, lock};
use maia_base::{Sockets, files};

use super::cache::{Cache, LARGEST, Subject};
use super::cover;
use super::external::{Surroundings, Thumbnailers};
use super::scratch::Scratch;
use crate::picture::{self, Picture, scale};
use crate::pixels::Pixels;
use crate::{font, photo_tools, sys};

/// The largest font card. Larger ones say nothing more.
const LARGEST_CARD: u32 = 512;
/// Up to this side a thumbnailer of the desktop is quicker than a program that develops the
/// whole photo.
const SMALL: u32 = 256;

/// The type of a file by its name, such as `image/png`: the desktop's database knows it.
pub type TypeOf = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// What thumbnails are made with.
#[derive(Clone)]
pub struct Sources {
    /// The programs of the system.
    pub tools: Tools,
    /// The folder of thumbnails that all programs share: `thumbnails` in the cache folder.
    pub shared: PathBuf,
    /// A folder of Maia's own for files that are written and read once.
    pub scratch: PathBuf,
    /// The folders of data, the person's own first. Thumbnailers are described there.
    pub data: Vec<PathBuf>,
    /// Knows the types of files.
    pub type_of: TypeOf,
}

impl fmt::Debug for Sources {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sources")
            .field("shared", &self.shared)
            .field("scratch", &self.scratch)
            .field("data", &self.data)
            .finish_non_exhaustive()
    }
}

/// Makes thumbnails. It blocks, so it is for workers.
#[derive(Debug)]
pub struct Maker {
    sources: Sources,
    cache: Cache,
    scratch: Scratch,
    thumbnailers: OnceLock<Thumbnailers>,
    /// Failures that were noted before this are tried again.
    since: Mutex<SystemTime>,
}

/// A thumbnail that was just made.
pub(super) struct Made {
    pub(super) picture: Picture,
    /// Whether it is the picture itself, at its full size: no larger one can be made.
    pub(super) whole: bool,
    /// For the shared cache, in the size of that.
    keep: Option<Picture>,
}

impl Made {
    fn as_it_is(picture: Picture) -> Self {
        Self {
            picture,
            whole: false,
            keep: None,
        }
    }
}

impl Maker {
    /// Nothing is read yet.
    pub fn new(mut sources: Sources) -> Self {
        sources.tools = sources.tools.for_strangers();
        Self {
            cache: Cache::new(sources.shared.clone()),
            scratch: Scratch::new(sources.scratch.clone()),
            thumbnailers: OnceLock::new(),
            since: Mutex::new(SystemTime::UNIX_EPOCH),
            sources,
        }
    }

    /// What failed until now is tried again when it is asked for.
    pub(super) fn try_again(&self) {
        *lock(&self.since) = SystemTime::now();
    }

    /// Not locked for longer than it is read: the thread that draws sets it.
    fn since(&self) -> SystemTime {
        *lock(&self.since)
    }

    /// The desktop's thumbnailers, read when they are first needed.
    pub(super) fn thumbnailers(&self) -> &Thumbnailers {
        self.thumbnailers
            .get_or_init(|| Thumbnailers::read(&self.sources.data, &self.sources.tools))
    }

    /// Whether a file of this name can have a thumbnail. Does not block: until the desktop's
    /// thumbnailers are read, what only they can do counts as impossible.
    pub fn can(&self, name: &str) -> bool {
        let end = extension(Path::new(name));
        picture::is_picture(&end)
            || picture::is_drawing(&end)
            || font::is_font(&end)
            || sys::pictures::can(&end)
            || photo_tools::can_read(&self.sources.tools, &end)
            || (self.thumbnailers.get())
                .is_some_and(|thumbnailers| thumbnailers.has(&(self.sources.type_of)(name)))
    }

    /// Whether the system makes a picture of the first page of a text with this name. Only the
    /// Finder shows that in place of an icon, so [`Self::can`] says no for it.
    pub fn has_page(&self, name: &str) -> bool {
        sys::pictures::has_page(&extension(Path::new(name)))
    }

    /// The thumbnail of a file, or the cover of a folder, that fits a square of `most` pixels.
    /// `modified` is when the file was last changed: thumbnails that are kept are of that time.
    pub fn make(
        &self,
        path: &Path,
        modified: Option<SystemTime>,
        most: u32,
        cancel: &Cancel,
    ) -> Option<Picture> {
        let made = self.begin(path, modified, most, cancel)?;
        self.finish(path, modified, most, &made);
        Some(made.picture)
    }

    /// Makes one, but for writing it to the cache: it can be shown before that.
    pub(super) fn begin(
        &self,
        path: &Path,
        modified: Option<SystemTime>,
        most: u32,
        cancel: &Cancel,
    ) -> Option<Made> {
        let about = fs::metadata(path).ok()?;
        if files::is_elsewhere(&about) && !about.is_dir() {
            // To read it would fetch it. The system may have kept a picture.
            let kept = sys::pictures::make(path, most, &self.with(cancel))?;
            return Some(Made::as_it_is(kept));
        }
        if !about.is_dir() {
            return self.file(Subject { path, modified }, most, cancel);
        }
        let cover = cover::of(path, most, |path, most| {
            let modified = fs::metadata(path).ok()?.modified().ok();
            if cancel.is_cancelled() {
                return None;
            }
            self.make(path, modified, most, cancel)
        })?;
        Some(Made::as_it_is(cover))
    }

    /// Writes a thumbnail to the shared cache, when it is worth that.
    pub(super) fn finish(&self, path: &Path, modified: Option<SystemTime>, most: u32, made: &Made) {
        if let Some(picture) = &made.keep {
            self.cache.keep(Subject { path, modified }, most, picture);
        }
    }

    fn file(&self, subject: Subject<'_>, most: u32, cancel: &Cancel) -> Option<Made> {
        let end = extension(subject.path);
        if font::is_font(&end) {
            // It is quick to make, and not what other programs would show.
            let card = font::tile(subject.path, most.min(LARGEST_CARD))?;
            return Some(Made::as_it_is(whole(card)));
        }
        let shared = most <= LARGEST;
        if shared && let Some(found) = self.cache.find(subject, most) {
            return Some(Made::as_it_is(fitted(found, most)));
        }
        let side = if shared { Cache::side_for(most) } else { most };
        let bitmap = picture::is_picture(&end);
        let made = if bitmap {
            picture::load(subject.path, side)?
        } else if picture::is_drawing(&end) {
            picture::load_drawing(subject.path, side)?
        } else if self.cache.has_failed(subject, self.since()) {
            return None;
        } else {
            let made = self.by_program(subject.path, &end, side, cancel);
            if made.is_none() && !cancel.is_cancelled() && is_its_fault(subject.path) {
                self.cache.mark_failed(subject);
            }
            made?
        };
        let whole = bitmap && made.pixels.size() == made.size;
        // A picture no larger than its thumbnail is read as quickly as that would be.
        let keep = (shared && !whole).then(|| made.clone());
        Some(Made {
            picture: fitted(made, most),
            whole,
            keep,
        })
    }

    fn with<'a>(&'a self, cancel: &'a Cancel) -> Surroundings<'a> {
        Surroundings {
            tools: &self.sources.tools,
            scratch: &self.scratch,
            cancel,
        }
    }

    fn by_program(&self, path: &Path, end: &str, side: u32, cancel: &Cancel) -> Option<Picture> {
        let with = self.with(cancel);
        if (sys::pictures::can(end) || sys::pictures::has_page(end))
            && let Some(made) = sys::pictures::make(path, side, &with)
        {
            return Some(made);
        }
        if holds_cover(end)
            && let Some(cover) = album_cover(path, side, &with)
        {
            return Some(cover);
        }
        let name = path.file_name()?.to_string_lossy();
        let mime = (self.sources.type_of)(&name);
        let thumbnailers = self.thumbnailers();
        let by_thumbnailer = || {
            let picture = thumbnailers.make(&mime, path, side.min(LARGEST), &with)?;
            Some(fitted(picture, side))
        };
        if side > SMALL || !thumbnailers.has(&mime) {
            photo_tools::load(path, side, &with).or_else(by_thumbnailer)
        } else {
            by_thumbnailer().or_else(|| photo_tools::load(path, side, &with))
        }
    }
}

/// Whether it is for what is in the file that nothing could be made of it, and will be the next
/// time. Not when Maia ends, nor when the file cannot be read now, as on a disk that was taken out.
pub(crate) fn is_its_fault(path: &Path) -> bool {
    !tool::is_leaving() && files::read_start(path, 1).is_some()
}

fn extension(path: &Path) -> String {
    let end = path.extension().unwrap_or_default();
    end.to_string_lossy().to_lowercase()
}

fn whole(pixels: Pixels) -> Picture {
    Picture {
        size: pixels.size(),
        pixels,
    }
}

/// The picture, shrunk when it is larger than `most`.
fn fitted(picture: Picture, most: u32) -> Picture {
    let size = picture.pixels.size();
    if scale::fit(size, most) == size {
        return picture;
    }
    let (rgba, [width, height]) = scale::shrink(picture.pixels.rgba().to_vec(), size, most);
    match Pixels::new(width, height, rgba) {
        Some(pixels) => Picture { pixels, ..picture },
        None => picture,
    }
}

/// Whether music of this kind can have the cover of its album in it.
fn holds_cover(extension: &str) -> bool {
    matches!(extension, "mp3" | "flac" | "m4a")
}

/// The cover in a file of music.
fn album_cover(path: &Path, side: u32, with: &Surroundings<'_>) -> Option<Picture> {
    /// The largest cover, as a PNG.
    const LARGEST_COVER: usize = 48 << 20;
    let answer = with
        .tools
        .tool("ffmpeg")
        .ok()?
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(crate::media::address(path))
        .args(["-map", "0:v:0", "-frames:v", "1"])
        .args(["-f", "image2pipe", "-c:v", "png", "-"])
        .confined(NOWHERE, Sockets::None)
        .timeout(Duration::from_secs(8))
        .most_output(LARGEST_COVER)
        .cancel(with.cancel)
        .run()
        .ok()?;
    let cover = answer.or_complaint().ok()?;
    picture::decode(&cover, side)
}
