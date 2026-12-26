//! Listening to a running program without ever waiting for it: whichever of its pipes is ready is
//! read or written, so neither side waits for the other.

use std::fmt;
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::process::{Child, ChildStdin};
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::Errno;

use super::super::system::process::End;

/// What can be listened to: the output of a program.
pub trait Pipe: Read + AsFd + Send {}

impl<P: Read + AsFd + Send> Pipe for P {}

fn never_wait(pipe: &impl AsFd) -> io::Result<()> {
    Ok(fcntl_setfl(pipe, fcntl_getfl(pipe)? | OFlags::NONBLOCK)?)
}

/// Our end of a pipe that a program writes to. Reading gives [`io::ErrorKind::WouldBlock`] when
/// it has said nothing new.
pub struct Listener(Box<dyn Pipe>);

impl Listener {
    /// Listens to `pipe` from now on.
    pub fn new(pipe: impl Pipe + 'static) -> io::Result<Self> {
        never_wait(&pipe)?;
        Ok(Self(Box::new(pipe)))
    }
}

impl Read for Listener {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.0.read(into)
    }
}

impl fmt::Debug for Listener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Listener")
    }
}

/// Tells a program what it reads from its input, as it takes it. The input ends with it.
pub struct Teller {
    input: Option<ChildStdin>,
    told: Vec<u8>,
    so_far: usize,
}

impl Teller {
    /// Will tell `told`.
    pub fn new(input: ChildStdin, told: Vec<u8>) -> io::Result<Self> {
        never_wait(&input)?;
        Ok(Self {
            input: Some(input),
            told,
            so_far: 0,
        })
    }

    /// Tells what it takes now.
    pub fn go_on(&mut self) {
        let Some(input) = &mut self.input else { return };
        let left = self.told.get(self.so_far..).unwrap_or_default();
        let told = if left.is_empty() {
            Ok(0)
        } else {
            input.write(left)
        };
        match told {
            Ok(n) if n > 0 => self.so_far += n,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            // All is told, or it stopped listening, which is its right.
            Ok(_) | Err(_) => self.input = None,
        }
    }
}

impl Drop for Teller {
    fn drop(&mut self) {
        // It may have been a password. The hint keeps the write from being optimised away.
        self.told.fill(0);
        std::hint::black_box(&self.told);
    }
}

impl fmt::Debug for Teller {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Teller")
    }
}

/// Knows when a program ends.
#[derive(Debug)]
pub struct Ending {
    end: End,
    /// How long to sleep next, where its end wakes nobody.
    nap: Duration,
}

impl Ending {
    /// The end of `child`.
    pub fn of(child: &Child) -> Self {
        Self {
            end: End::of(child),
            nap: Duration::from_micros(200),
        }
    }
}

/// Sleeps until one of the pipes is ready or the program has ended, and no longer than `nap`.
pub fn wait<'a>(
    teller: Option<&Teller>,
    listeners: impl IntoIterator<Item = &'a Listener>,
    ending: &mut Ending,
    nap: Duration,
) -> io::Result<()> {
    let mut ready = Vec::with_capacity(4);
    if let Some(input) = teller.and_then(|teller| teller.input.as_ref()) {
        ready.push(PollFd::new(input, PollFlags::OUT));
    }
    for listener in listeners {
        ready.push(PollFd::from_borrowed_fd(listener.0.as_fd(), PollFlags::IN));
    }
    let nap = if let Some(end) = ending.end.wakes() {
        ready.push(PollFd::from_borrowed_fd(end, PollFlags::IN));
        nap
    } else {
        // Most programs answer soon, so it is looked at often at first.
        let short = ending.nap;
        ending.nap = (short * 2).min(nap);
        short.min(nap)
    };
    let nap = Timespec::try_from(nap).map_err(io::Error::other)?;
    match poll(&mut ready, Some(&nap)) {
        Ok(_) | Err(Errno::INTR) => Ok(()),
        Err(error) => Err(error.into()),
    }
}
