//! Writing tags: into a new file beside the old one, which then goes to the trash.

use std::fs::File;
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use maia_base::files::open_plain;
use maia_base::work::lock;

use super::{Changes, Cover, ending, id3, ogg};
use crate::ffmpeg::{self, ffmpeg, file};
use crate::job::Work;
use crate::job::program::{Program, Said};
use crate::landing::Old;
use crate::place::Place;
use crate::renew::Renewal;
use crate::side_by_side::{at_once, each};
use crate::stage::Stage;

/// How the tags of a kind of file are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum How {
    Ogg,
    Mp3,
    /// By `ffmpeg` alone, which has this name for the kind.
    Whole(&'static str),
}

impl How {
    /// That of the files with this extension.
    pub(super) fn of(ending: &str) -> Option<Self> {
        Some(match ending {
            "mp3" => Self::Mp3,
            "flac" => Self::Whole("flac"),
            "m4a" => Self::Whole("ipod"),
            "opus" | "ogg" | "oga" => Self::Ogg,
            _ => return None,
        })
    }
}

/// Changes the tags of `files`, for a job.
pub(crate) fn write(work: &Work<'_>, files: &[PathBuf], changes: &Changes) {
    let one = |path: &PathBuf| write_one(work, path, changes).map(|old| (path.clone(), old));
    let done = each(work, files, at_once(files.len()), PathBuf::as_path, one);
    let mut ledger = lock(&work.state.ledger);
    for (path, old) in done {
        ledger.touched.push(path);
        if let Old::Trashed(item) = old {
            ledger.replaced.push(item.original);
        }
    }
}

fn write_one(work: &Work<'_>, path: &Path, changes: &Changes) -> io::Result<Old> {
    let how = How::of(&ending(path))
        .ok_or_else(|| io::Error::other("tags can't be written into this kind of file"))?;
    let renewal = Renewal::of(path)?;
    let stage = Stage::new(&renewal.target, renewal.target.name())?;
    let part = stage.place("new");
    match how {
        How::Ogg => {
            let mut old = BufReader::new(File::open(renewal.path())?);
            let mut new = BufWriter::new(File::create_new(part.path())?);
            ogg::write(&mut old, &mut new, &changes.tags, &|| work.state.check())?;
            new.flush()?;
        }
        How::Mp3 => {
            let tagged = stage.place("tagged");
            by_ffmpeg(work, renewal.path(), changes, "mp3", &tagged)?;
            let (tagged, old) = (File::open(tagged.path())?, File::open(renewal.path())?);
            id3::join(&tagged, &old, &mut File::create_new(part.path())?)?;
        }
        How::Whole(format) => {
            by_ffmpeg(work, renewal.path(), changes, format, &part)?;
            if sound(work, renewal.path())? != sound(work, &part.path())? {
                return Err(io::Error::other(
                    "ffmpeg would have changed the sound too, so it stays as it was",
                ));
            }
        }
    }
    renewal.finish(&part, work)
}

/// Has `ffmpeg` write the file at `path` with the changes to `part`, as the kind `format`.
fn by_ffmpeg(
    work: &Work<'_>,
    path: &Path,
    changes: &Changes,
    format: &str,
    part: &Place,
) -> io::Result<()> {
    let tool = ffmpeg(work.tools, part.folder_path())?;
    let mut tool = tool.arg("-i").arg(file(path));
    let mut picture = None;
    tool = match &changes.cover {
        Cover::Keep => tool.args(["-map", "0", "-c", "copy"]),
        Cover::Remove => tool.args(["-map", "0:a", "-c", "copy"]),
        Cover::Set(path) => {
            // By its content, as a name such as "50%d.jpg" would stand for many files.
            let open = open_plain(path);
            picture = Some(open.ok_or_else(|| io::Error::other("the cover can't be read"))?);
            let tool = tool.args(["-i", "pipe:0", "-map", "0:a", "-map", "1", "-c", "copy"]);
            tool.args(["-disposition:v:0", "attached_pic"])
        }
    };
    for (tag, value) in &changes.tags {
        tool = tool.arg("-metadata").arg(format!("{}={value}", tag.key()));
    }
    if format == "mp3" {
        // The version every player knows.
        tool = tool.args(["-id3v2_version", "3"]);
    }
    let tool = tool.args(["-f", format]).arg(file(&part.path()));
    let mut program = Program::new(work.state, tool);
    if let Some(picture) = picture {
        program = program.input(picture);
    }
    ffmpeg::run(program, work.state, None)?;
    if part.look()?.size == 0 {
        return Err(io::Error::other("ffmpeg wrote nothing"));
    }
    Ok(())
}

/// What tells the sound of a file from another: all that is in it, as it is stored.
fn sound(work: &Work<'_>, path: &Path) -> io::Result<u64> {
    let tool = ffmpeg::listing(work.tools)?
        .arg("-i")
        .arg(file(path))
        .args(["-map", "0:a", "-c", "copy", "-f", "framehash", "-"]);
    let mut hash = DefaultHasher::new();
    let ended = Program::new(work.state, tool).run(|said| {
        if let Said::Out(line) = said
            && !line.starts_with(b"#")
        {
            // "0, 128, 128, 576, 60, 8b0f…": the track, two times, how long, its bytes, its hash.
            // The times may be counted anew, and after those may be what else is known of it.
            for part in line.split(|byte| *byte == b',').take(6).skip(4) {
                hash.write(part.trim_ascii());
            }
        }
        false
    })?;
    if ended.ok {
        Ok(hash.finish())
    } else {
        Err(io::Error::other("ffmpeg can't read it"))
    }
}
