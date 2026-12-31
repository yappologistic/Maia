//! An open folder. The system does little by the handle of a folder, so what is done in one goes
//! by its path, and it is the open handle that keeps the path true: while a folder is open,
//! neither it nor any above it can be renamed, taken away or swapped for a link.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::{File, FileTimes, OpenOptions};
use std::io;
use std::mem::{MaybeUninit, offset_of};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use windows::Win32::Foundation::{
    ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, ERROR_NOT_SUPPORTED,
    HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN,
    FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM,
    FILE_ATTRIBUTE_TAG_INFO, FILE_BASIC_INFO, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_DISPOSITION_INFO_EX_FLAGS,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_ID_BOTH_DIR_INFO, FILE_ID_EXTD_DIR_INFO, FILE_ID_INFO, FILE_INFO_BY_HANDLE_CLASS,
    FILE_LIST_DIRECTORY, FILE_NAME_NORMALIZED, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_MODE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_STANDARD_INFO, FILE_WRITE_ATTRIBUTES,
    FileAttributeTagInfo, FileBasicInfo, FileDispositionInfo, FileDispositionInfoEx,
    FileIdBothDirectoryInfo, FileIdBothDirectoryRestartInfo, FileIdExtdDirectoryInfo,
    FileIdExtdDirectoryRestartInfo, FileIdInfo, FileStandardInfo, GetDriveTypeW,
    GetFileInformationByHandle, GetFileInformationByHandleEx, GetFinalPathNameByHandleW,
    GetVolumePathNameW, SetFileInformationByHandle,
};
use windows::Win32::System::SystemServices::{IO_REPARSE_TAG_AF_UNIX, IO_REPARSE_TAG_APPEXECLINK};

use super::{attributes, cloud, copying, disk, links, wide};
use crate::files::Attributes;
use crate::folder::{About, Id, Kind, Medium};
use crate::names::unfit;

/// An open folder.
#[derive(Debug)]
pub struct Folder {
    open: File,
    /// Where it is, with every link on the way followed.
    path: PathBuf,
    id: Id,
    is_hidden: bool,
    is_away: bool,
    /// It cannot be renamed or taken away while it is open.
    held: bool,
}

impl Folder {
    /// Opens the folder at `path` for reading. With `follow` off, a link in its last place is
    /// refused.
    pub fn open(path: &Path, follow: bool) -> io::Result<Self> {
        Self::opened(path, follow, false)
    }

    /// Opens the folder at `path`, links followed, to change what is in it. Until it is closed
    /// this very folder is worked in: nobody can put another one in its place.
    pub fn hold(path: &Path) -> io::Result<Self> {
        Self::opened(path, true, true)
    }

    /// Opens the folder `name` in this one, for the same. A link is refused.
    pub fn enter(&self, name: &OsStr) -> io::Result<Self> {
        Self::opened(&self.at(name)?, false, self.held)
    }

    fn opened(path: &Path, follow: bool, held: bool) -> io::Result<Self> {
        let path = if path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            path
        };
        let mut sharing = FILE_SHARE_READ | FILE_SHARE_WRITE;
        if !held {
            sharing |= FILE_SHARE_DELETE;
        }
        let rights = FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES;
        let mut flags = FILE_FLAG_BACKUP_SEMANTICS;
        if !follow {
            flags |= FILE_FLAG_OPEN_REPARSE_POINT;
        }
        let path = wide::whole(path)?;
        let open = OpenOptions::new()
            .access_mode(rights.0)
            .share_mode(sharing.0)
            .custom_flags(flags.0)
            .open(&path)?;
        let about = about(&open)?;
        if about.kind != Kind::Folder {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        // A link on the way there can be turned elsewhere while the folder itself is held.
        let path = if follow {
            real(&open).unwrap_or(path)
        } else {
            path
        };
        Ok(Self {
            open,
            path,
            id: about.id,
            is_hidden: about.is_hidden,
            is_away: about.is_away,
            held,
        })
    }

    /// The path of `name` in it. What leads elsewhere is no name.
    fn at(&self, name: &OsStr) -> io::Result<PathBuf> {
        let bytes = name.as_encoded_bytes();
        let leads = |byte: &u8| matches!(byte, b'\\' | b'/' | b':' | 0);
        if matches!(bytes, b"" | b"." | b"..") || bytes.iter().any(leads) {
            return Err(io::ErrorKind::InvalidFilename.into());
        }
        Ok(self.path.join(name))
    }

    /// The path that something new of this `name` gets. A name that other programs would only
    /// have trouble with is refused, though the disk would take it.
    fn fresh(&self, name: &OsStr) -> io::Result<PathBuf> {
        let path = self.at(name)?;
        match unfit(name) {
            Some(why) => Err(io::Error::new(io::ErrorKind::InvalidFilename, why)),
            None => Ok(path),
        }
    }

    /// Which folder it is.
    pub fn id(&self) -> io::Result<Id> {
        Ok(self.id)
    }

    /// What is known of it.
    pub fn about(&self) -> io::Result<About> {
        about(&self.open)
    }

    /// Whether another disk begins here. Such a folder is a link on this system, and is never
    /// entered as one of the disk it is on.
    pub fn is_mounted(&self) -> bool {
        false
    }

    /// Whether it is marked as one not to show, whatever it is called.
    pub fn is_hidden(&self) -> bool {
        self.is_hidden
    }

    /// Whether reading it has a service on the network bring what is in it.
    pub fn is_away(&self) -> bool {
        self.is_away
    }

    /// What its disk is.
    pub fn medium(&self) -> io::Result<Medium> {
        medium(&self.path)
    }

    /// What `name` in it is.
    pub fn look(&self, name: &OsStr) -> io::Result<About> {
        about(&itself(&self.at(name)?, FILE_READ_ATTRIBUTES.0)?)
    }

    /// Whether a new file under `name` is told from the one before it by its number and the day it
    /// was made. For some seconds the system gives it the day of the one before, and on a disk
    /// without the newer numbers, such as a stick with FAT, it can have the number too.
    pub fn tells_apart(&self, name: &OsStr) -> bool {
        let file = self
            .at(name)
            .and_then(|at| itself(&at, FILE_READ_ATTRIBUTES.0));
        file.is_ok_and(|file| ask::<FILE_ID_INFO>(&file, FileIdInfo).is_ok())
    }

    /// What `name` in it leads to, when that is a link.
    pub fn target(&self, name: &OsStr) -> io::Result<About> {
        let open = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(self.at(name)?)?;
        about(&open)
    }

    /// The length of `name` in it and what it is, where that is all there is to know.
    pub fn size(&self, name: &OsStr) -> io::Result<(u64, Kind)> {
        self.look(name).map(|about| (about.size, about.kind))
    }

    /// What `name` in it is, for whoever takes it away on the strength of that. A file cannot be
    /// written to until what comes with it is closed, and one that is being written to is an
    /// error: its times are only set when the writer is through.
    pub fn look_and_hold(&self, name: &OsStr) -> io::Result<(About, Option<File>)> {
        let seen = self.look(name)?;
        if seen.kind != Kind::File {
            return Ok((seen, None));
        }
        let held = self.file_at_rest(name)?;
        Ok((about(&held)?, Some(held)))
    }

    /// Opens the file `name` for reading. A link is refused.
    pub fn file(&self, name: &OsStr) -> io::Result<File> {
        self.read(
            name,
            true,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        )
    }

    /// The same, where nobody is to write to it before it is closed. An error when somebody
    /// already does.
    pub fn file_at_rest(&self, name: &OsStr) -> io::Result<File> {
        self.read(name, true, FILE_SHARE_READ | FILE_SHARE_DELETE)
    }

    /// The same, but not when its bytes are with a service on the network and would have to come
    /// first.
    pub fn file_here(&self, name: &OsStr) -> io::Result<File> {
        self.read(
            name,
            false,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        )
    }

    fn read(&self, name: &OsStr, from_afar: bool, others: FILE_SHARE_MODE) -> io::Result<File> {
        let path = self.at(name)?;
        // The link itself, should it be one: opened that way, a file whose bytes are with a
        // service would not have them brought, so it is opened once more.
        let seen = about(&itself(&path, FILE_READ_ATTRIBUTES.0)?)?;
        if seen.kind == Kind::Link {
            return Err(io::Error::other("it is a link"));
        }
        if seen.is_away && !from_afar {
            return Err(io::Error::other("it is kept elsewhere"));
        }
        let mut options = OpenOptions::new();
        let file = options.read(true).share_mode(others.0).open(path)?;
        if about(&file)?.id != seen.id {
            return Err(io::Error::other("it changed into something else"));
        }
        Ok(file)
    }

    /// Makes the file `name` and opens it for writing, never one that is there. It has the
    /// rights that its folder gives, which is how the system has it.
    pub fn new_file(&self, name: &OsStr) -> io::Result<File> {
        let mut options = OpenOptions::new();
        // Nobody else writes to it or takes it away before it is whole.
        options
            .read(true)
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ.0);
        options.open(self.fresh(name)?)
    }

    /// The same: who may read it is said by its folder here.
    pub fn new_private_file(&self, name: &OsStr) -> io::Result<File> {
        self.new_file(name)
    }

    /// Makes the folder `name`.
    pub fn new_folder(&self, name: &OsStr) -> io::Result<()> {
        std::fs::create_dir(self.fresh(name)?)
    }

    /// Takes the file or link `name` away; a link goes itself, one to a folder too. That it is
    /// read only does not keep it, as whoever may change the folder may do this elsewhere.
    pub fn remove_file(&self, name: &OsStr) -> io::Result<()> {
        let file = itself(&self.at(name)?, DELETE.0 | FILE_READ_ATTRIBUTES.0)?;
        if about(&file)?.kind == Kind::Folder {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        remove(&file)
    }

    /// Takes the empty folder `name` away.
    pub fn remove_folder(&self, name: &OsStr) -> io::Result<()> {
        let folder = itself(&self.at(name)?, DELETE.0 | FILE_READ_ATTRIBUTES.0)?;
        if about(&folder)?.kind != Kind::Folder {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        remove(&folder)
    }

    /// Lets its owner change what is in it. A folder that is read only does not keep anybody
    /// from that here.
    pub fn unlock(&self) -> io::Result<()> {
        Ok(())
    }

    /// Moves `name` to `to_name` in `to`, if nothing is there.
    pub fn rename_new(&self, name: &OsStr, to: &Self, to_name: &OsStr) -> io::Result<()> {
        disk::rename_new(&self.at(name)?, &to.fresh(to_name)?)
    }

    /// The same, for whoever deletes something else next because this is there now: the disk has
    /// the new name before this returns.
    pub fn rename_settled(&self, name: &OsStr, to: &Self, to_name: &OsStr) -> io::Result<()> {
        disk::rename_settled(&self.at(name)?, &to.fresh(to_name)?)
    }

    /// Makes `name` a link to `target`.
    pub fn new_link(&self, name: &OsStr, target: &Path) -> io::Result<()> {
        links::new(target, &self.fresh(name)?)
    }

    /// Makes `to_name` in `to` the link that `name` is, with its dates.
    pub fn copy_link(&self, name: &OsStr, to: &Self, to_name: &OsStr) -> io::Result<()> {
        links::copy(&self.at(name)?, &to.fresh(to_name)?)?;
        if let Ok(about) = self.look(name) {
            let _ = date(&to.at(to_name)?, &about);
        }
        Ok(())
    }

    /// Copies the open file `source` to `name`, where nothing may be, with its other streams and
    /// its marks. `step` is told how many bytes are there by now, and ends it with an error;
    /// after any error nothing is left of it.
    pub fn copy_file(
        &self,
        source: &File,
        name: &OsStr,
        step: &mut dyn FnMut(u64) -> io::Result<()>,
    ) -> io::Result<()> {
        let to = self.fresh(name)?;
        copying::copy(&real(source)?, &to, step).map_err(|(error, made)| {
            // The system takes it away itself, but does not say when it could not.
            if made.is_some() && self.look(name).ok().map(|there| there.id) == made {
                let _ = self.remove_file(name);
            }
            error
        })
    }

    /// Gives the file `name` the dates of `about` and, `moved`, the moment that `source` was made.
    /// With `settle`, all of it is on the disk afterwards.
    pub fn finish_file(
        &self,
        name: &OsStr,
        (source, about): (&File, &About),
        moved: bool,
        settle: bool,
    ) -> io::Result<()> {
        let path = self.at(name)?;
        if settle {
            // Only somebody who may write to a file can have all of it reach the disk.
            let rights = std::fs::metadata(&path)?.permissions();
            if rights.readonly() {
                std::fs::set_permissions(&path, disk::writable(&rights))?;
            }
            OpenOptions::new().write(true).open(&path)?.sync_all()?;
        }
        let _ = date(&path, about);
        // Not every disk can keep all of that. The read only mark comes back with the others.
        let _ = attributes::mark(source, &path, moved);
        Ok(())
    }

    /// Gives it what the disk keeps of `from` besides names, dates and rights.
    pub fn copy_attributes(&self, from: &Self, which: Attributes) {
        attributes::copy(&from.open, &self.open, which);
    }

    /// Gives it the dates of another.
    pub fn set_dates(&self, of: &About) -> io::Result<()> {
        date(&self.path, of)
    }

    /// Only an administrator can have a whole disk write what it still holds. Whoever needs to
    /// know that a file is on it asks for that file (see [`FLUSH`](crate::can::FLUSH)).
    pub fn flush(&self) -> io::Result<()> {
        Ok(())
    }

    /// The system has no step that swaps two files.
    pub fn swap(&self, _: &OsStr, _: &Self, _: &OsStr) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Opens what is at `path` itself, a link too, for `rights` and in nobody's way.
pub(super) fn itself(path: &Path, rights: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(rights)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path)
}

/// Gives what is at `path` the dates of another, a link itself.
fn date(path: &Path, of: &About) -> io::Result<()> {
    let file = itself(path, FILE_WRITE_ATTRIBUTES.0)?;
    let dates = FileTimes::new().set_accessed(of.accessed);
    file.set_times(dates.set_modified(of.modified))
}

/// Takes the open file or empty folder away.
fn remove(file: &File) -> io::Result<()> {
    let flags = FILE_DISPOSITION_FLAG_DELETE.0
        | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0
        | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE.0;
    let whole = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_INFO_EX_FLAGS(flags),
    };
    match tell(file, FileDispositionInfoEx, &whole) {
        // A disk or a system that does not know the newer way.
        Err(error) if is_unknown(&error) => {}
        done => return done,
    }
    let mut basic: FILE_BASIC_INFO = ask(file, FileBasicInfo)?;
    let read_only = basic.FileAttributes & FILE_ATTRIBUTE_READONLY.0;
    if read_only != 0 {
        basic.FileAttributes &= !read_only;
        // The handle that takes it away may do no more, and there is one for each right.
        let open = real(file).and_then(|path| itself(&path, FILE_WRITE_ATTRIBUTES.0))?;
        tell(&open, FileBasicInfo, &basic)?;
    }
    tell(
        file,
        FileDispositionInfo,
        &FILE_DISPOSITION_INFO { DeleteFile: 1 },
    )
}

/// Whether a disk or an older system does not know what it was asked for.
fn is_unknown(error: &io::Error) -> bool {
    let codes = [
        ERROR_INVALID_PARAMETER,
        ERROR_NOT_SUPPORTED,
        ERROR_INVALID_FUNCTION,
    ];
    let code = error.raw_os_error();
    codes.iter().any(|known| Some(known.0 as i32) == code)
}

fn handle(file: &File) -> HANDLE {
    HANDLE(file.as_raw_handle())
}

/// Asks the system something about an open file. `T` is what it answers `class` with.
pub(super) fn ask<T: Default>(file: &File, class: FILE_INFO_BY_HANDLE_CLASS) -> io::Result<T> {
    let mut answer = T::default();
    let at: *mut c_void = (&raw mut answer).cast();
    // SAFETY: the handle is open through the call, and no more is written than `answer` has room
    // for. All that is asked for with this is numbers, for which any bytes are good.
    unsafe { GetFileInformationByHandleEx(handle(file), class, at, size_of::<T>() as u32) }
        .map_err(|error| wide::error(&error))?;
    Ok(answer)
}

/// Sets something about an open file. `T` is what the system takes `class` with.
pub(super) fn tell<T>(file: &File, class: FILE_INFO_BY_HANDLE_CLASS, what: &T) -> io::Result<()> {
    let at: *const c_void = std::ptr::from_ref(what).cast();
    // SAFETY: the handle is open through the call, and no more is read than `what` has.
    unsafe { SetFileInformationByHandle(handle(file), class, at, size_of::<T>() as u32) }
        .map_err(|error| wide::error(&error))
}

/// Which file it is: by the number that every disk since version 8 gives, else by the older one.
pub(crate) fn id_of(file: &File) -> io::Result<Id> {
    if let Ok(id) = ask::<FILE_ID_INFO>(file, FileIdInfo) {
        return Ok(Id {
            disk: id.VolumeSerialNumber,
            number: u128::from_le_bytes(id.FileId.Identifier),
        });
    }
    let mut about = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open through the call, which writes to `about` alone.
    unsafe { GetFileInformationByHandle(handle(file), &raw mut about) }
        .map_err(|error| wide::error(&error))?;
    Ok(Id {
        disk: about.dwVolumeSerialNumber.into(),
        number: u128::from(about.nFileIndexHigh) << 32 | u128::from(about.nFileIndexLow),
    })
}

/// What an open file is.
pub(crate) fn about(file: &File) -> io::Result<About> {
    let basic: FILE_BASIC_INFO = ask(file, FileBasicInfo)?;
    let standard: FILE_STANDARD_INFO = ask(file, FileStandardInfo)?;
    let attributes = FILE_FLAGS_AND_ATTRIBUTES(basic.FileAttributes);
    let tag = if attributes.contains(FILE_ATTRIBUTE_REPARSE_POINT) {
        ask::<FILE_ATTRIBUTE_TAG_INFO>(file, FileAttributeTagInfo)?.ReparseTag
    } else {
        0
    };
    Ok(About {
        kind: kind(attributes, tag),
        id: id_of(file)?,
        size: length(standard.EndOfFile),
        used: length(standard.AllocationSize),
        links: standard.NumberOfLinks.into(),
        accessed: moment(basic.LastAccessTime),
        modified: moment(basic.LastWriteTime),
        changed: moment(basic.ChangeTime),
        created: Some(moment(basic.CreationTime)),
        is_hidden: attributes.contains(FILE_ATTRIBUTE_HIDDEN),
        is_system: attributes.contains(FILE_ATTRIBUTE_SYSTEM),
        is_away: cloud::is_away(attributes.0),
        rights: None,
    })
}

/// The same of what is at `path`, links followed.
pub(crate) fn about_at(path: &Path) -> io::Result<About> {
    let mut options = OpenOptions::new();
    options.access_mode(FILE_READ_ATTRIBUTES.0);
    options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0);
    about(&options.open(wide::whole(path)?)?)
}

fn kind(attributes: FILE_FLAGS_AND_ATTRIBUTES, tag: u32) -> Kind {
    /// Set in the tag of everything that stands for another name: symbolic links, junctions and
    /// folders where a disk is mounted. Others, such as those of a file kept by a service, stand
    /// for the file itself.
    const LEADS: u32 = 0x2000_0000;
    if attributes.contains(FILE_ATTRIBUTE_REPARSE_POINT) {
        if tag & LEADS != 0 {
            return Kind::Link;
        }
        if [IO_REPARSE_TAG_AF_UNIX, IO_REPARSE_TAG_APPEXECLINK].contains(&tag) {
            return Kind::Special;
        }
    }
    if attributes.contains(FILE_ATTRIBUTE_DIRECTORY) {
        Kind::Folder
    } else {
        Kind::File
    }
}

fn length(length: i64) -> u64 {
    u64::try_from(length).unwrap_or(0)
}

/// A time of the system, in tenths of a microsecond since 1601.
fn moment(ticks: i64) -> SystemTime {
    /// From 1601 to 1970.
    const BEFORE: i64 = 116_444_736_000_000_000;
    let since = ticks.saturating_sub(BEFORE);
    let length = Duration::new(
        since.unsigned_abs() / 10_000_000,
        (since.unsigned_abs() % 10_000_000) as u32 * 100,
    );
    let start = SystemTime::UNIX_EPOCH;
    let at = if since < 0 {
        start.checked_sub(length)
    } else {
        start.checked_add(length)
    };
    at.unwrap_or(start)
}

/// Where an open file is, links followed. Some disks do not say.
pub(super) fn real(file: &File) -> io::Result<PathBuf> {
    // As long as a path can be.
    let mut path = vec![0; 32 << 10];
    // SAFETY: the handle is open through the call, which is told how much room there is.
    let length =
        unsafe { GetFinalPathNameByHandleW(handle(file), &mut path, FILE_NAME_NORMALIZED) };
    match path.get(..length as usize) {
        Some(path) if !path.is_empty() => Ok(OsString::from_wide(path).into()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Room for the names of a folder, in words so that it lies as the system wants it.
pub(crate) type Buffer = Vec<MaybeUninit<u64>>;

/// Words in it.
const BUFFER: usize = 8 << 10;

/// How the system lays out one of the names of a folder.
#[derive(Clone, Copy)]
struct Layout {
    first: FILE_INFO_BY_HANDLE_CLASS,
    next: FILE_INFO_BY_HANDLE_CLASS,
    /// Where the number of the file is, how long it is, and where the name begins.
    id: usize,
    id_length: usize,
    name: usize,
    /// Where it says what a reparse point is.
    tag: usize,
}

const NEWER: Layout = Layout {
    first: FileIdExtdDirectoryRestartInfo,
    next: FileIdExtdDirectoryInfo,
    id: offset_of!(FILE_ID_EXTD_DIR_INFO, FileId),
    id_length: 16,
    name: offset_of!(FILE_ID_EXTD_DIR_INFO, FileName),
    tag: offset_of!(FILE_ID_EXTD_DIR_INFO, ReparsePointTag),
};

/// What every disk knows.
const OLDER: Layout = Layout {
    first: FileIdBothDirectoryRestartInfo,
    next: FileIdBothDirectoryInfo,
    id: offset_of!(FILE_ID_BOTH_DIR_INFO, FileId),
    id_length: 8,
    name: offset_of!(FILE_ID_BOTH_DIR_INFO, FileName),
    // Of a reparse point it is this and not a size.
    tag: offset_of!(FILE_ID_BOTH_DIR_INFO, EaSize),
};

/// One name as the system lays it out.
struct Entry<'a>(&'a [u8]);

impl Entry<'_> {
    fn number<const N: usize>(&self, at: usize) -> [u8; N] {
        let bytes = self.0.get(at..at + N);
        bytes
            .and_then(|bytes| bytes.try_into().ok())
            .unwrap_or([0; N])
    }

    fn short(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.number(at))
    }

    fn long(&self, at: usize) -> i64 {
        i64::from_le_bytes(self.number(at))
    }

    fn about(&self, layout: Layout, disk: u64) -> About {
        // These lie the same in both.
        let attributes = offset_of!(FILE_ID_BOTH_DIR_INFO, FileAttributes);
        let attributes = FILE_FLAGS_AND_ATTRIBUTES(self.short(attributes));
        let mut number: [u8; 16] = self.number(layout.id);
        number
            .iter_mut()
            .skip(layout.id_length)
            .for_each(|byte| *byte = 0);
        let at = |at| moment(self.long(at));
        About {
            kind: kind(attributes, self.short(layout.tag)),
            id: Id {
                disk,
                number: u128::from_le_bytes(number),
            },
            size: length(self.long(offset_of!(FILE_ID_BOTH_DIR_INFO, EndOfFile))),
            used: length(self.long(offset_of!(FILE_ID_BOTH_DIR_INFO, AllocationSize))),
            // Without a number nobody could tell that two names are of one file.
            links: u64::from(number == [0; 16]),
            accessed: at(offset_of!(FILE_ID_BOTH_DIR_INFO, LastAccessTime)),
            modified: at(offset_of!(FILE_ID_BOTH_DIR_INFO, LastWriteTime)),
            changed: at(offset_of!(FILE_ID_BOTH_DIR_INFO, ChangeTime)),
            created: Some(at(offset_of!(FILE_ID_BOTH_DIR_INFO, CreationTime))),
            is_hidden: attributes.contains(FILE_ATTRIBUTE_HIDDEN),
            is_system: attributes.contains(FILE_ATTRIBUTE_SYSTEM),
            is_away: cloud::is_away(attributes.0),
            rights: None,
        }
    }
}

/// Shows every name in `folder` with all that is known of it, which the system hands over along
/// with the names.
pub(crate) fn read(
    folder: &Folder,
    buffer: &mut Buffer,
    mut found: impl FnMut(&[u8], Kind, Option<About>) -> io::Result<()>,
) -> io::Result<()> {
    buffer.resize(BUFFER, MaybeUninit::zeroed());
    let mut layout = NEWER;
    let mut class = layout.first;
    let mut name = Vec::new();
    loop {
        let room = size_of_val(buffer.as_slice());
        // SAFETY: the handle is open through the call, which writes no more than there is room
        // for, at an address that is good for what it writes.
        let read = unsafe {
            GetFileInformationByHandleEx(
                handle(&folder.open),
                class,
                buffer.as_mut_ptr().cast(),
                room as u32,
            )
        };
        if let Err(error) = read {
            let error = wide::error(&error);
            if error.raw_os_error() == Some(ERROR_NO_MORE_FILES.0 as i32) {
                return Ok(());
            }
            if class == NEWER.first && is_unknown(&error) {
                layout = OLDER;
                class = layout.first;
                continue;
            }
            return Err(error);
        }
        class = layout.next;
        // SAFETY: all of it was set, to zeros at first and then to what the system wrote, and any
        // byte is good as one.
        let mut rest = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), room) };
        loop {
            let entry = Entry(rest);
            let length = entry.short(offset_of!(FILE_ID_BOTH_DIR_INFO, FileNameLength)) as usize;
            let wide = rest
                .get(layout.name..layout.name + length)
                .unwrap_or_default();
            spell(wide, &mut name);
            if !matches!(name.as_slice(), b"." | b"..") {
                let about = entry.about(layout, folder.id.disk);
                found(&name, about.kind, Some(about))?;
            }
            match entry.short(0) as usize {
                0 => break,
                next => rest = rest.get(next..).unwrap_or_default(),
            }
        }
    }
}

/// Puts a name of the system into `name` as the bytes that names have here.
fn spell(wide: &[u8], name: &mut Vec<u8>) {
    name.clear();
    let units = wide.as_chunks().0.iter().copied().map(u16::from_le_bytes);
    // Most names are plain, and those are their own bytes.
    if units.clone().all(|unit| unit < 0x80) {
        name.extend(units.map(|unit| unit as u8));
    } else {
        let units: Vec<u16> = units.collect();
        name.extend_from_slice(OsString::from_wide(&units).as_encoded_bytes());
    }
}

/// The name that `bytes` are, which came from [`spell`].
pub(crate) fn name(bytes: &[u8]) -> &OsStr {
    // SAFETY: the only caller gives back whole names as `spell` made them: the bytes of an
    // `OsString`, or plain ASCII, which is one too.
    unsafe { OsStr::from_encoded_bytes_unchecked(bytes) }
}

/// What keeps a program out of a folder here is not told from its rights.
pub(crate) fn kept_out(_: &io::Error) -> Option<&'static str> {
    None
}

/// What is moved is flushed file by file on every disk.
pub(crate) fn is_a_program(_: &Path) -> bool {
    false
}

/// What the disk is that `path` is on.
pub(crate) fn medium(path: &Path) -> io::Result<Medium> {
    /// What the system calls a disk of another computer.
    const REMOTE: u32 = 4;
    let path = wide::path(path)?;
    let mut top = vec![0; path.len() + 2];
    // SAFETY: the path ends in a nul, and the call is told how much room there is.
    unsafe { GetVolumePathNameW(&path, &mut top) }.map_err(|error| wide::error(&error))?;
    // SAFETY: the call above ended the path with a nul, within the room.
    let kind = unsafe { GetDriveTypeW(windows::core::PCWSTR(top.as_ptr())) };
    Ok(if kind == REMOTE {
        Medium::Network
    } else {
        Medium::Local
    })
}
