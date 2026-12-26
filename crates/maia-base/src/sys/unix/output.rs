use std::fs::{File, OpenOptions};
use std::io;

pub(crate) fn take() -> io::Result<File> {
    let output = rustix::io::fcntl_dupfd_cloexec(rustix::stdio::stdout(), 3)?;
    let nowhere = OpenOptions::new().write(true).open("/dev/null")?;
    rustix::stdio::dup2_stdout(&nowhere)?;
    Ok(output.into())
}

pub(crate) fn show() {}
