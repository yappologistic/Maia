//! Writing tags: into a new file beside the old one, which then goes to the trash.

use std::io;
use std::path::{Path, PathBuf};

use maia_base::files::open_plain;
use maia_base::work::lock;

use super::{Changes, Cover, ending, holds_cover};
use crate::ffmpeg::{self, ffmpeg, file};
use crate::job::Work;
use crate::job::program::Program;
use crate::landing::Old;
use crate::renew::Renewal;
use crate::side_by_side::{at_once, each};
use crate::stage::Stage;

/// `ffmpeg`'s name for the kind of file that has this extension.
pub(super) fn format(ending: &str) -> Option<&'static str> {
    Some(match ending {
        "mp3" => "mp3",
        "flac" => "flac",
        "m4a" => "ipod",
        "opus" => "opus",
        "ogg" | "oga" => "ogg",
        _ => return None,
    })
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
    let ending = ending(path);
    let format = format(&ending)
        .ok_or_else(|| io::Error::other("tags can't be written into this kind of file"))?;
    let renewal = Renewal::of(path)?;
    let stage = Stage::new(&renewal.target, renewal.target.name())?;
    let part = stage.place("new");
    let mut tool = ffmpeg(work.tools, part.folder_path())?
        .arg("-i")
        .arg(file(renewal.path()));
    let cover = if holds_cover(path) {
        &changes.cover
    } else {
        &Cover::Keep
    };
    let mut picture = None;
    tool = match cover {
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
    // Ogg keeps its tags with the sound, not with the file.
    let place = match format {
        "ogg" | "opus" => "-metadata:s:a:0",
        _ => "-metadata",
    };
    for (tag, value) in &changes.tags {
        tool = tool.arg(place).arg(format!("{}={value}", tag.key()));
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
    if part.stat()?.st_size == 0 {
        return Err(io::Error::other("ffmpeg wrote nothing"));
    }
    renewal.finish(&part, work)
}
