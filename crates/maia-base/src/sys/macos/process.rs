use std::fs::OpenOptions;
use std::io::{self, Seek, Write};
use std::os::fd::{AsRawFd, BorrowedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};

pub(crate) use super::super::unix::process::{Group, on_its_own};
use super::super::unix::process::{keep_open, own_session};

/// Prepares a program that is ended with us. The system has no way to do that when we crash.
pub(crate) fn ends_with_us(command: &mut Command, _gently: bool) {
    own_session(command);
}

/// Bytes a program has read. The system counts only those that came from a disk.
pub(crate) fn bytes_read(_: &Child, _: &Group) -> Option<u64> {
    None
}

/// The end of a program. Nothing wakes for it, so it is looked at every now and then.
#[derive(Debug)]
pub(crate) struct End;

impl End {
    pub(crate) fn of(_: &Child) -> Self {
        Self
    }

    #[expect(clippy::unused_self, reason = "on other systems it is asked for")]
    pub(crate) fn wakes(&self) -> Option<BorrowedFd<'_>> {
        None
    }
}

/// What a program is given besides its arguments lives in the command here.
#[derive(Debug)]
pub(crate) struct Given;

impl Given {
    /// Gives `command` a file that holds `bytes`, as its next argument. Its name is taken away at
    /// once, so nobody else finds it.
    pub(crate) fn to(command: &mut Command, bytes: &[u8]) -> io::Result<Self> {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("maia-{}-{number}.list", std::process::id());
        let path = std::env::temp_dir().join(name);
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        std::fs::remove_file(path)?;
        file.write_all(bytes)?;
        // Whoever opens it by its number goes on where we stopped.
        file.rewind()?;
        command.arg(format!("/dev/fd/{}", file.as_raw_fd()));
        keep_open(command, file.into());
        Ok(Self)
    }
}
