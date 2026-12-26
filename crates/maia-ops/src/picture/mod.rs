//! Pictures turned where they are, and smaller or cropped copies of them beside them. Each step
//! begins with the picture upright, as the camera noted it.

mod crop;
mod size;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::names::{extension_at, from_bytes, number_at};
use maia_base::tool::Tools;
use maia_base::work::lock;

pub use self::crop::{Area, Crop, Grip};
pub use self::size::{MOST_PERCENT, MOST_SIDE, Size};
use crate::job::{Label, Verb, Work};
use crate::landing::{self, Old};
use crate::magick::{self, Picture, Reading};
use crate::place::Place;
use crate::renew::{Renewal, Version};
use crate::side_by_side::{at_once, each};
use crate::stage::Stage;
use crate::undo::Made;

/// Which way a picture is turned, by a quarter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "each is what its name says")]
pub enum Turn {
    Left,
    Right,
}

/// Something done to pictures.
#[derive(Clone, Debug)]
pub enum Edit {
    /// Turns them where they are.
    Turn {
        /// Which.
        pictures: Vec<PathBuf>,
        /// Which way.
        way: Turn,
        /// What the newest change made of them, when that was a turn of just these, as
        /// [`Stack::just_replaced`](crate::undo::Stack::just_replaced) tells: their originals
        /// are in the trash already, and one Undo goes back to them.
        again: Made,
    },
    /// Makes copies of another size.
    Resize {
        /// Of which.
        pictures: Vec<PathBuf>,
        /// How large.
        size: Size,
    },
    /// Makes a copy of a part.
    Crop {
        /// Of which.
        picture: PathBuf,
        /// What of it is kept.
        area: Area,
    },
}

impl Edit {
    pub(crate) fn label(&self) -> Label {
        let (verb, pictures) = match self {
            Self::Turn { pictures, .. } => (Verb::Rotate, pictures.as_slice()),
            Self::Resize { pictures, .. } => (Verb::Resize, pictures.as_slice()),
            Self::Crop { picture, .. } => (Verb::Crop, std::slice::from_ref(picture)),
        };
        Label::new(verb, crate::job::counted(pictures, "pictures"))
    }

    /// Those whose place another takes, but for the ones we made ourselves a moment ago.
    pub(crate) fn replaced(&self) -> Vec<PathBuf> {
        let Self::Turn {
            pictures, again, ..
        } = self
        else {
            return Vec::new();
        };
        let is_ours = |path: &PathBuf| again.iter().any(|(ours, _)| ours == path);
        let theirs = pictures.iter().filter(|path| !is_ours(path));
        theirs.cloned().collect()
    }

    /// What it is done to.
    pub fn pictures(&self) -> &[PathBuf] {
        match self {
            Self::Turn { pictures, .. } | Self::Resize { pictures, .. } => pictures,
            Self::Crop { picture, .. } => std::slice::from_ref(picture),
        }
    }

    /// Whether the pictures themselves change, and no copy is made.
    pub(crate) fn is_in_place(&self) -> bool {
        matches!(self, Self::Turn { .. })
    }
}

/// Whether a picture of this name can be turned, resized and cropped: one of a kind that
/// ImageMagick writes as well as it reads.
pub fn can_change(path: &Path) -> bool {
    format(path).is_some()
}

/// Whether ImageMagick is there to do it.
pub fn available(tools: &Tools) -> Result<(), &'static str> {
    magick::command(tools)
        .map(drop)
        .ok_or("Changing pictures needs ImageMagick")
}

/// ImageMagick's name for the kind of picture that has this name.
fn format(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.as_encoded_bytes();
    let ending = name.get(extension_at(name)..)?.to_ascii_lowercase();
    Some(match &*ending {
        b"jpg" | b"jpeg" => "JPEG",
        b"png" => "PNG",
        b"webp" => "WEBP",
        b"bmp" => "BMP",
        b"gif" => "GIF",
        b"tif" | b"tiff" => "TIFF",
        _ => return None,
    })
}

/// Does `edit`, for a job.
pub(crate) fn run(work: &Work<'_>, edit: &Edit) {
    let pictures = edit.pictures();
    let at_once = at_once(pictures.len());
    let beside_others = at_once > 1;
    let copy = |path: &PathBuf, made: Option<Place>| made.map(|to| (path.clone(), to.path()));
    let pairs = match edit {
        Edit::Turn { way, again, .. } => {
            let again: HashMap<&PathBuf, &Version> =
                again.iter().map(|(at, it)| (at, it)).collect();
            let turn = |path: &PathBuf| {
                let ours = again.get(path).copied();
                let (old, new) = turn(work, path, *way, ours, beside_others)?;
                Ok((path.clone(), old, new))
            };
            let turned = each(work, pictures, at_once, PathBuf::as_path, turn);
            let mut ledger = lock(&work.state.ledger);
            ledger.renewed_ours = turned.iter().any(|(_, old, _)| matches!(old, Old::Ours));
            for (path, old, new) in turned {
                ledger.renewed.extend(new.map(|new| (path.clone(), new)));
                ledger.touched.push(path);
                if let Old::Trashed(item) = old {
                    ledger.replaced.push(item.original);
                }
            }
            return;
        }
        Edit::Resize { size, .. } => {
            let resize = |path: &PathBuf| Ok(copy(path, resize(work, path, *size, beside_others)?));
            each(work, pictures, at_once, PathBuf::as_path, resize)
        }
        Edit::Crop { area, .. } => {
            let crop = |path: &PathBuf| Ok(copy(path, Some(crop(work, path, *area)?)));
            each(work, pictures, 1, PathBuf::as_path, crop)
        }
    };
    lock(&work.state.ledger)
        .pairs
        .extend(pairs.into_iter().flatten());
}

/// The picture at `path`, when a changed one can have all that is in it.
fn open(path: &Path) -> io::Result<Picture> {
    let picture = Picture::open(path)?;
    if picture.is_moving_png()? {
        let text = "it is a PNG that moves, and would stand still after this";
        return Err(io::Error::other(text));
    }
    Ok(picture)
}

fn turn(
    work: &Work<'_>,
    path: &Path,
    way: Turn,
    ours: Option<&Version>,
    beside_others: bool,
) -> io::Result<(Old, Option<Version>)> {
    let format = format(path).ok_or_else(unknown)?;
    let renewal = Renewal::of(path)?;
    let picture = open(renewal.path())?;
    let several = picture.may_be_several();
    let stage = Stage::new(&renewal.target, renewal.target.name())?;
    let part = stage.place("new");
    let degrees = match way {
        Turn::Left => "-90",
        Turn::Right => "90",
    };
    let reading = Reading {
        beside_others,
        within: None,
        whole: several,
    };
    let args = ["-auto-orient", "-rotate", degrees];
    let to = (format, create(&part)?);
    magick::write(work.tools, work.state, picture, reading, &args, to)?;
    if several {
        // A name may promise another kind than the file is, and not every ImageMagick writes
        // all that it reads.
        let count = |path| magick::count(work.tools, work.state, Picture::open(path)?);
        if count(renewal.path())? != count(&part.path())? {
            let text = "it holds several pictures, and not all of them could be turned";
            return Err(io::Error::other(text));
        }
    }
    // One that somebody changed, or put there, since our last turn is theirs and goes to the
    // trash.
    let ours = ours == Some(&renewal.version());
    renewal.finish_as(&part, ours, work)
}

/// A copy of the picture at `path` in another size, none when it has that size.
fn resize(
    work: &Work<'_>,
    path: &Path,
    size: Size,
    beside_others: bool,
) -> io::Result<Option<Place>> {
    let now = magick::size(work.tools, work.state, Picture::open(path)?)?;
    let Some([width, height]) = size.of(now) else {
        return Ok(None);
    };
    let longer = width.max(height);
    // The hint goes by how the file lies, which may be on its side.
    let smaller = longer < now[0].min(now[1]);
    let reading = Reading {
        beside_others,
        within: smaller.then_some([longer, longer]),
        whole: false,
    };
    let args = ["-auto-orient", "-resize", &format!("{width}x{height}!")];
    let what = format!("{longer} px");
    copy(work, path, reading, &args, &what).map(Some)
}

/// A copy of a part of the picture at `path`.
fn crop(work: &Work<'_>, path: &Path, area: Area) -> io::Result<Place> {
    let size = magick::size(work.tools, work.state, Picture::open(path)?)?;
    let [x, y, width, height] = area
        .pixels(size)
        .ok_or_else(|| io::Error::other("what is left would be too small"))?;
    let part = format!("{width}x{height}+{x}+{y}");
    let args = ["-auto-orient", "-crop", &part, "+repage"];
    copy(work, path, Reading::default(), &args, "cropped")
}

/// Makes "photo (what).jpg" from the picture "photo.jpg" at `path`.
fn copy(
    work: &Work<'_>,
    path: &Path,
    reading: Reading,
    args: &[&str],
    what: &str,
) -> io::Result<Place> {
    let format = format(path).ok_or_else(unknown)?;
    let picture = open(path)?;
    let from = Place::new(path)?;
    let name = named(from.name(), what);
    let stage = Stage::new(&from, &name)?;
    let part = stage.place("new");
    let to = create(&part)?;
    let rights = std::fs::metadata(path)?.permissions();
    magick::write(work.tools, work.state, picture, reading, args, (format, to))?;
    std::fs::set_permissions(part.path(), rights)?;
    landing::beside(&part, &from, &name)
}

pub(crate) fn create(part: &Place) -> io::Result<File> {
    part.folder().new_file(part.name())
}

fn unknown() -> io::Error {
    io::Error::other("this kind of picture can't be written")
}

/// "photo (1920 px).jpg" for "photo.jpg" and "1920 px".
fn named(name: &OsStr, what: &str) -> OsString {
    let bytes = name.as_encoded_bytes();
    let (stem, ending) = bytes.split_at(number_at(bytes));
    from_bytes([stem, format!(" ({what})").as_bytes(), ending].concat())
}
