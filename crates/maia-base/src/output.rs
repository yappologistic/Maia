//! The program's own output, for what it is asked on the command line.

use std::fs::{File, OpenOptions};
use std::io;

/// Takes the output away from the program: what is written to the file goes where the output did,
/// and what programs started from here on inherit leads nowhere.
///
/// Whoever reads the output reads until everyone who can write to it has gone. A program that
/// was started and is still running would keep it waiting.
pub fn take() -> io::Result<File> {
    let output = rustix::io::fcntl_dupfd_cloexec(rustix::stdio::stdout(), 3)?;
    let nowhere = OpenOptions::new().write(true).open("/dev/null")?;
    rustix::stdio::dup2_stdout(&nowhere)?;
    Ok(output.into())
}
