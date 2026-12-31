//! One compressed file without a tar inside, which is shown as an archive of it: "server.log.gz".
//! Programs undo the compression, except that of a .gz where there is no `bsdcat`, which is undone here.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use maia_base::files::read_exact_at;
use maia_base::tool::{NOWHERE, Tool, Tools};
use maia_base::work::Cancel;
use maia_base::{Sockets, Wake};

use super::names::{PRESSED, Pressed, ends, stem};
use super::pour::{Gunzip, Room, pour, stopped};
use super::programs::{complaint, missing, seven};
use super::{Item, Listing, answer_or, run};
use crate::job::program::Program;
use crate::job::state::State;
use crate::sys::archives;

/// How long the length of one is worked out before it is left unknown.
const LONGEST_COUNT: Duration = Duration::from_secs(20);
/// The shortest .gz there is: how it begins and ends, with nothing in it.
const SHORTEST: u64 = 18;

/// A program that writes to its output what is in `archive`, which is pressed so, and what it gets
/// as its input. Of the name it is told nothing, as some take only those that the person's language
/// has letters for; 7z takes all.
pub(super) fn program(
    tools: &Tools,
    archive: &Path,
    pressed: Option<&Pressed>,
) -> io::Result<(Tool, File)> {
    let file = File::open(archive)?;
    if let Ok(tool) = tools.tool("bsdcat") {
        return Ok((tool, file));
    }
    if let Some(tool) = pressed.and_then(|it| tools.tool(it.program).ok()) {
        return Ok((tool.arg("-dc"), file));
    }
    let needs = format!("Opening this archive needs {}", archives::UNPACKER);
    let tool = seven(tools).map_err(|_| missing(&needs))?;
    let tool = tool.args(["e", "-so", "-bsp0", "--"]).arg(archive);
    Ok((tool, file))
}

/// Whether it is undone here: a .gz without `bsdcat`. The `gzip` of some systems says of a file with
/// something after it only that it failed, as it does of one that is damaged.
fn is_own(tools: &Tools, pressed: Option<&Pressed>) -> bool {
    pressed.is_some_and(is_gzip) && !tools.have("bsdcat")
}

fn is_gzip(pressed: &Pressed) -> bool {
    pressed.program == "gzip"
}

/// How the one file `archive` is pressed, by its name.
fn pressed(archive: &Path) -> Option<&'static Pressed> {
    let name = archive.file_name().unwrap_or_default();
    PRESSED.iter().find(|it| ends(name, it.ending))
}

/// Undoes the compression of the .gz `archive`, with its check at the end.
fn undo(
    archive: &Path,
    state: &State,
    to: &mut impl Write,
    each: impl FnMut(u64) -> io::Result<()>,
) -> io::Result<u64> {
    let file = File::open(archive)?;
    let mut from = Gunzip::new(file, state)?;
    pour(state, &mut from, to, each).map_err(|error| stopped(state, error))
}

/// The one file that is in `archive`.
pub(super) fn list(tools: &Tools, archive: &Path, cancel: &Cancel) -> io::Result<Listing> {
    let about = fs::metadata(archive)?;
    let name = archive.file_name().unwrap_or_default();
    let pressed = pressed(archive);
    let size = if pressed.is_some_and(is_gzip) && about.len() >= SHORTEST {
        // It ends with its length, of which four bytes are kept.
        let mut length = [0; 4];
        read_exact_at(&File::open(archive)?, &mut length, about.len() - 4)?;
        let length = u64::from(u32::from_le_bytes(length));
        can_be(length, about.len()).then_some(length)
    } else if is_own(tools, pressed) {
        // Too short to be one, which is said.
        let state = State::cancelled_by(Wake::none(), cancel);
        Some(undo(archive, &state, &mut io::sink(), |_| Ok(()))?)
    } else {
        count(program(tools, archive, pressed)?, cancel)?
    };
    Ok(Listing::new(vec![Item {
        path: stem(name).into(),
        folder: false,
        link: false,
        size,
        modified: about.modified().ok(),
        same_as: None,
        dot: false,
    }]))
}

/// Whether so many bytes can be `pressed` to that. Often they cannot when it takes more than four
/// bytes to say how many they are, or when something else is at the end of the file.
fn can_be(length: u64, pressed: u64) -> bool {
    /// How much smaller the best of all cases gets.
    const MOST: u64 = 1032;
    /// What there is around it: how it begins, with the name of the file, and how it ends.
    const AROUND: u64 = 300;
    // What cannot be made smaller gets a little larger.
    let least = pressed - pressed / 1000;
    length.saturating_add(AROUND) >= least && length <= pressed.saturating_mul(MOST)
}

/// How much a program writes, without keeping it. `None` when that takes long.
fn count((tool, file): (Tool, File), cancel: &Cancel) -> io::Result<Option<u64>> {
    let tool = tool.cancel(cancel).confined(NOWHERE, Sockets::None);
    let mut running = tool.start(file.into(), Stdio::piped(), Stdio::null())?;
    let Some(mut out) = running.child.stdout.take() else {
        return Ok(None);
    };
    let begun = Instant::now();
    let mut chunk = vec![0; 256 << 10];
    let mut size = 0;
    loop {
        match out.read(&mut chunk)? {
            0 => break,
            read => size += read as u64,
        }
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if begun.elapsed() > LONGEST_COUNT {
            return Ok(None);
        }
    }
    if running.child.wait()?.success() {
        Ok(Some(size))
    } else {
        Err(complaint("It is not a compressed file", None))
    }
}

/// The bytes in it, which may be `most`.
pub(super) fn read(
    tools: &Tools,
    archive: &Path,
    most: usize,
    cancel: &Cancel,
) -> io::Result<Vec<u8>> {
    let pressed = pressed(archive);
    if !is_own(tools, pressed) {
        let (tool, file) = program(tools, archive, pressed)?;
        return answer_or(run(tool.input_file(file), None, most, cancel)?, None);
    }
    let state = State::cancelled_by(Wake::none(), cancel);
    let (mut bytes, mut left) = (Vec::new(), most as u64);
    undo(archive, &state, &mut bytes, |more| {
        left = left.checked_sub(more).ok_or(io::ErrorKind::FileTooLarge)?;
        Ok(())
    })?;
    Ok(bytes)
}

/// Writes the file in it to the new file `to`. What is read of the archive counts as bytes done.
pub(super) fn unpack(tools: &Tools, state: &State, archive: &Path, to: &Path) -> io::Result<()> {
    let pressed = pressed(archive);
    if is_own(tools, pressed) {
        let mut room = Room::beside(to.parent().unwrap_or(to));
        let mut made = File::create_new(to)?;
        return undo(archive, state, &mut made, |more| room.take(more)).map(drop);
    }
    let (tool, file) = program(tools, archive, pressed)?;
    let made = File::create_new(to)?;
    let tool = tool.confined(NOWHERE, Sockets::None);
    let (from, size) = (state.bytes.get().done, file.metadata()?.len());
    let program = Program::new(state, tool).reads(from, size);
    let program = program.input(file).output(made);
    let ended = program.run(|_| false)?;
    if ended.ok {
        Ok(())
    } else {
        Err(complaint(&ended.complaint, None))
    }
}
