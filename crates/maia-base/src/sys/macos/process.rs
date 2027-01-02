use std::fs::{self, File, OpenOptions};
use std::io::{self, PipeReader, PipeWriter};
use std::mem::{MaybeUninit, size_of};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use rustix::event::kqueue::{Event, EventFilter, EventFlags, ProcessEvents, kevent, kqueue};
use rustix::process::Pid;

use super::super::unix::process::own_session;
pub(crate) use super::super::unix::process::{Given, Group, on_its_own};

/// Prepares a program that is ended with us. The system has no way to do that when we crash.
pub(crate) fn ends_with_us(command: &mut Command, _gently: bool) {
    static HAS_TERMINAL: OnceLock<bool> = OnceLock::new();
    lead_a_group(command, *HAS_TERMINAL.get_or_init(has_terminal));
}

/// Whether we were started from a terminal, which the programs we start could then ask something in.
fn has_terminal() -> bool {
    File::open("/dev/tty").is_ok()
}

/// Has the child lead a group of its own, and not read from a terminal that we have.
///
/// A session does both, but only between `fork` and `exec` can one be made, and `fork` is not safe
/// while another thread is in a framework of the system for the first time: the system itself then
/// ends the child, and says that Maia crashed. A group of its own is made by the system as it starts
/// the program, without `fork`. Without a terminal that is all there is to do: a program that no
/// terminal was given finds none.
fn lead_a_group(command: &mut Command, has_terminal: bool) {
    if has_terminal {
        own_session(command);
    } else {
        on_its_own(command);
    }
}

/// Held while a pipe or a terminal is made and while a program starts. The system can only make one
/// that every program gets, and keeps it from them in a second step. A program that started in between
/// would hold it open, and who reads from it would never see its end.
static TURN: Mutex<()> = Mutex::new(());

/// Waits until no program is being started, and has the others wait for what is made now.
pub(crate) fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A pipe that no program gets unless it is handed one of the ends.
#[expect(
    clippy::disallowed_methods,
    reason = "this is the place the rule sends everyone to"
)]
pub(crate) fn pipe() -> io::Result<(PipeReader, PipeWriter)> {
    let _turn = turn();
    io::pipe()
}

/// Starts `command`, whose pipes are made with it.
pub(crate) fn spawn(command: &mut Command) -> io::Result<Child> {
    // On a disk that does not answer, the program or its folder is waited for before the turn, so
    // that no other has to wait as well.
    let _ = fs::metadata(command.get_program());
    let _ = command.get_current_dir().map(fs::metadata);
    let _turn = turn();
    command.spawn()
}

/// Has the calling thread, what it reads from disks too, wait for all others.
pub(crate) fn come_last() {
    // SAFETY: the call takes numbers only, and is about this thread.
    let _ = unsafe { libc::setpriority(libc::PRIO_DARWIN_THREAD, 0, libc::PRIO_DARWIN_BG) };
}

/// Bytes a program has read, about. The system counts only those that came from a disk, not what
/// it still knew; a program that goes through one large file is as far as it stands in that.
pub(crate) fn bytes_read(child: &Child, _: &Group) -> Option<u64> {
    let pid = i32::try_from(child.id()).ok()?;
    let from_disk = usage(pid).map(|usage| usage.ri_diskio_bytesread);
    let furthest = open_files(pid).filter_map(|file| place_in(pid, file)).max();
    from_disk.max(furthest)
}

fn usage(pid: i32) -> Option<libc::rusage_info_v2> {
    let mut usage = MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // SAFETY: the version that is asked for is written into something of its type.
    let asked =
        unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, usage.as_mut_ptr().cast()) };
    // SAFETY: it was written, and was made of zeros, which are a value of it, before that.
    (asked == 0).then(|| unsafe { usage.assume_init() })
}

/// The numbers of the files a program has open. Those that work with an archive have few.
fn open_files(pid: i32) -> impl Iterator<Item = i32> {
    const MOST: usize = 128;
    const EACH: usize = size_of::<libc::proc_fdinfo>();
    let nothing = libc::proc_fdinfo {
        proc_fd: 0,
        proc_fdtype: 0,
    };
    let mut all = [nothing; MOST];
    // SAFETY: a list of this type is asked for, and no more is written than there is room for.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDLISTFDS,
            0,
            all.as_mut_ptr().cast(),
            (MOST * EACH) as libc::c_int,
        )
    };
    let count = usize::try_from(written).map_or(0, |written| written / EACH);
    let is_file = |it: &libc::proc_fdinfo| it.proc_fdtype == libc::PROX_FDTYPE_VNODE as u32;
    all.into_iter()
        .take(count)
        .filter(is_file)
        .map(|it| it.proc_fd)
}

/// How far a program stands in a file that it only reads.
fn place_in(pid: i32, file: i32) -> Option<u64> {
    /// `PROC_PIDFDVNODEINFO`
    const ABOUT_A_FILE: libc::c_int = 1;
    /// `FREAD` of `FREAD | FWRITE`
    const ONLY_READ: u32 = 1;
    /// `struct vnode_fdinfo`
    #[repr(C)]
    struct About {
        flags: u32,
        status: u32,
        place: libc::off_t,
        kind: i32,
        guards: u32,
        file: libc::vnode_info,
    }
    let mut about = MaybeUninit::<About>::zeroed();
    let length = size_of::<About>() as libc::c_int;
    // SAFETY: what is asked for is of this type, and no more than its length is written.
    let written =
        unsafe { libc::proc_pidfdinfo(pid, file, ABOUT_A_FILE, about.as_mut_ptr().cast(), length) };
    if written != length {
        return None;
    }
    // SAFETY: it was written whole, and was made of zeros, which are a value of it, before that.
    let about = unsafe { about.assume_init() };
    let is_read =
        about.flags & 3 == ONLY_READ && about.file.vi_stat.vst_mode & libc::S_IFMT == libc::S_IFREG;
    is_read.then(|| u64::try_from(about.place).ok()).flatten()
}

/// Becomes readable when a program ends. There is none for one that has ended already.
#[derive(Debug)]
pub(crate) struct End(Option<OwnedFd>);

impl End {
    pub(crate) fn of(child: &Child) -> Self {
        let pid = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        Self(pid.and_then(|pid| end_of(pid).ok()))
    }

    pub(crate) fn wakes(&self) -> Option<BorrowedFd<'_>> {
        self.0.as_ref().map(AsFd::as_fd)
    }
}

/// A queue that holds one event from the moment the process ends.
fn end_of(pid: Pid) -> io::Result<OwnedFd> {
    let queue = kqueue()?;
    let flags = ProcessEvents::EXIT;
    let filter = EventFilter::Proc { pid, flags };
    let event = Event::new(filter, EventFlags::ADD, std::ptr::null_mut());
    let none: &mut [Event] = &mut [];
    // SAFETY: the event names a process and no descriptor that could be closed too early.
    unsafe { kevent(&queue, &[event], none, Some(Duration::ZERO)) }?;
    Ok(queue)
}

/// Where a program finds the files it has open, by their numbers.
pub(crate) const OPEN_FILES: &str = "/dev/fd";

/// A file that nobody else finds: its name is taken away at once.
pub(crate) fn nameless() -> io::Result<File> {
    static MADE: AtomicU32 = AtomicU32::new(0);
    let number = MADE.fetch_add(1, Ordering::Relaxed);
    let name = format!("maia-{}-{number}.list", std::process::id());
    let path = std::env::temp_dir().join(name);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    fs::remove_file(path)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    use std::time::Instant;

    use rustix::process::{getpgid, getsid};

    use super::*;

    #[expect(
        clippy::disallowed_methods,
        reason = "what every other program is started by is tried here"
    )]
    fn program(at: &str, arguments: &[&str]) -> Command {
        let mut command = Command::new(at);
        command.args(arguments).stdin(Stdio::null());
        command
    }

    /// A shell that started another program, and the number of that.
    fn start(has_terminal: bool) -> (Child, Pid) {
        let mut command = program("/bin/sh", &["-c", "sleep 60 & echo $!; wait"]);
        command.stdout(Stdio::piped());
        lead_a_group(&mut command, has_terminal);
        let mut child = spawn(&mut command).unwrap();
        let mut line = String::new();
        let out = child.stdout.take().unwrap();
        BufReader::new(out).read_line(&mut line).unwrap();
        let second = Pid::from_raw(line.trim().parse().unwrap()).unwrap();
        (child, second)
    }

    /// How a program is, in the letters of `ps`. Empty when it is gone.
    fn state(pid: Pid) -> String {
        said_of(pid, "state=")
    }

    fn said_of(pid: Pid, what: &str) -> String {
        let pid = pid.as_raw_nonzero().to_string();
        let mut ps = program("/bin/ps", &["-o", what, "-p", &pid]);
        let said = ps.output().unwrap().stdout;
        String::from_utf8(said).unwrap().trim().to_owned()
    }

    fn comes_to(what: &str, is: impl Fn() -> bool) {
        let begun = Instant::now();
        while !is() {
            assert!(begun.elapsed() < Duration::from_secs(10), "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_program_is_stopped_and_ended_with_what_it_started() {
        for has_terminal in [false, true] {
            let (mut child, second) = start(has_terminal);
            let first = Pid::from_raw(i32::try_from(child.id()).unwrap()).unwrap();
            assert_eq!(getpgid(Some(first)).unwrap(), first);
            assert_eq!(getpgid(Some(second)).unwrap(), first);
            let is_ours = getsid(Some(first)).unwrap() == getsid(None).unwrap();
            assert_ne!(is_ours, has_terminal, "a session costs a fork");
            let group = Group::of(&child);
            // The shell tells its number before that is `sleep`. What comes of a signal while one
            // program becomes another is not what is asked here.
            comes_to("the second has begun", || {
                said_of(second, "comm=").ends_with("sleep")
            });
            group.pause();
            for (it, who) in [(first, "the first"), (second, "the second")] {
                comes_to(&format!("{who} stands still"), || state(it).contains('T'));
            }
            group.resume();
            comes_to("both go on", || {
                [first, second].iter().all(|it| !state(*it).contains('T'))
            });
            group.kill();
            child.wait().unwrap();
            comes_to("the second is gone too", || {
                let state = state(second);
                state.is_empty() || state.contains('Z')
            });
        }
    }
}
