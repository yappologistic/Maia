//! A named pipe by which the programs of one person, in one session, reach the one that listens.
//!
//! A message is its length in four bytes and then itself. The answer is `ok` or `no`.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL,
    INVALID_HANDLE_VALUE, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
    PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, PeekNamedPipe,
    WaitNamedPipeW,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::{HSTRING, PWSTR};

use super::wide::{error, pointer, text};

/// How often the pipe is looked at while the other side takes its time.
const LOOK: Duration = Duration::from_millis(2);
/// Bytes the pipe holds for either side.
const ROOM: u32 = 64 << 10;

/// Where the program `name` listens for this person in this session. Every person has a pipe of
/// a name of their own.
pub fn place(name: &str) -> PathBuf {
    let mut session = 0;
    // SAFETY: it writes a number into a live local.
    let _ = unsafe { ProcessIdToSessionId(std::process::id(), &raw mut session) };
    let person = person().unwrap_or_default();
    PathBuf::from(format!(r"\\.\pipe\{name}-{person}-{session}"))
}

/// The number of whoever runs this program, `S-1-5-21-…`.
fn person() -> io::Result<String> {
    // SAFETY: it takes nothing, and what it gives needs no closing.
    whose(unsafe { GetCurrentProcess() })
}

/// The number of whoever runs a program. `process` is open.
fn whose(process: HANDLE) -> io::Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: the caller says that the process is open; the token goes into a live local.
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }.map_err(|why| error(&why))?;
    // SAFETY: the call succeeded, so this is an open handle that nobody else closes.
    let token = unsafe { OwnedHandle::from_raw_handle(token.0) };
    // Words, so that the structure at its start lies as it has to. The number it leads to is
    // behind it in the same room, 68 bytes at most.
    let mut room = [0_u64; 32];
    let mut length = 0;
    // SAFETY: the token is open, and at most the size of the room is written into it.
    unsafe {
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            Some(room.as_mut_ptr().cast()),
            size_of_val(&room) as u32,
            &raw mut length,
        )
    }
    .map_err(|why| error(&why))?;
    // SAFETY: the call succeeded, so the room starts with this structure; it is aligned for it.
    let user = unsafe { room.as_ptr().cast::<TOKEN_USER>().read() };
    let mut words = PWSTR::null();
    // SAFETY: the number lies in the room, which lives until the end of this function.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &raw mut words) }.map_err(|why| error(&why))?;
    // SAFETY: the call succeeded, so this is a text with a nul at its end, and ours to free.
    let person = unsafe { words.to_string() };
    // SAFETY: as above; it is not used again.
    unsafe { LocalFree(Some(HLOCAL(words.0.cast()))) };
    person.map_err(io::Error::other)
}

/// Whether the program that listens at the other end of the pipe is run by this person. Then it
/// may also bring its window forward, which is this program's right as the one just started.
fn is_ours(pipe: &File) -> bool {
    let mut listener = 0;
    // SAFETY: the pipe is open, and the number goes into a live local.
    let asked =
        unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &raw mut listener) };
    if asked.is_err() {
        return false;
    }
    // SAFETY: it takes no pointer.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, listener) };
    let Ok(process) = process else {
        return false;
    };
    // SAFETY: the call succeeded, so this is an open handle that nobody else closes.
    let owned = unsafe { OwnedHandle::from_raw_handle(process.0) };
    let is_ours = match (whose(HANDLE(owned.as_raw_handle())), person()) {
        (Ok(theirs), Ok(own)) => theirs == own,
        _ => false,
    };
    if is_ours {
        // SAFETY: it takes a number. Without the right to give, nothing happens.
        let _ = unsafe { AllowSetForegroundWindow(listener) };
    }
    is_ours
}

/// Says `message` to who listens at `place`; whether it was taken. An error when nobody listens,
/// or not within `patience`.
pub fn say(place: &Path, message: &[u8], patience: Duration) -> io::Result<bool> {
    let (tell, told) = sync_channel(1);
    let (place, message) = (place.to_owned(), message.to_vec());
    // Whoever does not read keeps a writer waiting for good, so another thread does that.
    crate::work::start("door", move || {
        let _ = tell.send(ask(&place, &message, patience));
    })
    .ok_or(io::ErrorKind::OutOfMemory)?;
    told.recv_timeout(patience)
        .map_err(|_| io::ErrorKind::TimedOut)?
}

fn ask(place: &Path, message: &[u8], patience: Duration) -> io::Result<bool> {
    let open = || {
        OpenOptions::new()
            .read(true)
            .write(true)
            // Whoever listens learns who asks, and cannot act in their name.
            .security_qos_flags(SECURITY_IDENTIFICATION.0)
            .open(place)
    };
    let mut pipe = match open() {
        Err(busy) if busy.raw_os_error() == Some(ERROR_PIPE_BUSY.0.cast_signed()) => {
            let name = text(place.as_os_str())?;
            // SAFETY: the text lives until the call is back.
            let _ = unsafe { WaitNamedPipeW(pointer(&name), patience.as_millis() as u32) };
            open()?
        }
        pipe => pipe?,
    };
    if !is_ours(&pipe) {
        return Ok(false);
    }
    let length = u32::try_from(message.len()).map_err(|_| io::ErrorKind::FileTooLarge)?;
    pipe.write_all(&length.to_le_bytes())?;
    pipe.write_all(message)?;
    let mut answer = [0; 2];
    pipe.read_exact(&mut answer)?;
    Ok(answer == *b"ok")
}

/// The right to be the one that listens at a place. It ends when this is dropped, and with the
/// program, however that ends.
#[derive(Debug)]
pub struct Listener(File);

/// Becomes the one that listens at `place`; `None` while another does.
pub fn claim(place: &Path) -> io::Result<Option<Listener>> {
    /// Who may do what, freed when the pipe is made.
    struct Rules(PSECURITY_DESCRIPTOR);

    impl Drop for Rules {
        fn drop(&mut self) {
            // SAFETY: it came from the call that says to free it so, and is freed once.
            unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
        }
    }

    // Everything for this person, nothing for anybody else, and nothing taken over from above.
    let rules = HSTRING::from(format!("D:P(A;;GA;;;{})", person()?));
    let mut made = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the text lives until the call is back, which writes where the rules are.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            pointer(&rules),
            1,
            &raw mut made,
            None,
        )
    }
    .map_err(|why| error(&why))?;
    let rules = Rules(made);
    let about = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: rules.0.0,
        ..SECURITY_ATTRIBUTES::default()
    };
    let name = text(place.as_os_str())?;
    // SAFETY: the name and the rules live until the call is back.
    let pipe = unsafe {
        CreateNamedPipeW(
            pointer(&name),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            ROOM,
            ROOM,
            0,
            Some(&raw const about),
        )
    };
    if pipe == INVALID_HANDLE_VALUE {
        let why = io::Error::last_os_error();
        let taken = [ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY].map(|code| Some(code.0.cast_signed()));
        return if taken.contains(&why.raw_os_error()) {
            Ok(None)
        } else {
            Err(why)
        };
    }
    // SAFETY: the call succeeded, so this is an open handle that nobody else closes.
    let pipe = unsafe { OwnedHandle::from_raw_handle(pipe.0) };
    Ok(Some(Listener(pipe.into())))
}

impl Listener {
    /// Has `take` answer each message of at most `longest` bytes that comes whole within
    /// `patience`, for as long as the program runs.
    pub fn answer(&self, longest: usize, patience: Duration, mut take: impl FnMut(&[u8]) -> bool) {
        let pipe = HANDLE(self.0.as_raw_handle());
        loop {
            // SAFETY: the pipe is open. The call waits until somebody calls.
            let called = unsafe { ConnectNamedPipe(pipe, None) };
            let here = called.is_ok()
                || called.is_err_and(|why| why.code() == ERROR_PIPE_CONNECTED.to_hresult());
            if here {
                // One that did not finish its request is no reason to stop.
                let _ = self.one(longest, patience, &mut take);
            } else {
                // Not a loop to spin in.
                std::thread::sleep(Duration::from_millis(100));
            }
            // SAFETY: the pipe is open.
            let _ = unsafe { DisconnectNamedPipe(pipe) };
        }
    }

    fn one(
        &self,
        longest: usize,
        patience: Duration,
        take: &mut impl FnMut(&[u8]) -> bool,
    ) -> io::Result<()> {
        let until = Instant::now() + patience;
        let length = self.read(4, until)?;
        let length = length.try_into().map_or(0, u32::from_le_bytes) as usize;
        if length > longest {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let message = self.read(length, until)?;
        (&self.0).write_all(if take(&message) { b"ok" } else { b"no" })?;
        // The answer is lost when the pipe is taken from them before they have read it.
        let until = Instant::now() + patience;
        while Instant::now() < until && self.waiting().is_ok() {
            std::thread::sleep(LOOK);
        }
        Ok(())
    }

    /// Bytes that wait to be read; an error once the other side is gone.
    fn waiting(&self) -> io::Result<usize> {
        let mut waiting = 0;
        let pipe = HANDLE(self.0.as_raw_handle());
        // SAFETY: the pipe is open, nothing is read from it, and the count is a live local.
        unsafe { PeekNamedPipe(pipe, None, 0, None, Some(&raw mut waiting), None) }
            .map_err(|why| error(&why))?;
        Ok(waiting as usize)
    }

    /// The next `length` bytes.
    fn read(&self, length: usize, until: Instant) -> io::Result<Vec<u8>> {
        let mut all = Vec::new();
        while all.len() < length {
            let waiting = self.waiting()?.min(length - all.len());
            if waiting > 0 {
                (&self.0).take(waiting as u64).read_to_end(&mut all)?;
            } else if Instant::now() >= until {
                return Err(io::ErrorKind::TimedOut.into());
            } else {
                std::thread::sleep(LOOK);
            }
        }
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATIENCE: Duration = Duration::from_secs(2);

    #[test]
    fn messages_are_answered_and_silence_keeps_nobody_out() {
        let place = place("maia-test-door");
        assert_eq!(
            say(&place, b"x", PATIENCE).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        let listener = claim(&place).unwrap().unwrap();
        assert!(claim(&place).unwrap().is_none(), "there is one already");
        crate::work::start("listener", move || {
            listener.answer(1 << 20, Duration::from_millis(300), |message| {
                message.first() == Some(&b'y')
            });
        });
        let silent = OpenOptions::new().write(true).open(&place).unwrap();
        (&silent).write_all(&9_u32.to_le_bytes()).unwrap();
        assert!(say(&place, b"yes", PATIENCE).unwrap());
        assert!(!say(&place, b"no", PATIENCE).unwrap());
        assert!(
            say(&place, &vec![b'y'; 1 << 20], PATIENCE).unwrap(),
            "a long one"
        );
        assert!(
            say(&place, &vec![b'y'; (1 << 20) + 1], PATIENCE).is_err(),
            "too long"
        );
        assert!(say(&place, b"y", PATIENCE).unwrap(), "it goes on");
    }

    #[test]
    fn a_place_is_of_one_person() {
        let person = person().unwrap();
        assert!(person.starts_with("S-1-") && place("x").to_string_lossy().contains(&person));
    }
}
