//! A program on a terminal of its own: a pseudo console of the system, which draws what the
//! programs on it do as text with escape sequences.
//!
//! Its pipes can only be waited at, one at a time. So one thread reads what is printed, one
//! writes what is typed, one waits for the end of the program, and all of them tell the one that
//! waits for news.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::{OsStr, OsString};
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JobObjectBasicAccountingInformation, QueryInformationJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use super::{process, wide};
use crate::InFront;
use crate::tool::Tool;
use crate::work::{self, lock};

/// Bytes kept that nobody has read yet, and bytes of input that the console has not taken. The
/// programs wait while there are more.
const MOST_WAITING: usize = 256 << 10;

/// A terminal with a program on it. Every call can come from any thread, and only
/// [`wait`](Self::wait) waits.
#[derive(Debug)]
pub struct Terminal {
    line: Arc<Line>,
    process: Arc<OwnedHandle>,
    /// The program and what it started. It only counts them: a window that was opened from a
    /// shell stays when the terminal is closed.
    job: Option<OwnedHandle>,
}

/// What the threads of a terminal share.
#[derive(Debug)]
struct Line {
    state: Mutex<State>,
    /// There is something to read, a ring, the end, or room for input.
    news: Condvar,
    /// There is room for output, or nobody wants it any more.
    room: Condvar,
    /// There is input, or there will be none.
    input: Condvar,
    console: Mutex<Option<HPCON>>,
}

#[derive(Debug, Default)]
struct State {
    printed: VecDeque<u8>,
    typed: Vec<u8>,
    rung: bool,
    /// Every program has closed the terminal.
    is_over: bool,
    /// We have.
    is_closed: bool,
}

impl Terminal {
    /// Starts `tool` on a new terminal of `columns` and `rows`.
    pub fn start(tool: Tool, columns: u16, rows: u16) -> io::Result<Self> {
        let Tool { command, .. } = tool;
        let (for_them, typed) = process::pipe()?;
        let (printed, from_them) = process::pipe()?;
        let handle = |end: &dyn AsRawHandle| HANDLE(end.as_raw_handle());
        // SAFETY: both ends are open. The console has copies of them for itself.
        let console = unsafe {
            CreatePseudoConsole(
                size(columns, rows),
                handle(&for_them),
                handle(&from_them),
                0,
            )
        }
        .map_err(|error| wide::error(&error))?;
        // Ours have to go, or its end would never be seen.
        drop((for_them, from_them));
        let line = Arc::new(Line {
            state: Mutex::default(),
            news: Condvar::new(),
            room: Condvar::new(),
            input: Condvar::new(),
            console: Mutex::new(Some(console)),
        });
        let threads = [
            work::start("terminal output", {
                let line = Arc::clone(&line);
                move || line.listen(printed)
            }),
            work::start("terminal input", {
                let line = Arc::clone(&line);
                move || line.tell(typed)
            }),
        ];
        let process = start_on(console, &command);
        let process = match process {
            Ok(process) if threads.iter().all(Option::is_some) => Arc::new(process),
            failed => {
                line.hang_up();
                return Err(failed.err().unwrap_or_else(no_thread));
            }
        };
        let terminal = Self {
            job: job_of(&process).ok(),
            line: Arc::clone(&line),
            process: Arc::clone(&process),
        };
        // The console stays when its last program goes, so somebody has to close it.
        work::start("terminal process", move || {
            is_over_within(&process, None);
            line.close_console();
        })
        .ok_or_else(no_thread)?;
        Ok(terminal)
    }

    /// Reads what the program printed. Gives [`io::ErrorKind::WouldBlock`] when that is nothing
    /// new, and no bytes once every program has closed the terminal.
    pub fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        let mut state = lock(&self.line.state);
        if state.printed.is_empty() && !state.is_over {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let read = state.printed.read(into);
        self.line.room.notify_one();
        read
    }

    /// Takes as much of the input for its programs as there is room for, and says how much that
    /// was. Gives [`io::ErrorKind::WouldBlock`] when there is none.
    pub fn write(&self, input: &[u8]) -> io::Result<usize> {
        let mut state = lock(&self.line.state);
        if state.is_over {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let taken = input.len().min(MOST_WAITING - state.typed.len());
        if taken == 0 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        state
            .typed
            .extend_from_slice(input.get(..taken).unwrap_or_default());
        self.line.input.notify_one();
        Ok(taken)
    }

    /// Tells its programs of another size.
    pub fn resize(&self, columns: u16, rows: u16) -> io::Result<()> {
        let Some(console) = &*lock(&self.line.console) else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        // SAFETY: the console is open for as long as it is held here.
        let resized = unsafe { ResizePseudoConsole(*console, size(columns, rows)) };
        resized.map_err(|error| wide::error(&error))
    }

    /// Sleeps until there is something to read, a [`ring`](Self::ring), or room for input when
    /// some is `left`. Whether the program has ended before all that it printed was read: never,
    /// as here that is known to be all.
    pub fn wait(&self, left: bool) -> io::Result<bool> {
        let mut state = lock(&self.line.state);
        let is_news = |state: &State| {
            let room = left && state.typed.len() < MOST_WAITING;
            !state.printed.is_empty() || state.is_over || state.rung || room
        };
        while !is_news(&state) {
            state = asleep(&self.line.news, state);
        }
        state.rung = false;
        Ok(false)
    }

    /// Ends the [`wait`](Self::wait) of another thread, or the next one.
    pub fn ring(&self) {
        lock(&self.line.state).rung = true;
        self.line.news.notify_all();
    }

    /// Who is in front. When something was started it may be that, or a window that has nothing
    /// to do with the terminal any more.
    pub fn in_front(&self) -> InFront {
        if self.job.as_ref().and_then(count) == Some(1) {
            InFront::Itself
        } else {
            InFront::Either
        }
    }

    /// The folder the program is in. The system tells nobody, and shells keep one of their own.
    pub fn folder(&self) -> Option<PathBuf> {
        None
    }

    /// Closes the terminal, which ends all on it that has no window. When the program itself is
    /// still there after `patience` it is ended.
    pub fn close(&self, patience: Duration) {
        self.line.hang_up();
        let process = Arc::clone(&self.process);
        work::start("terminal end", move || {
            if !is_over_within(&process, Some(patience)) {
                // SAFETY: the process is open. It may have ended in the meantime.
                let _ = unsafe { TerminateProcess(HANDLE(process.as_raw_handle()), 1) };
            }
        });
    }
}

impl Line {
    /// A thread: takes what is printed, until the console is closed and has printed all.
    fn listen(&self, mut printed: PipeReader) {
        let mut buffer = vec![0; 64 << 10];
        while let Ok(count @ 1..) = printed.read(&mut buffer) {
            let mut state = lock(&self.state);
            while state.printed.len() > MOST_WAITING && !state.is_closed {
                state = asleep(&self.room, state);
            }
            // The console does not close before all it printed is read, wanted or not.
            if !state.is_closed {
                state
                    .printed
                    .extend(buffer.get(..count).unwrap_or_default());
                self.news.notify_all();
            }
        }
        lock(&self.state).is_over = true;
        self.news.notify_all();
        self.input.notify_all();
    }

    /// A thread: passes on what is typed.
    fn tell(&self, mut typed: PipeWriter) {
        let mut state = lock(&self.state);
        while !state.is_over && !state.is_closed {
            if state.typed.is_empty() {
                state = asleep(&self.input, state);
                continue;
            }
            let taken = std::mem::take(&mut state.typed);
            drop(state);
            self.news.notify_all();
            if typed.write_all(&taken).is_err() {
                return;
            }
            state = lock(&self.state);
        }
    }

    /// Lets the threads go, and closes the console without waiting for it.
    fn hang_up(self: &Arc<Self>) {
        let mut state = lock(&self.state);
        state.is_closed = true;
        state.printed = VecDeque::new();
        drop(state);
        self.room.notify_all();
        self.input.notify_all();
        let line = Arc::clone(self);
        work::start("terminal close", move || line.close_console());
    }

    /// Closes the console, once. It tells its programs, and may wait until they are gone and all
    /// they printed was read.
    fn close_console(&self) {
        let console = lock(&self.console).take();
        if let Some(console) = console {
            // SAFETY: nobody has it any more, and nobody can use it from here on.
            unsafe { ClosePseudoConsole(console) };
        }
    }
}

fn no_thread() -> io::Error {
    io::Error::other("no thread to serve the terminal with")
}

fn asleep<'a, T>(until: &Condvar, state: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
    until.wait(state).unwrap_or_else(PoisonError::into_inner)
}

fn size(columns: u16, rows: u16) -> COORD {
    let side = |cells: u16| i16::try_from(cells.max(1)).unwrap_or(i16::MAX);
    COORD {
        X: side(columns),
        Y: side(rows),
    }
}

/// Whether the process ends in this time; without one it is waited for however long it takes.
fn is_over_within(process: &OwnedHandle, time: Option<Duration>) -> bool {
    let time = time.map_or(INFINITE, |time| {
        u32::try_from(time.as_millis()).unwrap_or(INFINITE)
    });
    // SAFETY: the process is open.
    unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), time) == WAIT_OBJECT_0 }
}

/// A job that `process` and all it starts are in, without limits.
fn job_of(process: &OwnedHandle) -> windows::core::Result<OwnedHandle> {
    // SAFETY: the job has no name and is ours alone, and the process is open.
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null())?;
        let owned = OwnedHandle::from_raw_handle(job.0);
        AssignProcessToJobObject(job, HANDLE(process.as_raw_handle()))?;
        Ok(owned)
    }
}

/// How many processes there are in `job`.
fn count(job: &OwnedHandle) -> Option<u32> {
    let mut counts = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    // SAFETY: the job is open, and `counts` is of the type that its kind asks for.
    unsafe {
        QueryInformationJobObject(
            Some(HANDLE(job.as_raw_handle())),
            JobObjectBasicAccountingInformation,
            (&raw mut counts).cast(),
            size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
            None,
        )
    }
    .ok()?;
    Some(counts.ActiveProcesses)
}

/// Starts `command` on `console`. The standard library has no way to do that.
fn start_on(console: HPCON, command: &Command) -> io::Result<OwnedHandle> {
    let program = wide::text(command.get_program())?;
    let mut line: Vec<u16> = command_line(command)?.encode_wide().collect();
    line.push(0);
    let environment = environment(command)?;
    let folder = command.get_current_dir().map(|folder| {
        // Not one that begins with `\\?\`, which it takes for no folder.
        wide::text(wide::plain(folder).as_os_str())
    });
    let folder = folder.transpose()?;
    let attributes = Attributes::with(console).map_err(|error| wide::error(&error))?;
    let mut start = STARTUPINFOEXW::default();
    start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    // None of ours: it would talk to where we were started from.
    start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    start.lpAttributeList = attributes.list();
    let mut started = PROCESS_INFORMATION::default();
    // SAFETY: every text ends with a nul and lives until the call is over, the line may be
    // changed, the environment ends with two nuls, and `start` says how long it is.
    unsafe {
        CreateProcessW(
            wide::pointer(&program),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
            Some(environment.as_ptr().cast()),
            folder.as_ref().map_or(PCWSTR::null(), wide::pointer),
            &raw const start.StartupInfo,
            &raw mut started,
        )
        .map_err(|error| wide::error(&error))?;
        drop(OwnedHandle::from_raw_handle(started.hThread.0));
        Ok(OwnedHandle::from_raw_handle(started.hProcess.0))
    }
}

/// What a new process is told besides the usual: here, its console.
struct Attributes(Vec<usize>);

impl Attributes {
    fn with(console: HPCON) -> windows::core::Result<Self> {
        let mut length = 0;
        // SAFETY: without a list it only says how long one is, and calls that an error.
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &raw mut length) };
        let mut room = vec![0_usize; length.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr().cast());
        // SAFETY: the list is as long as was asked for. It is only taken apart by `drop` once it
        // was made. The value of this attribute is the console itself in place of a pointer.
        unsafe {
            InitializeProcThreadAttributeList(Some(list), 1, None, &raw mut length)?;
            let made = Self(room);
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                Some(console.0 as *const _),
                size_of::<HPCON>(),
                None,
                None,
            )?;
            Ok(made)
        }
    }

    fn list(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.0.as_ptr().cast_mut().cast())
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: it was made whole, and nobody uses it any more.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// The program and its arguments as one line, which it takes apart again.
fn command_line(command: &Command) -> io::Result<OsString> {
    let mut line = quoted(command.get_program());
    for argument in command.get_args() {
        line.push(" ");
        line.push(quoted(argument));
    }
    if line.as_encoded_bytes().contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(line)
}

/// An argument as it has to stand in the line, by the rules that nearly every program goes by: in
/// quotes when it has a space or a quote, with a backslash before a quote within, and with every
/// backslash twice that stands before a quote. Without a reason there are none, as `cmd` takes no
/// option in quotes.
fn quoted(argument: &OsStr) -> OsString {
    let bytes = argument.as_encoded_bytes();
    if !bytes.is_empty() && !bytes.iter().any(|byte| b" \t\"".contains(byte)) {
        return argument.to_owned();
    }
    let mut out = Vec::from(*b"\"");
    let mut backslashes = 0;
    for &byte in bytes {
        if byte == b'"' {
            out.extend(std::iter::repeat_n(b'\\', backslashes + 1));
        }
        backslashes = if byte == b'\\' { backslashes + 1 } else { 0 };
        out.push(byte);
    }
    out.extend(std::iter::repeat_n(b'\\', backslashes));
    out.push(b'"');
    super::disk::name(out)
}

/// Our variables with the changes of `command`, as a new process takes them: sorted by name in
/// any case, each with a nul after it, and one more at the end.
fn environment(command: &Command) -> io::Result<Vec<u16>> {
    let key = |name: &OsStr| name.to_string_lossy().to_uppercase();
    let mut all: BTreeMap<String, (OsString, OsString)> = std::env::vars_os()
        .map(|(name, value)| (key(&name), (name, value)))
        .collect();
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => _ = all.insert(key(name), (name.to_owned(), value.to_owned())),
            None => _ = all.remove(&key(name)),
        }
    }
    let mut block = Vec::new();
    for (name, value) in all.values() {
        if name.as_encoded_bytes().contains(&0) || value.as_encoded_bytes().contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_gets_its_arguments_as_they_were() {
        for (argument, line) in [
            ("a b", r#""a b""#),
            ("", r#""""#),
            (r"/c", "/c"),
            (r"C:\a\", r"C:\a\"),
            (r"C:\a b\", r#""C:\a b\\""#),
            (r#"say "hm""#, r#""say \"hm\"""#),
            (r#"a\"b"#, r#""a\\\"b""#),
        ] {
            assert_eq!(quoted(OsStr::new(argument)), line, "{argument}");
        }
    }
}
