//! Music tags: title, artist, album, album artist, track, year, genre and the cover of a sound
//! file. `ffprobe` reads them. `ffmpeg` writes them, but for those of an Ogg, and never the sound.

mod id3;
mod ogg;
mod tags;
#[cfg(test)]
mod tests;
mod write;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use maia_base::names::extension_at;
use maia_base::paths;
use maia_base::tool::Tools;
use maia_base::work::{Cancel, lock, threads};

pub use self::tags::{Changes, Cover, Tag, Tags, changes, shared};
pub(crate) use self::write::write;
use crate::crew::share;
use crate::ffmpeg;

/// The extension of a path in small letters.
fn ending(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    let ending = name.get(extension_at(name)..).unwrap_or_default();
    String::from_utf8_lossy(ending).to_lowercase()
}

/// Whether the tags of a file of this name can be written.
pub fn is_taggable(path: &Path) -> bool {
    write::How::of(&ending(path)).is_some()
}

/// Whether a file of this name can hold a cover.
pub fn holds_cover(path: &Path) -> bool {
    matches!(&*ending(path), "mp3" | "flac" | "m4a")
}

/// Whether this can be made a cover.
fn is_picture(path: &Path) -> bool {
    matches!(&*ending(path), "jpg" | "jpeg" | "png")
}

/// What a selection offers to edit: its sound files, and the picture among them that may become
/// their cover. The error says what to select or install instead.
pub fn editable<'a>(
    paths: impl IntoIterator<Item = &'a Path>,
    tools: &Tools,
) -> Result<(Vec<PathBuf>, Option<PathBuf>), &'static str> {
    let wrong = "Select MP3, FLAC, M4A, Ogg or Opus files (and a picture for their cover)";
    let (mut sounds, mut picture) = (Vec::new(), None);
    for path in paths {
        if is_taggable(path) {
            sounds.push(path.to_path_buf());
        } else if is_picture(path) && picture.is_none() {
            picture = Some(path.to_path_buf());
        } else {
            return Err(wrong);
        }
    }
    if sounds.is_empty() {
        Err(wrong)
    } else if !(tools.have("ffmpeg") && tools.have("ffprobe")) {
        Err("Editing tags needs ffmpeg")
    } else {
        Ok((sounds, picture))
    }
}

/// The tags of the file at `path`.
///
/// # Errors
///
/// When it is no sound file, or `ffprobe` is missing.
pub fn read(path: &Path, tools: &Tools, cancel: &Cancel) -> io::Result<Tags> {
    let entries = "format_tags:stream_tags:stream_disposition=attached_pic";
    let what = ["-show_entries", entries, "-of", "flat"];
    let path = paths::whole(path)?;
    ffmpeg::probe(tools, &path, what, cancel).map(|said| Tags::of(&said))
}

/// The tags of each file, several read at once. Blocks, for as long as a process for each takes.
pub fn read_all(files: &[PathBuf], tools: &Tools, cancel: &Cancel) -> Vec<io::Result<Tags>> {
    let read_one = |path: &PathBuf| {
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        read(path, tools, cancel)
    };
    let found = Mutex::new(Vec::new());
    let turns = files.iter().enumerate().collect();
    // Most of it is waiting for a small process to start, so more than there are processors.
    share(2 * threads(16), turns, |(turn, path), _| {
        let tags = read_one(path);
        lock(&found).push((turn, tags));
    });
    let mut found = std::mem::take(&mut *lock(&found));
    found.sort_unstable_by_key(|(turn, _)| *turn);
    found.into_iter().map(|(_, tags)| tags).collect()
}

/// The tags of each thing for [`Batch::set_tags`](crate::rename::Batch::set_tags): none for what
/// is no sound file or can't be read.
pub fn read_for_names(paths: &[PathBuf], tools: &Tools, cancel: &Cancel) -> Vec<Option<Tags>> {
    let sounds = |path: &&PathBuf| {
        is_taggable(path) || matches!(&*ending(path), "wav" | "wma" | "aac" | "aiff" | "aif")
    };
    let files: Vec<PathBuf> = paths.iter().filter(sounds).cloned().collect();
    let mut tags = read_all(&files, tools, cancel).into_iter();
    let of = |path: &PathBuf| sounds(&path).then(|| tags.next()?.ok()).flatten();
    paths.iter().map(of).collect()
}
