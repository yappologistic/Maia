//! Files, where the systems differ.

use std::ffi::{OsStr, OsString};
use std::fs::{File, FileType, Metadata, OpenOptions, Permissions, TryLockError};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::Duration;

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_BUSY, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION,
    ERROR_USER_MAPPED_FILE,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ADD_FILE, FILE_ATTRIBUTE_HIDDEN, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_DELETE_ON_CLOSE,
    FILE_WRITE_DATA, MOVE_FILE_FLAGS, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW,
};

pub(crate) use super::copying::from_the_disk;
use super::{attributes, watch, wide};
use crate::files::Attributes;
use crate::names::Unfit;

/// Opens the file that has this very name. Nothing among the files of a folder makes that wait here.
pub(crate) fn open(options: &mut OpenOptions, path: &Path) -> io::Result<File> {
    options.open(wide::whole(path)?)
}

/// A new file has the permissions of its folder, which is how the system gives them.
pub(crate) fn with_rights_of<'a>(
    options: &'a mut OpenOptions,
    _replaced: Option<&Metadata>,
) -> &'a mut OpenOptions {
    options
}

/// The person's own folders are for the person only already, and what is in them takes that over.
pub(crate) fn private_folder(path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(path)
}

/// What tells one writing of a file from the next, besides its length.
pub(crate) fn stamp(about: &Metadata) -> (u64, u64, i64, i64) {
    let written = i64::try_from(about.last_write_time()).unwrap_or(i64::MAX);
    (about.creation_time(), about.file_size(), written, 0)
}

/// Locks `folder` for this process, or says that another one has it. Folders have no locks here,
/// so it is a hidden file in it, which the system takes away with whoever made it.
pub(crate) fn lock_folder(folder: &Path) -> Result<File, TryLockError> {
    let made = OpenOptions::new()
        .write(true)
        .create(true)
        .share_mode(0)
        .attributes(FILE_ATTRIBUTE_HIDDEN.0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(folder.join(".turn"));
    made.map_err(|error| {
        // The second is said of one that is just going away.
        if is_held(&error) {
            TryLockError::WouldBlock
        } else {
            TryLockError::Error(error)
        }
    })
}

/// How many milliseconds are waited for a file or folder that cannot be moved, or a file that cannot
/// be replaced. Whoever looks at new files, as programs against viruses do, keeps them and the folder
/// they are in where they are for a moment.
const WAITS: [u64; 5] = [5, 15, 40, 80, 160];

pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    rename(from, to, MOVE_FILE_FLAGS(0))
}

/// The same, and the disk has the new name before this returns, which takes a few milliseconds.
pub(super) fn rename_settled(from: &Path, to: &Path) -> io::Result<()> {
    rename(from, to, MOVEFILE_WRITE_THROUGH)
}

/// `flags` never say that something may be written over, or copied to another disk.
fn rename(from: &Path, to: &Path, flags: MOVE_FILE_FLAGS) -> io::Result<()> {
    // Of a file, that access is denied says that this person may not. Of a folder it may also say
    // that something in it is open.
    let is_kept = |error: &io::Error| is_in_use(error) || is_held(error) && from.is_dir();
    match move_new(from, to, flags) {
        Err(error) if is_kept(&error) => {}
        done => return done,
    }
    let _aside = watch::aside(from);
    until_free(is_kept, || move_new(from, to, flags))
}

/// Gives the file at `from` the name `to`, over what has it.
pub(crate) fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (wide::whole(from)?, wide::whole(to)?);
    until_free(is_held, || std::fs::rename(&from, &to))
}

/// Does it again for as long as it fails because somebody has the file or folder.
fn until_free(
    is_kept: impl Fn(&io::Error) -> bool,
    act: impl Fn() -> io::Result<()>,
) -> io::Result<()> {
    for wait in WAITS {
        match act() {
            Err(error) if is_kept(&error) => std::thread::sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    act()
}

/// Whether somebody has it open, or something in it.
fn is_held(error: &io::Error) -> bool {
    let codes = [ERROR_SHARING_VIOLATION, ERROR_ACCESS_DENIED].map(|code| code.0 as i32);
    error
        .raw_os_error()
        .is_some_and(|code| codes.contains(&code))
}

fn move_new(from: &Path, to: &Path, flags: MOVE_FILE_FLAGS) -> io::Result<()> {
    let (from, to) = (wide::path(from)?, wide::path(to)?);
    // SAFETY: both texts end in a nul and live through the call.
    unsafe { MoveFileExW(&from, &to, flags) }.map_err(|error| wide::error(&error))
}

/// The system has no step that swaps two files.
pub(crate) fn swap(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// `path` whole, as every program can be given it. Windows takes a dot or a blank off the end of a
/// name, so a file that has one there, or is in a folder that has, would be taken for another one.
pub(crate) fn whole(path: &Path) -> io::Result<PathBuf> {
    let whole = std::path::absolute(path)?;
    let mut there = whole.components().rev();
    let is_same = path
        .components()
        .rev()
        .take_while(|part| matches!(part, Component::Normal(_)))
        .all(|name| there.next() == Some(name));
    is_same.then_some(whole).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Programs of Windows cannot open this name",
        )
    })
}

/// `path` for the calls of the standard library, which find what has this very name by it.
pub(crate) fn itself(path: &Path) -> io::Result<PathBuf> {
    wide::whole(path)
}

pub(crate) fn real(path: &Path) -> io::Result<PathBuf> {
    let real = wide::whole(path)?.canonicalize()?;
    Ok(wide::plain(&real))
}

/// The system has a call for exactly this. It moves over all that is not the content: rights,
/// attributes, streams and the time the file was made.
pub(crate) fn take_place(new: &Path, old: &Path, aside: &Path) -> io::Result<()> {
    let is_there = |path: &Path| Ok::<_, io::Error>(wide::whole(path)?.symlink_metadata().is_ok());
    if is_there(aside)? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let (new_name, old_name, aside_name) = (wide::path(new)?, wide::path(old)?, wide::path(aside)?);
    let flags = REPLACEFILE_IGNORE_MERGE_ERRORS;
    // SAFETY: the texts end in a nul and live through the call; what is reserved is left out.
    let replaced = unsafe {
        ReplaceFileW(
            &old_name,
            &new_name,
            wide::pointer(&aside_name),
            flags,
            None,
            None,
        )
    };
    let Err(error) = replaced else { return Ok(()) };
    let error = wide::error(&error);
    // It may stop half way, with the old one at its other name.
    if !is_there(old)? && is_there(aside)? {
        rename_new(aside, old)?;
    }
    Err(error)
}

pub(crate) fn read_at(file: &File, into: &mut [u8], at: u64) -> io::Result<usize> {
    file.seek_read(into, at)
}

/// The name that these bytes are, as [`std::ffi::OsStr::as_encoded_bytes`] gave them: UTF-8 with
/// the halves of letters that the system lets stand alone. What is neither becomes `�`.
pub(crate) fn name(bytes: Vec<u8>) -> OsString {
    let mut bytes = match String::from_utf8(bytes) {
        Ok(text) => return text.into(),
        Err(error) => error.into_bytes(),
    };
    let mut wide = Vec::with_capacity(bytes.len());
    while !bytes.is_empty() {
        let good = match std::str::from_utf8(&bytes) {
            Ok(all) => all.len(),
            Err(error) => error.valid_up_to(),
        };
        let bad = bytes.split_off(good);
        wide.extend(String::from_utf8_lossy(&bytes).encode_utf16());
        let used = match bad.as_slice() {
            [] => 0,
            [0xed, high @ 0xa0..=0xbf, low @ 0x80..=0xbf, ..] => {
                wide.push(0xd000 | u16::from(high & 0x3f) << 6 | u16::from(low & 0x3f));
                3
            }
            _ => {
                wide.push(0xfffd);
                1
            }
        };
        bytes = bad.get(used..).unwrap_or_default().to_vec();
    }
    OsString::from_wide(&wide)
}

/// The path that the system answers with.
pub(super) fn from_wide(path: &[u16]) -> PathBuf {
    OsString::from_wide(path).into()
}

/// The name that these bytes already are.
pub(crate) fn borrowed(bytes: &[u8]) -> Option<&OsStr> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Some(OsStr::new(text));
    }
    let made = name(bytes.to_vec());
    // SAFETY: they are the very bytes of a name that is there.
    (made.as_encoded_bytes() == bytes)
        .then(|| unsafe { OsStr::from_encoded_bytes_unchecked(bytes) })
}

pub(crate) fn unfit(name: &OsStr) -> Option<Unfit> {
    let bytes = name.as_encoded_bytes();
    let stands = |byte: &&u8| matches!(byte, 0..32 | b'/') || br#"<>:"|?*\"#.contains(byte);
    if let Some(&stands) = bytes.iter().find(stands) {
        return Some(Unfit::Letter(stands.into()));
    }
    if name.encode_wide().count() > 255 {
        return Some(Unfit::Length);
    }
    if is_device(&name.to_string_lossy()) {
        return Some(Unfit::Device);
    }
    let last = bytes.last().filter(|last| matches!(last, b'.' | b' '));
    last.map(|_| Unfit::End)
}

/// Whether older programs, and older versions of the system, take `name` for a device: whatever
/// comes after a dot does not count.
fn is_device(name: &str) -> bool {
    const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];
    let name = name.split(['.', ':']).next().unwrap_or_default();
    let name = name.trim_end().to_lowercase();
    let port = name.strip_prefix("com").or(name.strip_prefix("lpt"));
    let is_port = port.is_some_and(|number| {
        let mut letters = number.chars();
        let one = letters
            .next()
            .is_some_and(|one| "0123456789¹²³".contains(one));
        one && letters.next().is_none()
    });
    is_port || DEVICES.contains(&name.as_str())
}

/// Whether this person may write to the file at `path`, or make files in the folder there.
pub(crate) fn may_write(path: &Path) -> bool {
    let Ok(path) = wide::whole(path) else {
        return false;
    };
    // Asked by opening it for that, which changes nothing. No other question tells: who may do
    // what depends on more than the file.
    let mut options = OpenOptions::new();
    options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0);
    if path.is_dir() {
        options.access_mode(FILE_ADD_FILE.0);
    } else {
        options.access_mode(FILE_WRITE_DATA.0);
    }
    options.open(path).is_ok()
}

/// The same as with [`private_folder`].
pub(crate) fn new_private_folder(path: &Path) -> io::Result<()> {
    std::fs::create_dir(path)
}

/// The folders of a person are open to nobody else.
pub(crate) fn is_ours(_about: &Metadata) -> bool {
    true
}

pub(crate) fn writable(rights: &Permissions) -> Permissions {
    let mut rights = rights.clone();
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "that is about systems where it opens a file to everybody"
    )]
    rights.set_readonly(false);
    rights
}

/// Those there are here look like files.
pub(crate) fn is_socket(_kind: FileType) -> bool {
    false
}

pub(crate) fn is_in_use(error: &io::Error) -> bool {
    let known = [
        ERROR_SHARING_VIOLATION,
        ERROR_LOCK_VIOLATION,
        ERROR_BUSY,
        ERROR_USER_MAPPED_FILE,
    ];
    let known = known.map(|code| code.0 as i32);
    error
        .raw_os_error()
        .is_some_and(|code| known.contains(&code))
}

pub(crate) fn copy_attributes(from: &File, to: &File, which: Attributes) {
    attributes::copy(from, to, which);
}

/// Whether the file at `path` is a program. Scripts are not: the system hands them to a shell,
/// which takes their arguments apart in its own way.
pub(crate) fn is_program(path: &Path) -> bool {
    path.extension()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("exe") || kind.eq_ignore_ascii_case("com"))
        && std::fs::metadata(path).is_ok_and(|about| about.is_file())
}

/// What stays as it is in the path of an address, besides letters and digits. Only the letter of
/// a drive is followed by a colon.
pub(crate) const PLAIN: &[u8] = b"/-_.~:";

/// The host and path of the `file://` address of an absolute path.
pub(crate) fn address(path: &Path) -> (String, Vec<u8>) {
    let path = wide::plain(path);
    let mut host = String::new();
    let mut out = Vec::new();
    for part in path.components() {
        match part {
            Component::Prefix(prefix) => {
                out.push(b'/');
                if let Prefix::UNC(server, share) = prefix.kind() {
                    host = server.to_string_lossy().into_owned();
                    out.extend(share.as_encoded_bytes());
                } else {
                    out.extend(prefix.as_os_str().as_encoded_bytes());
                }
            }
            Component::RootDir => out.push(b'/'),
            other => {
                if out.last() != Some(&b'/') {
                    out.push(b'/');
                }
                out.extend(other.as_os_str().as_encoded_bytes());
            }
        }
    }
    (host, out)
}

/// The path that a `file://` address names. One of another host names nothing: only asking for
/// such a path sends that host who the person is.
pub(crate) fn from_address(host: &str, path: Vec<u8>) -> Option<PathBuf> {
    let here = host.is_empty() || host.eq_ignore_ascii_case("localhost");
    let [b'/', drive, b':', ..] = path.as_slice() else {
        return None;
    };
    if !here || !drive.is_ascii_alphabetic() {
        return None;
    }
    let path = path.into_iter().skip(1);
    let path = path
        .map(|byte| if byte == b'/' { b'\\' } else { byte })
        .collect();
    let path = PathBuf::from(name(path));
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_comes_back_from_its_bytes() {
        for wide in [
            &[0x61, 0x62][..],
            &[0xe9, 0x20ac],
            &[0xd83c, 0xdf0a],
            &[0x61, 0xd800, 0x62],
            &[0xdc00],
        ] {
            let there = OsString::from_wide(wide);
            assert_eq!(name(there.as_encoded_bytes().to_vec()), there);
            assert_eq!(borrowed(there.as_encoded_bytes()), Some(there.as_os_str()));
        }
    }

    #[test]
    fn any_name_comes_back_from_its_bytes_and_any_path_from_its_address() {
        maia_testkit::cases(500, |dice| {
            let name = wide::tests::any_name(dice);
            let bytes = name.as_encoded_bytes();
            assert_eq!(super::name(bytes.to_vec()), name);
            assert_eq!(borrowed(bytes), Some(name.as_os_str()));
            let path = Path::new(r"C:\")
                .join(&name)
                .join(wide::tests::any_name(dice));
            assert_eq!(
                crate::uri::to_path(&crate::uri::from_path(&path)),
                Some(path)
            );
            // What is no name is not taken for one, and nothing breaks.
            let bytes = dice.bytes(12);
            let made = super::name(bytes.clone());
            let is_name = made.as_encoded_bytes() == bytes;
            assert_eq!(
                borrowed(&bytes).map(OsStr::to_owned),
                is_name.then_some(made)
            );
        });
    }

    #[test]
    fn bytes_that_are_no_name_are_not_taken_for_one() {
        // A letter of another alphabet, and one letter in two halves.
        for bytes in [&b"a\xe9b"[..], b"\xed\xa0\xbc\xed\xbc\x8a", b"\xed\xa0"] {
            assert_eq!(borrowed(bytes), None);
        }
    }

    #[test]
    fn names_that_only_make_trouble_are_refused() {
        let is = |name: &str| unfit(OsStr::new(name));
        for name in [
            "CON", "nul.txt", "Aux .c", "com1", "LPT9.a.b", "COM¹", "conin$",
        ] {
            assert_eq!(is(name), Some(Unfit::Device), "{name}");
        }
        for name in ["com10", "contract", "null", "lpt", "a.nul"] {
            assert_eq!(is(name), None, "{name}");
        }
        for letter in r#"<>:"|?*\"#.chars() {
            assert_eq!(is(&format!("a{letter}b")), Some(Unfit::Letter(letter)));
        }
        assert_eq!((is("a."), is("a ")), (Some(Unfit::End), Some(Unfit::End)));
    }

    #[test]
    fn a_real_path_is_written_plainly() {
        let folder = std::env::temp_dir();
        let path = real(&folder.join(".")).unwrap();
        assert!(path.is_absolute() && !path.to_str().unwrap().starts_with(r"\\?\"));
        assert!(real(&folder.join("nothing is called this")).is_err());
    }

    #[test]
    fn names_that_windows_would_change_are_refused() {
        for name in ["a.txt.", "a.txt ", "a. .", r"dir.\a.txt"] {
            assert!(whole(&Path::new(r"C:\x").join(name)).is_err(), "{name}");
        }
        for path in [r"C:\x\a.txt", r"C:\y\..\x\a.txt"] {
            let whole = whole(Path::new(path)).unwrap();
            assert_eq!(whole, Path::new(r"C:\x\a.txt"));
        }
        assert!(whole(Path::new(r"C:\")).is_ok());
    }

    #[test]
    fn a_real_path_is_that_of_the_very_name() {
        let folder = std::env::temp_dir().join(format!("maia-real-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("a")).unwrap();
        let dotted = folder.join("a.");
        std::fs::create_dir(wide::whole(&dotted).unwrap()).unwrap();
        let ends = |path: &Path| real(path).unwrap().file_name().map(OsStr::to_owned);
        assert_eq!(ends(&dotted).unwrap(), "a.");
        assert_eq!(ends(&folder.join("a")).unwrap(), "a");
        std::fs::remove_dir_all(wide::whole(&folder).unwrap()).unwrap();
    }

    #[test]
    fn a_file_or_folder_with_a_dot_at_its_end_is_itself_in_every_call() {
        let top = maia_testkit::TempFolder::new();
        let folder = top.path().join("Smith et al.");
        let whole = |path: &Path| wide::whole(path).unwrap();
        std::fs::create_dir(whole(&folder)).unwrap();
        for at in [top.path(), &folder] {
            let (new, old, aside) = (at.join("new"), at.join("old."), at.join("aside "));
            let write = |path: &Path, text: &str| std::fs::write(whole(path), text).unwrap();
            let read = |path: &Path| std::fs::read_to_string(whole(path)).unwrap();
            write(&new, "new");
            write(&old, "old");
            assert!(may_write(at) && may_write(&old));
            rename_over(&new, &old).unwrap();
            assert_eq!(read(&old), "new");
            write(&new, "newer");
            write(&aside, "mine");
            let taken = take_place(&new, &old, &aside).unwrap_err();
            assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!((read(&old), read(&aside)), ("new".into(), "mine".into()));
            let id = crate::folder::About::at(&old).unwrap().id;
            let file = File::open(whole(&old)).unwrap();
            assert_eq!(crate::folder::About::of(&file).unwrap().id, id);
        }
        assert!(watch::Watcher::new().unwrap().add(&folder).is_ok());
    }

    #[test]
    fn a_file_that_somebody_looks_at_is_replaced_and_renamed_a_moment_later() {
        let folder = std::env::temp_dir().join(format!("maia-over-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (new, old) = (folder.join("new"), folder.join("old"));
        std::fs::write(&new, "new").unwrap();
        std::fs::write(&old, "old").unwrap();
        // As one that looks for viruses does: others may read it, and not take it away.
        let looks = OpenOptions::new().read(true).share_mode(1).open(&old);
        let looks = looks.unwrap();
        std::thread::scope(|threads| {
            threads.spawn(|| {
                std::thread::sleep(Duration::from_millis(50));
                drop(looks);
            });
            rename_over(&new, &old).unwrap();
        });
        assert_eq!(std::fs::read(&old).unwrap(), b"new");
        let looks = OpenOptions::new().read(true).share_mode(1).open(&old);
        let looks = looks.unwrap();
        std::thread::scope(|threads| {
            threads.spawn(|| {
                std::thread::sleep(Duration::from_millis(50));
                drop(looks);
            });
            rename_new(&old, &new).unwrap();
        });
        assert_eq!(std::fs::read(&new).unwrap(), b"new");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn addresses_have_drives_and_hosts() {
        let is = |path: &str, host: &str, rest: &str| {
            let (found, bytes) = address(Path::new(path));
            assert_eq!((found.as_str(), bytes.as_slice()), (host, rest.as_bytes()));
        };
        is(r"C:\", "", "/C:/");
        is(r"C:\a b\c", "", "/C:/a b/c");
        is(r"\\?\C:\a", "", "/C:/a");
        is(r"\\server\share\x", "server", "/share/x");
        let from = |host: &str, path: &str| from_address(host, path.into());
        assert_eq!(from("", "/C:/a b"), Some(r"C:\a b".into()));
        assert_eq!(from("localhost", "/c:/"), Some(r"c:\".into()));
        assert_eq!(from("server", "/share/x"), None);
        assert_eq!(from("", "/etc/x"), None);
        assert_eq!(from("", "/C:x"), None);
    }
}
