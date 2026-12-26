//! Reads what a program prints up to a size, and ends it there.

use std::io::{self, Read};
use std::process::Stdio;
use std::time::{Duration, Instant};

use maia_base::tool::Tool;
use maia_base::work::Cancel;
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use crate::repository::odd;

/// How soon a reader sees that it is no longer wanted.
const GLANCE: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 50_000_000,
};

/// The first `most` bytes that `tool` prints, and whether there was more.
pub(crate) fn beginning(tool: Tool, most: usize, cancel: &Cancel) -> io::Result<(Vec<u8>, bool)> {
    const PATIENCE: Duration = Duration::from_secs(60);
    let mut running = tool.start(Stdio::null(), Stdio::piped(), Stdio::piped())?;
    let out = running.child.stdout.take();
    let mut out = out.ok_or_else(|| odd("git gave no output"))?;
    let begun = Instant::now();
    let mut read = Vec::new();
    let mut chunk = [0; 16 << 10];
    loop {
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if begun.elapsed() > PATIENCE {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "git took too long"));
        }
        let mut wait = [PollFd::new(&out, PollFlags::IN)];
        match poll(&mut wait, Some(&GLANCE)) {
            Ok(0) | Err(rustix::io::Errno::INTR) => continue,
            Ok(_) => {}
            Err(error) => return Err(error.into()),
        }
        let count = out.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        read.extend_from_slice(chunk.get(..count).unwrap_or_default());
        if read.len() > most {
            read.truncate(most);
            return Ok((read, true));
        }
    }
    let mut complaint = String::new();
    if let Some(errors) = running.child.stderr.take() {
        let _ = errors.take(4 << 10).read_to_string(&mut complaint);
    }
    if running.child.wait()?.success() {
        Ok((read, false))
    } else {
        Err(io::Error::other(crate::words::explain(&complaint)))
    }
}
