//! Listening to a running program without ever waiting for it. The system wakes nobody when a
//! pipe has something, so they are looked at every now and then.

use std::fmt;
use std::io::{self, Read, Write};
use std::os::windows::io::{AsHandle, AsRawHandle, OwnedHandle};
use std::process::{Child, ChildStdin};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_BROKEN_PIPE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::Win32::System::Threading::WaitForSingleObject;

use super::wide;

/// The longest between two looks at the pipes.
const LONGEST_LOOK: Duration = Duration::from_millis(4);

/// What can be listened to: the output of a program.
pub trait Pipe: Read + AsHandle + Send {}

impl<P: Read + AsHandle + Send> Pipe for P {}

/// Our end of a pipe that a program writes to. Reading gives [`io::ErrorKind::WouldBlock`] when
/// it has said nothing new.
pub struct Listener(Box<dyn Pipe>);

impl Listener {
    /// Listens to `pipe` from now on.
    pub fn new(pipe: impl Pipe + 'static) -> io::Result<Self> {
        Ok(Self(Box::new(pipe)))
    }

    /// Bytes that wait to be read; `None` once the other end is closed and all was read.
    fn waiting(&self) -> io::Result<Option<usize>> {
        let mut waiting = 0;
        let pipe = HANDLE(self.0.as_handle().as_raw_handle());
        // SAFETY: the pipe is open, nothing is read from it, and the count is a live local.
        let looked = unsafe { PeekNamedPipe(pipe, None, 0, None, Some(&raw mut waiting), None) };
        match looked {
            Ok(()) => Ok(Some(waiting as usize)),
            Err(error) if error.code() == ERROR_BROKEN_PIPE.to_hresult() => Ok(None),
            Err(error) => Err(wide::error(&error)),
        }
    }
}

impl Read for Listener {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        match self.waiting()? {
            None => Ok(0),
            Some(0) => Err(io::ErrorKind::WouldBlock.into()),
            Some(waiting) => {
                let most = waiting.min(into.len());
                self.0.read(into.get_mut(..most).unwrap_or_default())
            }
        }
    }
}

impl fmt::Debug for Listener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Listener")
    }
}

/// Tells a program what it reads from its input, as it takes it. The input ends with it.
#[derive(Debug)]
pub struct Teller;

impl Teller {
    /// Tells `told`, on a thread of its own: writing here waits until it is taken, and ends when
    /// the program does.
    pub fn new(mut input: ChildStdin, mut told: Vec<u8>) -> io::Result<Self> {
        crate::work::start("teller", move || {
            // One that stops listening has the right to.
            let _ = input.write_all(&told);
            // It may have been a password. The hint keeps the write from being optimised away.
            told.fill(0);
            std::hint::black_box(&told);
        });
        Ok(Self)
    }

    /// Nothing to do here: the thread goes on by itself.
    pub fn go_on(&mut self) {}
}

/// Knows when a program ends.
#[derive(Debug)]
pub struct Ending {
    process: Option<OwnedHandle>,
    /// How long to sleep before the next look.
    look: Duration,
}

impl Ending {
    /// The end of `child`.
    pub fn of(child: &Child) -> Self {
        Self {
            process: child.as_handle().try_clone_to_owned().ok(),
            look: Duration::from_micros(200),
        }
    }

    fn is_over(&self) -> bool {
        self.process.as_ref().is_some_and(|process| {
            // SAFETY: the handle is open; asked for no time, it only looks.
            unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), 0) == WAIT_OBJECT_0 }
        })
    }
}

/// Sleeps until one of the pipes is ready or the program has ended, and no longer than `nap`.
pub fn wait<'a>(
    _: Option<&Teller>,
    listeners: impl IntoIterator<Item = &'a Listener>,
    ending: &mut Ending,
    nap: Duration,
) -> io::Result<()> {
    let listeners: Vec<_> = listeners.into_iter().collect();
    let begun = Instant::now();
    while !ending.is_over() {
        for listener in &listeners {
            if listener.waiting()? != Some(0) {
                // One that talks will have more to say soon.
                ending.look = Duration::from_micros(200);
                return Ok(());
            }
        }
        if begun.elapsed() >= nap {
            break;
        }
        std::thread::sleep(ending.look);
        ending.look = (ending.look * 2).min(LONGEST_LOOK);
    }
    Ok(())
}
