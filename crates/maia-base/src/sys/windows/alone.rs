//! Being the only one that does something, among all the programs that one person runs in a session.

use std::io;
use std::marker::PhantomData;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{
    CreateMutexExW, MUTEX_MODIFY_STATE, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE,
    WaitForSingleObject,
};
use windows::core::HSTRING;

use super::wide::error;

/// The right to do it, until this goes or the program ends. It belongs to the thread that got it.
#[derive(Debug)]
pub struct Alone {
    mutex: OwnedHandle,
    here: PhantomData<*const ()>,
}

impl Alone {
    /// Waits until nobody else has what is called `name`, for `patience` at most. `None` when
    /// somebody has it still.
    pub fn within(name: &str, patience: Duration) -> io::Result<Option<Self>> {
        let name = HSTRING::from(format!(r"Local\{name}"));
        // No more than is needed, for one that an administrator made gives others no more.
        let rights = (SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE).0;
        // SAFETY: the name lives through the call.
        let mutex = unsafe { CreateMutexExW(None, &name, 0, rights) }.map_err(|why| error(&why))?;
        // SAFETY: the call succeeded, so this is an open handle that nobody else closes.
        let mutex = unsafe { OwnedHandle::from_raw_handle(mutex.0) };
        let wait = u32::try_from(patience.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: the handle is open.
        match unsafe { WaitForSingleObject(HANDLE(mutex.as_raw_handle()), wait) } {
            // Whoever had it may have ended without giving it back.
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Some(Self {
                mutex,
                here: PhantomData,
            })),
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        // SAFETY: the handle is open, and this thread has the right: it does not leave the thread.
        let _ = unsafe { ReleaseMutex(HANDLE(self.mutex.as_raw_handle())) };
    }
}

#[cfg(test)]
mod tests {
    use std::mem::ManuallyDrop;
    use std::sync::mpsc::channel;
    use std::thread;

    use super::*;

    #[test]
    fn only_one_has_it_at_a_time_and_waiting_ends() {
        let name = format!("maia-test-alone-{}", std::process::id());
        let ask = |patience| Alone::within(&name, Duration::from_millis(patience)).unwrap();
        thread::scope(|scope| {
            let (has, had) = channel();
            let (go, went) = channel::<()>();
            let name = &name;
            scope.spawn(move || {
                let alone = Alone::within(name, Duration::ZERO).unwrap();
                has.send(alone.is_some()).unwrap();
                went.recv().unwrap();
                drop(alone);
                has.send(true).unwrap();
                // Kept until the thread ends without giving it back.
                went.recv().unwrap();
                let alone = Alone::within(name, Duration::from_mins(1)).unwrap();
                let _kept = ManuallyDrop::new(alone);
                has.send(true).unwrap();
            });
            assert!(had.recv().unwrap());
            assert!(ask(50).is_none());
            go.send(()).unwrap();
            assert!(had.recv().unwrap());
            assert!(ask(0).is_some());
            go.send(()).unwrap();
            assert!(had.recv().unwrap());
            assert!(ask(60_000).is_some());
        });
    }
}
