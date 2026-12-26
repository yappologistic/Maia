//! `ffmpeg` and `ffprobe`, which know sound and video.

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::time::Duration;

use maia_base::Sockets;
use maia_base::tool::{NOWHERE, Tool, Tools};
use maia_base::work::Cancel;

use crate::job::program::{Program, Said};
use crate::job::state::State;

/// The longest a look into a file may take.
const LOOK: Duration = Duration::from_secs(20);
/// The most a look into a file may say; a song can hold the words of it several times.
const MOST_SAID: usize = 16 << 20;

/// How it is told of a file: not to be taken for an address or an option. The path is absolute.
pub(crate) fn file(path: &Path) -> OsString {
    let mut arg = OsString::from("file:");
    arg.push(path);
    arg
}

/// `ffmpeg` up to its inputs. A file that names others, as playlists do, may not lead it to the
/// network, and it writes only to `into`, a folder.
pub(crate) fn ffmpeg(tools: &Tools, into: &Path) -> io::Result<Tool> {
    let tool = quiet(tools)?.confined([into], Sockets::None);
    Ok(tool.args(["-progress", "pipe:1"]))
}

/// The same for one that writes only to its output.
pub(crate) fn listing(tools: &Tools) -> io::Result<Tool> {
    Ok(quiet(tools)?.confined(NOWHERE, Sockets::None))
}

fn quiet(tools: &Tools) -> io::Result<Tool> {
    let quiet = ["-nostdin", "-hide_banner", "-nostats", "-loglevel", "error"];
    let local = ["-protocol_whitelist", "file,pipe"];
    Ok(tools.tool("ffmpeg")?.args(quiet).args(local))
}

/// Runs it for a job. With the seconds that `length` its result is long, what it has written
/// tells how far it is.
pub(crate) fn run(program: Program<'_>, state: &State, length: Option<f64>) -> io::Result<()> {
    let ended = program.run(|said| {
        if let Said::Out(line) = said
            && let Some(length) = length
            && let Some(seconds) = seconds_done(line)
        {
            state.within(Some((seconds / length) as f32));
        }
        false
    })?;
    if ended.ok {
        Ok(())
    } else {
        Err(io::Error::other(complaint(&ended.complaint)))
    }
}

/// The seconds that a line of `-progress` says are written.
fn seconds_done(line: &[u8]) -> Option<f64> {
    let line = str::from_utf8(line).ok()?;
    let done = line.strip_prefix("out_time_us=")?;
    done.trim()
        .parse::<u64>()
        .ok()
        .map(|done| done as f64 / 1e6)
}

/// The first complaint names the cause; "Conversion failed!" comes last. Which part of ffmpeg
/// says it ("[libx264 @ 0x…]") says nothing to a person.
fn complaint(said: &str) -> &str {
    let first = said.lines().map(str::trim).find(|line| !line.is_empty());
    let first = first.unwrap_or("ffmpeg gave no reason");
    match first
        .strip_prefix('[')
        .and_then(|line| line.split_once("] "))
    {
        Some((_, reason)) => reason,
        None => first,
    }
}

/// What `ffprobe` says about the file at `path`, asked for `what`.
pub(crate) fn probe(
    tools: &Tools,
    path: &Path,
    what: [&str; 4],
    cancel: &Cancel,
) -> io::Result<String> {
    let tool = tools.tool("ffprobe")?;
    let tool = tool.args(["-v", "error", "-protocol_whitelist", "file"]);
    let tool = tool.args(what).arg(file(path)).cancel(cancel);
    let tool = tool.confined(NOWHERE, Sockets::None);
    let answer = tool.timeout(LOOK).most_output(MOST_SAID).run()?;
    if answer.ok() {
        return Ok(answer.text());
    }
    Err(io::Error::other(complaint(&answer.complaint).to_owned()))
}

/// How many seconds the file at `path` plays, when that can be told.
pub(crate) fn length(tools: &Tools, path: &Path, cancel: &Cancel) -> Option<f64> {
    let what = ["-show_entries", "format=duration", "-of", "csv=p=0"];
    let said = probe(tools, path, what, cancel).ok()?;
    let length = said.trim().parse::<f64>().ok()?;
    (length.is_finite() && length > 0.0).then_some(length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_says_is_understood() {
        assert_eq!(seconds_done(b"out_time_us=1500000"), Some(1.5));
        for other in [&b"progress=continue"[..], b"out_time_us=N/A", b"\xff"] {
            assert_eq!(seconds_done(other), None);
        }
        let said = "\n[mov,mp4 @ 0x55] moov atom not found\nConversion failed!\n";
        assert_eq!(complaint(said), "moov atom not found");
        assert_eq!(complaint("x.mp3: Invalid data"), "x.mp3: Invalid data");
        assert_eq!(complaint(" \n"), "ffmpeg gave no reason");
    }
}
