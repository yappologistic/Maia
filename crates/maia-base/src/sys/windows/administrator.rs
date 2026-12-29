//! Changes to files with an administrator's rights.
//!
//! Maia never has such rights and starts nothing with them. The file operation of the system is
//! asked to do one thing; it shows the question of the system itself, on the screen that no
//! program can press a button on, and does that one thing in a process of its own when a person
//! has agreed. Nothing is ever written over: what would take a name that is used gets another.
#![expect(
    clippy::inline_always,
    reason = "written out by the macro of the system's objects"
)]

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Foundation::{E_ABORT, ERROR_CANCELLED, ERROR_SUCCESS, HANDLE};
use windows::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TokenElevation,
    TokenElevationType, TokenElevationTypeFull,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcessToken};
use windows::Win32::UI::Shell::{
    COPYENGINE_E_REQUIRES_ELEVATION, COPYENGINE_E_USER_CANCELLED, COPYENGINE_S_USER_IGNORED,
    FOF_NO_CONNECTED_ELEMENTS, FOF_NO_UI, FOF_RENAMEONCOLLISION, FOFX_NOCOPYHOOKS,
    FOFX_REQUIREELEVATION, FOFX_SHOWELEVATIONPROMPT, FileOperation, IFileOperation,
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::{BOOL, HRESULT, Owned, PCWSTR, Ref, Result as Answer, w};
use windows_core::implement;

use super::trash::{item, on_own_thread, place};
use super::wide;
use crate::work::{Cancel, lock};

/// One thing to do.
#[derive(Clone, Copy, Debug)]
pub enum Deed<'a> {
    /// Copies things into a folder.
    Copy(&'a [PathBuf], &'a Path),
    /// Moves things into a folder.
    Move(&'a [PathBuf], &'a Path),
    /// Deletes things for good.
    Delete(&'a [PathBuf]),
    /// Makes this folder.
    NewFolder(&'a Path),
    /// Makes this empty file.
    NewFile(&'a Path),
    /// Gives something this name in its folder.
    Rename(&'a Path, &'a Path),
}

/// Whether the system asks for an administrator at all, and Maia is not one already.
pub fn is_there() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| asks() && !is_one().unwrap_or(true))
}

/// Whether the person started Maia as an administrator, though it runs without those rights else.
pub fn is_raised() -> bool {
    let mut token = HANDLE::default();
    let mut kind = TOKEN_ELEVATION_TYPE::default();
    let mut size = 0;
    // SAFETY: the process is this one, the token is closed when `_token` goes, and the answer is
    // written into a live local whose size goes with it.
    let told = unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).and_then(|()| {
            let _token = Owned::new(token);
            GetTokenInformation(
                token,
                TokenElevationType,
                Some((&raw mut kind).cast()),
                size_of::<TOKEN_ELEVATION_TYPE>() as u32,
                &raw mut size,
            )
        })
    };
    // What cannot be told is taken for the worse.
    told.is_err() || kind == TokenElevationTypeFull
}

/// Whether the control of accounts is on. Without it nobody is asked, and refused stays refused.
fn asks() -> bool {
    let mut number = 0_u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: both texts are constants with their end marked, and the number is written into a
    // live local whose size goes with it.
    let answer = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System"),
            w!("EnableLUA"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut number).cast()),
            Some(&raw mut size),
        )
    };
    answer != ERROR_SUCCESS || number != 0
}

/// Whether this process has the rights of an administrator.
fn is_one() -> Option<bool> {
    let mut token = HANDLE::default();
    let mut about = TOKEN_ELEVATION::default();
    let mut size = 0;
    // SAFETY: the process is this one, the token is closed when `_token` goes, and the answer is
    // written into a live local whose size goes with it.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).ok()?;
        let _token = Owned::new(token);
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut about).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &raw mut size,
        )
        .ok()?;
    }
    Some(about.TokenIsElevated != 0)
}

/// Says whether everything is still as the person saw it, or only this one of what was asked for.
pub type Check = Arc<dyn Fn(Option<&Path>) -> io::Result<()> + Send + Sync>;

/// Does `deed` when a person agrees to it, and waits for that. `check` is asked again until the
/// first thing was touched, as the question may have stood there for long, and of each thing that is
/// deleted once more before that.
pub fn carry_out(deed: Deed<'_>, check: Check, cancel: &Cancel) -> io::Result<()> {
    on_own_thread(|| {
        check(None)?;
        let seen = Arc::new(Mutex::new(Seen::default()));
        perform(deed, check, &seen, cancel)
    })?
}

/// What became of it.
#[derive(Default)]
struct Seen {
    /// Things that were done, where they are now.
    done: Vec<Option<PathBuf>>,
    /// How many of them are in the folder that things are copied to, and not deeper.
    landed: usize,
    /// The first that was not, and why.
    failed: Option<(String, windows::core::Error)>,
    /// Something was no longer as the person saw it.
    changed: Option<io::Error>,
}

fn perform(
    deed: Deed<'_>,
    check: Check,
    seen: &Arc<Mutex<Seen>>,
    cancel: &Cancel,
) -> io::Result<()> {
    let told = |error: windows::core::Error| wide::error(&error);
    let at = |path: &Path| item(&wide::plain(path)).map(|(item, _)| item);
    let mut going = HashMap::new();
    if let Deed::Delete(all) = deed {
        for path in all {
            going.extend(place(&at(path)?).map(|called| (called, path.clone())));
        }
    }
    let folder = match deed {
        Deed::Copy(_, folder) => place(&at(folder)?),
        _ => None,
    };
    let watcher: IFileOperationProgressSink = Watcher {
        seen: Arc::clone(seen),
        cancel: cancel.clone(),
        check,
        going,
        looked_at: Mutex::default(),
        folder,
    }
    .into();
    let none = None::<&IFileOperationProgressSink>;
    // SAFETY: this thread was joined to the system's objects, and only it uses this one.
    let operation: IFileOperation =
        unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }.map_err(told)?;
    let flags = FOF_NO_UI
        | FOF_RENAMEONCOLLISION
        | FOF_NO_CONNECTED_ELEMENTS
        | FOFX_NOCOPYHOOKS
        | FOFX_SHOWELEVATIONPROMPT
        | FOFX_REQUIREELEVATION;
    // SAFETY: as above.
    unsafe {
        operation.SetOperationFlags(flags).map_err(told)?;
        operation.Advise(&watcher).map_err(told)?;
        if let Some(window) = own_window() {
            operation.SetOwnerWindow(window).map_err(told)?;
        }
    }
    let into = |folder: &Path, all: &[PathBuf], moves: bool| -> io::Result<()> {
        let folder = at(folder)?;
        for path in all {
            let what = at(path)?;
            let name = PCWSTR::null();
            // SAFETY: the items are alive, and no name means the one it has.
            let added = unsafe {
                if moves {
                    operation.MoveItem(&what, &folder, name, none)
                } else {
                    operation.CopyItem(&what, &folder, name, none)
                }
            };
            added.map_err(told)?;
        }
        Ok(())
    };
    let new = |path: &Path, kind: u32| -> io::Result<()> {
        let (folder, name) = split(path)?;
        // SAFETY: the item and the name live through the call.
        unsafe {
            operation.NewItem(
                &at(folder)?,
                kind,
                wide::pointer(&name),
                PCWSTR::null(),
                none,
            )
        }
        .map_err(told)
    };
    let count = match deed {
        Deed::Copy(all, folder) => into(folder, all, false).map(|()| all.len())?,
        Deed::Move(all, folder) => into(folder, all, true).map(|()| all.len())?,
        Deed::Delete(all) => {
            for path in all {
                // SAFETY: the item is alive.
                unsafe { operation.DeleteItem(&at(path)?, none) }.map_err(told)?;
            }
            all.len()
        }
        Deed::NewFolder(path) => new(path, FILE_ATTRIBUTE_DIRECTORY.0).map(|()| 1)?,
        Deed::NewFile(path) => new(path, FILE_ATTRIBUTE_NORMAL.0).map(|()| 1)?,
        Deed::Rename(from, to) => {
            let (_, name) = split(to)?;
            // SAFETY: the item and the name live through the call.
            unsafe { operation.RenameItem(&at(from)?, wide::pointer(&name), none) }
                .map_err(told)?;
            1
        }
    };
    // SAFETY: all of it was made on this thread. While it runs the system calls the watcher.
    let (ended, stopped) = unsafe {
        let ended = operation.PerformOperations();
        (ended, operation.GetAnyOperationsAborted())
    };
    if cancel.is_cancelled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let mut seen = lock(seen);
    let refused = || io::Error::other("Administrator access was not given");
    let is_no = |error: &windows::core::Error| {
        [COPYENGINE_E_USER_CANCELLED, ERROR_CANCELLED.to_hresult()].contains(&error.code())
    };
    if let Some(changed) = seen.changed.take() {
        return Err(changed);
    }
    if let Some((name, error)) = seen.failed.take() {
        return Err(if is_no(&error) {
            refused()
        } else {
            let kind = wide::error(&error).kind();
            io::Error::new(kind, format!("{name}: {}", reason(&error)))
        });
    }
    match ended {
        Err(error) if is_no(&error) => return Err(refused()),
        Err(error) => return Err(told(error)),
        Ok(()) => {}
    }
    // It says that all is well also when nothing was done, or not all.
    let stopped = stopped.is_ok_and(BOOL::as_bool);
    if seen.done.is_empty() && stopped {
        return Err(refused());
    }
    settle(deed, count, &seen, stopped)
}

/// Why the system did not do it. It has no words for some of its own numbers.
fn reason(error: &windows::core::Error) -> String {
    if error.message().trim().is_empty() {
        format!("Windows refuses it, for the reason {}", error.code())
    } else {
        wide::error(error).to_string()
    }
}

fn partly() -> io::Error {
    io::Error::other("Windows did not do all of it")
}

/// Looks whether what the system says was done is what was asked for.
fn settle(deed: Deed<'_>, count: usize, seen: &Seen, stopped: bool) -> io::Result<()> {
    let left = |path: &&PathBuf| path.symlink_metadata().is_ok();
    let named = |path: &Path| path.file_name().unwrap_or_default().display().to_string();
    match deed {
        Deed::Delete(all) | Deed::Move(all, _) => {
            if let Some(path) = all.iter().find(left) {
                let text = format!("“{}” is still there", named(path));
                return Err(io::Error::other(text));
            }
        }
        Deed::NewFolder(path) | Deed::NewFile(path) | Deed::Rename(_, path) => {
            // Somebody took the name meanwhile, and nothing is written over.
            if let [Some(now)] = &seen.done[..]
                && now.file_name() != path.file_name()
            {
                let text = format!("“{}” was taken: it is “{}” now", named(path), named(now));
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, text));
            }
        }
        // It tells of each thing in a folder too, and those do not stand for what is missing.
        Deed::Copy(..) if stopped || seen.landed < count => return Err(partly()),
        Deed::Copy(..) => {}
    }
    if seen.done.len() < count {
        return Err(partly());
    }
    Ok(())
}

/// The folder of `path` and its name there.
fn split(path: &Path) -> io::Result<(&Path, windows::core::HSTRING)> {
    let nowhere = || io::Error::from(io::ErrorKind::InvalidInput);
    let name = path.file_name().ok_or_else(nowhere)?;
    if crate::names::unfit(name).is_some() {
        return Err(nowhere());
    }
    Ok((path.parent().ok_or_else(nowhere)?, wide::text(name)?))
}

/// The window of Maia that is in front: the question of the system would lie behind it otherwise.
fn own_window() -> Option<windows::Win32::Foundation::HWND> {
    let mut whose = 0;
    // SAFETY: both only read, and the second writes into a live local.
    unsafe {
        let window = GetForegroundWindow();
        GetWindowThreadProcessId(window, Some(&raw mut whose));
        (whose == GetCurrentProcessId()).then_some(window)
    }
}

/// Hears from the system what became of each thing.
#[implement(IFileOperationProgressSink)]
struct Watcher {
    seen: Arc<Mutex<Seen>>,
    cancel: Cancel,
    check: Check,
    /// What is to be deleted, by what the system calls it.
    going: HashMap<PathBuf, PathBuf>,
    /// Those of them that were looked at again.
    looked_at: Mutex<HashSet<PathBuf>>,
    /// Where things are copied to.
    folder: Option<PathBuf>,
}

impl Watcher {
    /// Before something is touched.
    fn may(&self) -> Answer<()> {
        let mut seen = lock(&self.seen);
        if seen.done.is_empty()
            && seen.failed.is_none()
            && let Err(changed) = (self.check)(None)
        {
            seen.changed = Some(changed);
            return Err(E_ABORT.into());
        }
        drop(seen);
        self.go_on()
    }

    /// The same for one that is deleted. It may be long since the first of them was.
    fn may_delete(&self, item: &Ref<'_, IShellItem>) -> Answer<()> {
        self.may()?;
        let called = item.as_ref().and_then(place);
        let path = called.as_ref().and_then(|called| self.going.get(called));
        if let (Some(called), Some(path)) = (called.clone(), path)
            && lock(&self.looked_at).insert(called)
            && let Err(changed) = (self.check)(Some(path))
        {
            lock(&self.seen).changed.get_or_insert(changed);
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn go_on(&self) -> Answer<()> {
        if self.cancel.is_cancelled() {
            Err(E_ABORT.into())
        } else {
            Ok(())
        }
    }

    fn note(&self, item: &Ref<'_, IShellItem>, how: HRESULT, now: &Ref<'_, IShellItem>) {
        // First it is tried without the rights. The system asks for them then and begins once more.
        if how == COPYENGINE_E_REQUIRES_ELEVATION {
            return;
        }
        let mut seen = lock(&self.seen);
        let how = if how == COPYENGINE_S_USER_IGNORED {
            COPYENGINE_E_USER_CANCELLED
        } else {
            how
        };
        match how.ok() {
            Ok(()) => seen.done.push(now.as_ref().and_then(place)),
            Err(error) if seen.failed.is_none() => {
                let path = item.as_ref().and_then(place).unwrap_or_default();
                let name = path.file_name().unwrap_or(path.as_os_str());
                seen.failed = Some((name.display().to_string(), error));
            }
            Err(_) => {}
        }
    }
}

impl IFileOperationProgressSink_Impl for Watcher_Impl {
    fn StartOperations(&self) -> Answer<()> {
        Ok(())
    }

    fn FinishOperations(&self, _: HRESULT) -> Answer<()> {
        Ok(())
    }

    fn PreRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Answer<()> {
        self.may()
    }

    fn PostRenameItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        _: &PCWSTR,
        how: HRESULT,
        now: Ref<'_, IShellItem>,
    ) -> Answer<()> {
        self.note(&item, how, &now);
        Ok(())
    }

    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Answer<()> {
        self.may()
    }

    fn PostMoveItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        how: HRESULT,
        now: Ref<'_, IShellItem>,
    ) -> Answer<()> {
        self.note(&item, how, &now);
        Ok(())
    }

    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Answer<()> {
        self.may()
    }

    fn PostCopyItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        folder: Ref<'_, IShellItem>,
        _: &PCWSTR,
        how: HRESULT,
        now: Ref<'_, IShellItem>,
    ) -> Answer<()> {
        self.note(&item, how, &now);
        if how.is_ok() && how != COPYENGINE_S_USER_IGNORED && self.folder.is_some() {
            let is_there = folder.as_ref().and_then(place) == self.folder;
            lock(&self.seen).landed += usize::from(is_there);
        }
        Ok(())
    }

    fn PreDeleteItem(&self, _: u32, item: Ref<'_, IShellItem>) -> Answer<()> {
        self.may_delete(&item)
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        how: HRESULT,
        now: Ref<'_, IShellItem>,
    ) -> Answer<()> {
        // Everything is tried without the rights before the question, and this one comes again after.
        // So does the folder that it is in.
        if how == COPYENGINE_E_REQUIRES_ELEVATION
            && let Some(called) = item.as_ref().and_then(place)
        {
            lock(&self.looked_at).retain(|above| !called.starts_with(above));
        }
        self.note(&item, how, &now);
        Ok(())
    }

    fn PreNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Answer<()> {
        self.may()
    }

    fn PostNewItem(
        &self,
        _: u32,
        folder: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        how: HRESULT,
        now: Ref<'_, IShellItem>,
    ) -> Answer<()> {
        self.note(&folder, how, &now);
        Ok(())
    }

    fn UpdateProgress(&self, _: u32, _: u32) -> Answer<()> {
        self.go_on()
    }

    fn ResetTimer(&self) -> Answer<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> Answer<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> Answer<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let at = std::env::temp_dir().join(format!("maia-elevated-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&at);
        fs::create_dir_all(&at).unwrap();
        wide::plain(&at.canonicalize().unwrap())
    }

    fn fine() -> Check {
        Arc::new(|_| Ok(()))
    }

    /// Whether it is done without a question.
    fn is_silent() -> bool {
        maia_testkit::has("the rights of an administrator", !is_there())
    }

    fn run(deed: Deed<'_>) -> io::Result<()> {
        carry_out(deed, fine(), &Cancel::new())
    }

    /// The question of the system is never seen here. It comes where Maia lacks the rights, and there
    /// these tests do nothing: it would stand before whoever runs them.
    #[test]
    fn each_deed_does_what_it_says_and_writes_over_nothing() {
        if !is_silent() {
            return;
        }
        let at = folder("deeds");
        let (from, to) = (at.join("from"), at.join("to"));
        fs::create_dir_all(from.join("deep")).unwrap();
        fs::create_dir(&to).unwrap();
        fs::write(from.join("a.txt"), "new").unwrap();
        fs::write(from.join("deep/b.txt"), "b").unwrap();
        fs::write(to.join("a.txt"), "old").unwrap();
        let all = [from.join("a.txt"), from.join("deep")];
        run(Deed::Copy(&all, &to)).unwrap();
        assert_eq!(fs::read_to_string(to.join("a.txt")).unwrap(), "old");
        assert_eq!(fs::read_to_string(to.join("deep/b.txt")).unwrap(), "b");
        let names = || fs::read_dir(&to).unwrap().count();
        assert_eq!(names(), 3, "the other a.txt has a name of its own");
        run(Deed::Move(&all[..1], &to)).unwrap();
        assert!(!all[0].exists());
        assert_eq!(names(), 4);
        // A folder is not mixed with the one that has its name either.
        fs::write(to.join("deep/b.txt"), "old b").unwrap();
        run(Deed::Copy(&all[1..], &to)).unwrap();
        assert_eq!(names(), 5);
        run(Deed::Move(&all[1..], &to)).unwrap();
        assert!(!all[1].exists());
        assert_eq!(names(), 6);
        assert_eq!(fs::read_to_string(to.join("deep/b.txt")).unwrap(), "old b");
        assert_eq!(fs::read_dir(to.join("deep")).unwrap().count(), 1);
        run(Deed::NewFolder(&to.join("new"))).unwrap();
        run(Deed::NewFile(&to.join("new.txt"))).unwrap();
        assert!(to.join("new").is_dir());
        assert_eq!(fs::read(to.join("new.txt")).unwrap(), b"");
        run(Deed::Rename(&to.join("new.txt"), &to.join("other.txt"))).unwrap();
        assert!(!to.join("new.txt").exists() && to.join("other.txt").exists());
        let taken = run(Deed::Rename(&to.join("other.txt"), &to.join("a.txt"))).unwrap_err();
        assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists, "{taken}");
        assert_eq!(fs::read_to_string(to.join("a.txt")).unwrap(), "old");
        run(Deed::Delete(&[to.join("deep"), to.join("a.txt")])).unwrap();
        assert!(!to.join("deep").exists() && !to.join("a.txt").exists());
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_reason_without_words_is_given_by_its_number() {
        let known = windows::core::Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED);
        assert!(!reason(&known).contains("0x"), "{}", reason(&known));
        let unknown = windows::core::Error::from_hresult(COPYENGINE_E_USER_CANCELLED);
        assert!(
            reason(&unknown).contains("0x80270000"),
            "{}",
            reason(&unknown)
        );
    }

    #[test]
    fn a_link_goes_and_what_it_leads_to_stays() {
        if !is_silent() {
            return;
        }
        let at = folder("links");
        fs::create_dir(at.join("real")).unwrap();
        fs::write(at.join("real/kept.txt"), "kept").unwrap();
        fs::create_dir(at.join("gone")).unwrap();
        super::super::links::new(&at.join("real"), &at.join("gone/link")).unwrap();
        super::super::links::new(&at.join("real"), &at.join("link")).unwrap();
        let all = [at.join("link"), at.join("gone")];
        carry_out(Deed::Delete(&all), fine(), &Cancel::new()).unwrap();
        assert!(all.iter().all(|path| path.symlink_metadata().is_err()));
        assert_eq!(
            fs::read_to_string(at.join("real/kept.txt")).unwrap(),
            "kept"
        );
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn each_thing_is_looked_at_again_just_before_it_is_deleted() {
        if !is_silent() {
            return;
        }
        let at = folder("again");
        let all = ["a", "b", "c"].map(|name| at.join(name));
        for path in &all {
            fs::create_dir(path).unwrap();
            fs::write(path.join("in.txt"), "in").unwrap();
        }
        let asked = all.clone();
        let check: Check = Arc::new(move |path| {
            let Some(path) = path else {
                return Ok(());
            };
            assert!(path.join("in.txt").exists(), "nothing of it is gone yet");
            // The second became something else after the first went.
            if path == asked[1] && !asked[0].exists() {
                return Err(io::Error::other("it is another folder now"));
            }
            Ok(())
        });
        let error = carry_out(Deed::Delete(&all), check, &Cancel::new()).unwrap_err();
        assert_eq!(error.to_string(), "it is another folder now");
        assert!(!all[0].exists());
        assert!(all[1..].iter().all(|path| path.join("in.txt").exists()));
        fs::remove_dir_all(at).unwrap();
    }

    /// The calls of the system in their order, as they were written down on Windows Server 2025.
    #[test]
    fn what_changed_during_the_question_is_seen_for_each_thing() {
        on_own_thread(|| {
            let at = folder("asked");
            let all = ["a.txt", "b", "c.txt"].map(|name| at.join(name));
            let within = all[1].join("in.txt");
            fs::create_dir(&all[1]).unwrap();
            for file in [&all[0], &within, &all[2]] {
                fs::write(file, "seen").unwrap();
            }
            let item = |path: &PathBuf| item(&wide::plain(path)).unwrap().0;
            let items = all.each_ref().map(item);
            let refused = [item(&all[0]), item(&within), item(&all[2])];
            let called = items.each_ref().map(|item| place(item).unwrap());
            let check: Check = Arc::new(move |path| {
                let Some(path) = path else { return Ok(()) };
                let file = if path.is_dir() { &within } else { path };
                (fs::read(file)? == b"seen")
                    .then_some(())
                    .ok_or_else(|| io::Error::other("it is another now"))
            });
            let seen = Arc::new(Mutex::new(Seen::default()));
            let watcher: IFileOperationProgressSink = Watcher {
                seen: Arc::clone(&seen),
                cancel: Cancel::new(),
                check,
                going: called.into_iter().zip(all.clone()).collect(),
                looked_at: Mutex::default(),
                folder: None,
            }
            .into();
            let none = None::<&IShellItem>;
            let before = |item: &IShellItem| unsafe { watcher.PreDeleteItem(0, item) };
            let after =
                |item: &IShellItem, how| unsafe { watcher.PostDeleteItem(0, item, how, none) };
            // Of a folder it may be what is in it that Windows refuses.
            for (item, refused) in items.iter().zip(&refused) {
                before(item).unwrap();
                after(refused, COPYENGINE_E_REQUIRES_ELEVATION).unwrap();
            }
            fs::write(all[1].join("in.txt"), "another").unwrap();
            fs::write(&all[2], "another").unwrap();
            before(&items[0]).unwrap();
            after(&items[0], HRESULT(0)).unwrap();
            for other in &items[1..] {
                before(other).unwrap_err();
                let changed = lock(&seen).changed.take().unwrap();
                assert_eq!(changed.to_string(), "it is another now");
            }
            fs::remove_dir_all(at).unwrap();
        })
        .unwrap();
    }

    #[test]
    fn what_is_in_a_folder_does_not_stand_for_what_was_not_copied() {
        let all = [PathBuf::from(r"C:\deep"), PathBuf::from(r"C:\b.txt")];
        let deed = Deed::Copy(&all, Path::new(r"D:\"));
        let of = |landed: usize| Seen {
            done: vec![None; 5],
            landed,
            ..Seen::default()
        };
        assert!(settle(deed, 2, &of(1), false).is_err());
        assert!(settle(deed, 2, &of(2), true).is_err());
        settle(deed, 2, &of(2), false).unwrap();
    }

    #[test]
    fn what_changed_while_the_question_stood_there_is_left_alone() {
        if !is_silent() {
            return;
        }
        let at = folder("changed");
        fs::write(at.join("a.txt"), "a").unwrap();
        let asked = std::sync::atomic::AtomicUsize::new(0);
        // The first time is before the question, the second when the system begins.
        let check: Check = Arc::new(move |_| {
            let times = asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            (times == 0)
                .then_some(())
                .ok_or_else(|| io::Error::other("it is another file now"))
        });
        let all = [at.join("a.txt")];
        let error = carry_out(Deed::Delete(&all), check, &Cancel::new()).unwrap_err();
        assert_eq!(error.to_string(), "it is another file now");
        assert!(all[0].exists());
        let cancel = Cancel::new();
        cancel.cancel();
        let error = carry_out(Deed::Delete(&all), fine(), &cancel).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert!(all[0].exists());
        fs::remove_dir_all(at).unwrap();
    }
}
