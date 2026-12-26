//! Writing tags: into a new file beside the old one, which then goes to the trash.

use std::hash::{DefaultHasher, Hasher};
use std::io;
use std::path::{Path, PathBuf};

use maia_base::files::open_plain;
use maia_base::work::lock;

use super::{Changes, Cover, ending, holds_cover};
use crate::ffmpeg::{self, ffmpeg, file};
use crate::job::Work;
use crate::job::program::{Program, Said};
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
    if part.look()?.size == 0 {
        return Err(io::Error::other("ffmpeg wrote nothing"));
    }
    if sound(work, renewal.path(), format)? != sound(work, &part.path(), format)? {
        return Err(io::Error::other(
            "ffmpeg would have changed the sound too, so it stays as it was",
        ));
    }
    renewal.finish(&part, work)
}

/// What tells the sound of a file from another: all that is in it, as it is stored.
fn sound(work: &Work<'_>, path: &Path, format: &str) -> io::Result<u64> {
    // The first and the last of it are cut by the times there. Other kinds may count them anew.
    let with_times = matches!(format, "ogg" | "opus");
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
            // After those may be what else is known of it, which in an Ogg are the tags.
            let parts = line.split(|byte| *byte == b',').take(6);
            for part in parts.skip(if with_times { 0 } else { 4 }) {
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
