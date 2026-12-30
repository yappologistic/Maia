//! A program with all it started: a job of the system, which ends with the last who holds it.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, PipeReader, PipeWriter, Write};
use std::mem::size_of;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_TEMPORARY;
use windows::Win32::System::Console::{
    AttachConsole, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicAndIoAccountingInformation, JobObjectBasicProcessIdList,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, GetCurrentThread, OpenProcess, OpenThread,
    PROCESS_QUERY_LIMITED_INFORMATION, ResumeThread, SetThreadPriority, SuspendThread,
    THREAD_MODE_BACKGROUND_BEGIN, THREAD_SUSPEND_RESUME,
};
use windows::core::{BOOL, PCWSTR};

use crate::work::lock;

/// A running program with all that it started.
#[derive(Debug)]
pub(crate) struct Group {
    /// Without one, only the program itself can be ended.
    job: Option<OwnedHandle>,
    process: u32,
}

impl Group {
    /// That of a program which just started. What it starts from now on belongs to it.
    pub(crate) fn of(child: &Child) -> Self {
        Self {
            job: job_of(child).ok(),
            process: child.id(),
        }
    }

    /// Asks it to end, as Ctrl+C in its console would. This process is on the same console for a
    /// moment and gets the key too, which would end it.
    pub(crate) fn ask_to_end(&self) {
        /// A process has one console at a time.
        static CONSOLE: LazyLock<Mutex<()>> = LazyLock::new(Mutex::default);
        let _turn = lock(&CONSOLE);
        // SAFETY: the handler has the signature that is asked for and lives as long as the
        // process.
        unsafe {
            if AttachConsole(self.process).is_err() {
                return;
            }
            if SetConsoleCtrlHandler(Some(take_ours), true).is_ok() {
                KEYS.fetch_add(1, Ordering::SeqCst);
                if GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0).is_err() {
                    KEYS.fetch_sub(1, Ordering::SeqCst);
                }
                // While one is still on its way there has to be somebody to take it.
                if have_come(LATEST_KEY) {
                    let _ = SetConsoleCtrlHandler(Some(take_ours), false);
                }
            }
            let _ = FreeConsole();
        }
    }

    /// Ends it.
    pub(crate) fn kill(&self) {
        if let Some(job) = &self.job {
            // SAFETY: the job is open. It fails when nothing is left to end.
            let _ = unsafe { TerminateJobObject(HANDLE(job.as_raw_handle()), 1) };
        }
    }

    /// Whether nothing of it runs any more.
    pub(crate) fn is_over(&self) -> bool {
        self.counts()
            .is_none_or(|counts| counts.BasicInfo.ActiveProcesses == 0)
    }

    fn counts(&self) -> Option<JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION> {
        let job = self.job.as_ref()?;
        let mut counts = JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION::default();
        // SAFETY: the job is open, and `counts` is of the type that its kind asks for.
        unsafe {
            QueryInformationJobObject(
                Some(HANDLE(job.as_raw_handle())),
                JobObjectBasicAndIoAccountingInformation,
                (&raw mut counts).cast(),
                size_of::<JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION>() as u32,
                None,
            )
        }
        .ok()?;
        Some(counts)
    }

    /// Has it stand still, with all it started.
    pub(crate) fn pause(&self) {
        let mut still = HashSet::new();
        // It may start another one while its others are being stopped.
        for _ in 0..4 {
            let new: Vec<Member> = (self.members().into_iter())
                .filter(|member| !still.contains(&member.id))
                .collect();
            if new.is_empty() {
                return;
            }
            // SAFETY: the function is called with an open thread.
            each_thread(&new, |thread| unsafe { SuspendThread(thread) });
            still.extend(new.iter().map(|member| member.id));
        }
    }

    /// Lets it go on.
    pub(crate) fn resume(&self) {
        // SAFETY: as above.
        each_thread(&self.members(), |thread| unsafe { ResumeThread(thread) });
    }

    /// The programs that run in it now.
    fn members(&self) -> Vec<Member> {
        /// Programs in one job that are found. More are not known of any tool.
        const MOST: usize = 1_024;
        let Some(job) = &self.job else {
            return Member::open(self.process, None).into_iter().collect();
        };
        let job = HANDLE(job.as_raw_handle());
        // How many there are in all and in the list, as two halves of a word, and the list.
        let mut list = [0_usize; 1 + MOST];
        // SAFETY: the job is open, and the list is as long as is said.
        let _ = unsafe {
            QueryInformationJobObject(
                Some(job),
                JobObjectBasicProcessIdList,
                list.as_mut_ptr().cast(),
                size_of_val(&list) as u32,
                None,
            )
        };
        // What was not filled in is 0, which is no program.
        let ids = list[1..].iter().take_while(|id| **id != 0);
        ids.filter_map(|id| Member::open(u32::try_from(*id).ok()?, Some(job)))
            .collect()
    }
}

/// A program in a group. While it is open here nobody else gets its number.
struct Member {
    id: u32,
    _open: OwnedHandle,
}

impl Member {
    /// The program of this number, if it is one of `job`: the one that was may have ended, and
    /// another one have its number.
    fn open(id: u32, job: Option<HANDLE>) -> Option<Self> {
        // SAFETY: the system gives a handle that is ours, or fails.
        let open = unsafe {
            let open = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
            OwnedHandle::from_raw_handle(open.0)
        };
        if let Some(job) = job {
            let mut is_in = BOOL::default();
            // SAFETY: both are open, and the answer goes into a live local.
            unsafe { IsProcessInJob(HANDLE(open.as_raw_handle()), Some(job), &raw mut is_in) }
                .ok()?;
            if !is_in.as_bool() {
                return None;
            }
        }
        Some(Self { id, _open: open })
    }
}

/// Does something to each thread of these programs.
fn each_thread(members: &[Member], act: impl Fn(HANDLE) -> u32) {
    // SAFETY: it makes a list, which the handle owns from here on.
    let Ok(list) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }) else {
        return;
    };
    // SAFETY: the system just gave us this handle, and nobody else has it.
    let _owned = unsafe { OwnedHandle::from_raw_handle(list.0) };
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: the list is open and `entry` says how long it is.
    let mut more = unsafe { Thread32First(list, &raw mut entry) }.is_ok();
    while more {
        if (members.iter()).any(|member| member.id == entry.th32OwnerProcessID) {
            // SAFETY: a thread that is over is not opened; one that is, is closed again.
            unsafe {
                if let Ok(thread) = OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID) {
                    let thread = OwnedHandle::from_raw_handle(thread.0);
                    act(HANDLE(thread.as_raw_handle()));
                }
            }
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(list, &raw mut entry) }.is_ok();
    }
}

/// How many times Ctrl+C is on its way to this process because we sent it.
static KEYS: AtomicU32 = AtomicU32::new(0);
/// How long one is waited for. It comes on a thread that the system starts for it, which takes a
/// moment, and longer on a computer that has much to do.
const LATEST_KEY: Duration = Duration::from_secs(2);

/// Whether all of those keys have come, waiting `patience` for them.
fn have_come(patience: Duration) -> bool {
    let begun = Instant::now();
    while KEYS.load(Ordering::SeqCst) > 0 {
        if begun.elapsed() > patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

/// Takes a Ctrl+C that we sent. Everything else is for whoever listens besides.
unsafe extern "system" fn take_ours(what: u32) -> BOOL {
    let one_less = |keys: u32| keys.checked_sub(1);
    let is_ours = what == CTRL_C_EVENT
        && KEYS
            .try_update(Ordering::SeqCst, Ordering::SeqCst, one_less)
            .is_ok();
    is_ours.into()
}

/// A job that `child` is in, and that ends all in it when the last handle to it is closed: also
/// when we crash.
fn job_of(child: &Child) -> windows::core::Result<OwnedHandle> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: the job has no name and is ours alone from here on; what is set is of the type that
    // its kind asks for and as long as is said; the process is open as long as `child`.
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null())?;
        let owned = OwnedHandle::from_raw_handle(job.0);
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )?;
        AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()))?;
        Ok(owned)
    }
}

/// Prepares a program that ends when we do, and shows no console.
///
/// Windows also looks for the libraries of a program in the folder it runs in, which may be full of
/// what a stranger sent. One that was not told where to run does so where it is itself.
pub(crate) fn ends_with_us(command: &mut Command, _gently: bool) {
    let own = Path::new(command.get_program())
        .parent()
        .map(Path::to_owned);
    if let Some(own) = own.filter(|_| command.get_current_dir().is_none()) {
        command.current_dir(own);
    }
    // Whoever started us may have had Ctrl+C ignored, which is handed on from program to program.
    // SAFETY: without a function, it only sets whether this process and those it starts listen.
    let _ = unsafe { SetConsoleCtrlHandler(None, false) };
    command.creation_flags(CREATE_NO_WINDOW.0);
}

/// Has the child outlive us, without our console.
pub(crate) fn on_its_own(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW.0 | CREATE_NEW_PROCESS_GROUP.0);
}

/// A pipe that no program gets unless it is handed one of the ends.
#[expect(
    clippy::disallowed_methods,
    reason = "this is the place the rule sends everyone to"
)]
pub(crate) fn pipe() -> io::Result<(PipeReader, PipeWriter)> {
    io::pipe()
}

/// Starts `command`.
pub(crate) fn spawn(command: &mut Command) -> io::Result<Child> {
    command.spawn()
}

/// Has the calling thread, what it reads from disks too, wait for all others.
pub(crate) fn come_last() {
    // SAFETY: the calls take no memory, and are about this thread.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
}

/// Bytes a program has read, with all it started.
pub(crate) fn bytes_read(_: &Child, group: &Group) -> Option<u64> {
    Some(group.counts()?.IoInfo.ReadTransferCount)
}

/// A file that a program is given, there for as long as this is.
#[derive(Debug)]
pub(crate) struct Given(PathBuf);

impl Given {
    /// Gives `command` a file that holds `bytes`, as its next argument after `before`.
    pub(crate) fn to(command: &mut Command, before: &str, bytes: &[u8]) -> io::Result<Self> {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = OsString::from(format!("maia-{}-{number}.list", std::process::id()));
        let path = std::env::temp_dir().join(name);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .attributes(FILE_ATTRIBUTE_TEMPORARY.0)
            .open(&path)?;
        let given = Self(path);
        file.write_all(bytes)?;
        let mut arg = OsString::from(before);
        arg.push(&given.0);
        command.arg(arg);
        Ok(given)
    }

    /// It is found by its name.
    #[expect(
        clippy::unused_self,
        reason = "elsewhere a program needs the file itself"
    )]
    pub(crate) fn keep_open(&self, _: &mut Command) {}
}

impl Drop for Given {
    fn drop(&mut self) {
        // It is in the folder for what may be deleted, so one that stays does no harm.
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::AtomicBool;

    use windows::Win32::System::Console::CTRL_CLOSE_EVENT;

    use super::*;
    use crate::tool::{Tool, Tools};
    use crate::work::Cancel;

    /// Runs the test `name` in a program without a console, as Maia's window is one, and says whether
    /// this is that program. One with a console of its own cannot reach into another's.
    #[expect(
        clippy::disallowed_methods,
        reason = "a program of `Tool` gets a console, which is what this is about"
    )]
    fn is_without_console(name: &str) -> bool {
        /// `DETACHED_PROCESS`
        const DETACHED: u32 = 8;
        if std::env::var_os("MAIA_TEST_DETACHED").is_some() {
            return true;
        }
        let ran = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env("MAIA_TEST_DETACHED", "1")
            .creation_flags(DETACHED)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&[ran.stdout, ran.stderr].concat()).into_owned();
        assert!(ran.status.success() && said.contains("1 passed"), "{said}");
        false
    }

    #[test]
    fn a_tool_runs_where_it_is_itself() {
        let shell = PathBuf::from(std::env::var_os("ComSpec").unwrap());
        let said = |tool: Tool| tool.args(["/d", "/c", "cd"]).run().unwrap().text();
        let own = said(Tool::program(&shell).unwrap());
        let of = shell.parent().unwrap().to_str().unwrap();
        assert!(own.trim().eq_ignore_ascii_case(of), "{own}");
        let elsewhere = Path::new(r"C:\");
        let told = said(Tool::program(&shell).unwrap().within(elsewhere));
        assert_eq!(told.trim(), r"C:\");
    }

    #[test]
    fn a_key_of_ours_is_taken_however_late_and_no_other() {
        if !is_without_console(
            "sys::system::process::tests::a_key_of_ours_is_taken_however_late_and_no_other",
        ) {
            return;
        }
        // SAFETY: the function takes a number, and does nothing but count.
        let is_taken = |what| unsafe { take_ours(what) }.as_bool();
        assert!(!is_taken(CTRL_C_EVENT), "a person pressed it");
        KEYS.store(1, Ordering::SeqCst);
        assert!(!have_come(Duration::from_millis(40)));
        assert!(!is_taken(CTRL_CLOSE_EVENT), "the console is closed");
        assert!(is_taken(CTRL_C_EVENT));
        assert!(have_come(Duration::ZERO) && !is_taken(CTRL_C_EVENT));
    }

    #[test]
    fn we_stay_when_others_are_asked_to_end_on_a_busy_computer() {
        if !is_without_console(
            "sys::system::process::tests::we_stay_when_others_are_asked_to_end_on_a_busy_computer",
        ) {
            return;
        }
        let is_over = AtomicBool::new(false);
        std::thread::scope(|threads| {
            for _ in 0..32 {
                threads.spawn(|| {
                    while !is_over.load(Ordering::Relaxed) {
                        std::hint::spin_loop();
                    }
                });
            }
            for _ in 0..6 {
                let ping = Tools::system().tool("ping").unwrap();
                let ping = ping.args(["-n", "60", "127.0.0.1"]);
                let ran = ping
                    .gently(Duration::from_secs(5))
                    .timeout(Duration::from_millis(400))
                    .run();
                assert_eq!(ran.unwrap_err().kind(), io::ErrorKind::TimedOut);
            }
            is_over.store(true, Ordering::Relaxed);
        });
        assert!(have_come(LATEST_KEY));
    }

    #[test]
    fn what_is_asked_to_end_can_clean_up() {
        /// By then it has begun, on a computer that has much to do as well.
        const LATEST: Duration = Duration::from_mins(1);
        if !is_without_console("sys::system::process::tests::what_is_asked_to_end_can_clean_up") {
            return;
        }
        let folder = std::env::temp_dir().join(format!("maia-ask-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (lock, ready) = (folder.join("lock"), folder.join("ready"));
        fs::write(&lock, "").unwrap();
        let script = format!(
            "try {{ $null = New-Item '{}'; while (1) {{ Start-Sleep -Milliseconds 10 }} }} \
             finally {{ Remove-Item '{}' }}",
            ready.display(),
            lock.display()
        );
        let cancel = Cancel::new();
        let ours = cancel.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let run = move || {
            let shell = Tools::system().tool("powershell").unwrap();
            let ran = shell
                .args(["-NoProfile", "-Command", &script])
                .cancel(&ours)
                .gently(Duration::from_secs(20))
                // Longer than it is waited for below, or it would be ended while it begins.
                .timeout(LATEST * 2)
                .run();
            tx.send(ran).unwrap();
        };
        crate::work::start("test", run);
        let begun = Instant::now();
        while !ready.exists() {
            if let Ok(ran) = answer.try_recv() {
                panic!("it was over before it began: {ran:?}");
            }
            assert!(begun.elapsed() < LATEST, "it never began");
            std::thread::sleep(Duration::from_millis(20));
        }
        cancel.cancel();
        assert!(answer.recv().unwrap().is_err());
        assert!(!lock.exists(), "it had the time to take its lock away");
        fs::remove_dir_all(&folder).unwrap();
    }
}
