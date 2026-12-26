//! Drives with a letter, and letting go of the ones that can be taken out.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DEVCAP_REMOVABLE, CM_DRP_CAPABILITIES, CM_Get_DevNode_Registry_PropertyW, CM_Get_Parent,
    CM_Request_Device_EjectW, CR_SUCCESS, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO,
    PNP_VETO_TYPE, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA,
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW,
};
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
use windows::Win32::Storage::FileSystem::{
    BusTypeMmc, BusTypeSd, BusTypeUsb, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW,
    GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SetThreadErrorMode, THREAD_ERROR_MODE,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_EJECT_MEDIA,
    IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_MEDIA_REMOVAL, IOCTL_STORAGE_QUERY_PROPERTY,
    PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_NUMBER,
    STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
};
use windows::Win32::System::WindowsProgramming::{
    DRIVE_CDROM, DRIVE_FIXED, DRIVE_REMOTE, DRIVE_REMOVABLE,
};
use windows::core::{HSTRING, PWSTR};

use crate::sys::system::watch;
use crate::sys::system::wide::{error, pointer};

/// How often a drive that something still uses is asked for again. Programs that look at a
/// new file for harm hold it for a moment.
const TRIES: u32 = 10;

/// A drive that files are on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volume {
    /// Where it is, `E:\`.
    pub root: PathBuf,
    /// The name it was given; that of a share is `\\server\share`.
    pub name: String,
    /// What it is formatted as, `NTFS`; nothing for a share.
    pub filesystem: String,
    /// Its bytes; 0 for a share, which might take long to say.
    pub size: u64,
    /// Its disk, the same text for all that are on one.
    pub disk: String,
    /// What the maker calls the disk.
    pub model: String,
    /// It can be taken out.
    pub removable: bool,
    /// Another computer has it.
    pub remote: bool,
}

/// Keeps Windows from asking for a disk where a drive has none, on this thread.
struct Quiet(THREAD_ERROR_MODE);

impl Quiet {
    fn new() -> Self {
        let mut before = THREAD_ERROR_MODE(0);
        // SAFETY: it writes the mode there was into a live local.
        let _ = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, Some(&raw mut before)) };
        Self(before)
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        // SAFETY: it takes a mode that was there before.
        let _ = unsafe { SetThreadErrorMode(self.0, None) };
    }
}

/// A sign that changes when a drive comes or goes, also a disc in its drive. Costs next to
/// nothing: no disk that sleeps is woken for it.
pub fn letters() -> u64 {
    let _quiet = Quiet::new();
    // SAFETY: it takes nothing.
    let there = unsafe { GetLogicalDrives() };
    let filled = (0..26_u32)
        .filter(|at| there & (1 << at) != 0)
        .filter(|at| {
            let root = root(*at);
            matches!(kind(&root), DRIVE_REMOVABLE | DRIVE_CDROM) && about(&root).is_some()
        })
        .fold(0_u64, |filled, at| filled | 1 << at);
    u64::from(there) | filled << 32
}

/// Every drive that has something in it. One that sleeps may take seconds.
pub fn volumes() -> Vec<Volume> {
    let _quiet = Quiet::new();
    // SAFETY: it takes nothing.
    let there = unsafe { GetLogicalDrives() };
    let letters = (0..26_u32).filter(|at| there & (1 << at) != 0);
    letters.filter_map(volume).collect()
}

fn volume(letter: u32) -> Option<Volume> {
    let root = root(letter);
    let mut volume = Volume {
        root: PathBuf::from(root.to_string_lossy()),
        ..Volume::default()
    };
    let kind = kind(&root);
    match kind {
        // A server that is gone lets everything wait that asks more of it.
        DRIVE_REMOTE => {
            volume.name = share(letter).unwrap_or_default();
            volume.remote = true;
            return Some(volume);
        }
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM => {}
        _ => return None,
    }
    (volume.name, volume.filesystem) = about(&root)?;
    // SAFETY: the text lives until the call is back, which writes into a live local.
    let _ = unsafe { GetDiskFreeSpaceExW(pointer(&root), None, Some(&raw mut volume.size), None) };
    let disk = device(letter, 0).ok();
    if let Some(number) = disk.as_ref().and_then(number) {
        volume.disk = format!("{}:{}", number.DeviceType, number.DeviceNumber);
    }
    let maker = disk.as_ref().and_then(maker).unwrap_or_default();
    volume.model = maker.model;
    volume.removable = kind != DRIVE_FIXED || maker.on_a_plug;
    // Windows may run from a stick, and then the stick stays.
    if std::env::var_os("SystemDrive").is_some_and(|own| volume.root.starts_with(own)) {
        volume.removable = false;
    }
    Some(volume)
}

fn root(letter: u32) -> HSTRING {
    HSTRING::from(format!("{}:\\", name(letter)))
}

fn name(letter: u32) -> char {
    char::from_u32(u32::from(b'A') + letter).unwrap_or('?')
}

fn kind(root: &HSTRING) -> u32 {
    // SAFETY: the text lives until the call is back.
    unsafe { GetDriveTypeW(pointer(root)) }
}

/// Up to the nul.
fn words(letters: &[u16]) -> String {
    let end = letters.iter().position(|&letter| letter == 0);
    String::from_utf16_lossy(
        letters
            .get(..end.unwrap_or(letters.len()))
            .unwrap_or_default(),
    )
}

/// What the drive is called and formatted as; `None` without a disc in it.
fn about(root: &HSTRING) -> Option<(String, String)> {
    let (mut name, mut filesystem) = ([0_u16; 261], [0_u16; 261]);
    // SAFETY: the text lives until the call is back, which writes no further than the room goes.
    let answer = unsafe {
        GetVolumeInformationW(
            pointer(root),
            Some(&mut name),
            None,
            None,
            None,
            Some(&mut filesystem),
        )
    };
    answer.ok()?;
    Some((words(&name), words(&filesystem)))
}

/// The share that a letter stands for.
fn share(letter: u32) -> Option<String> {
    let local = HSTRING::from(format!("{}:", name(letter)));
    let mut remote = [0_u16; 1024];
    let mut length = remote.len() as u32;
    // SAFETY: the text lives until the call is back, which writes at most `length` letters.
    let answer = unsafe {
        WNetGetConnectionW(
            pointer(&local),
            Some(PWSTR(remote.as_mut_ptr())),
            &raw mut length,
        )
    };
    answer.is_ok().then(|| words(&remote))
}

/// The drive itself, below its files. Questions about it need no right to its content.
fn device(letter: u32, access: u32) -> io::Result<File> {
    open_device(Path::new(&format!(r"\\.\{}:", name(letter))), access)
}

fn open_device(path: &Path, access: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
        .open(path)
}

fn number(device: &File) -> Option<STORAGE_DEVICE_NUMBER> {
    let mut number = STORAGE_DEVICE_NUMBER::default();
    let mut written = 0;
    // SAFETY: the device is open, the question has no words, and the answer goes into a live
    // local whose size goes with it.
    let answer = unsafe {
        DeviceIoControl(
            HANDLE(device.as_raw_handle()),
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some((&raw mut number).cast()),
            size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&raw mut written),
            None,
        )
    };
    (answer.is_ok() && written as usize == size_of::<STORAGE_DEVICE_NUMBER>()).then_some(number)
}

#[derive(Default)]
struct Maker {
    model: String,
    /// It sits in a port or a card slot.
    on_a_plug: bool,
}

fn maker(device: &File) -> Option<Maker> {
    let question = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        ..STORAGE_PROPERTY_QUERY::default()
    };
    // Words, so that the structure at its start lies as it has to.
    let mut answer = [0_u32; 256];
    let mut written = 0;
    // SAFETY: the device is open, and the question and the room for the answer are live locals
    // whose sizes go with them.
    unsafe {
        DeviceIoControl(
            HANDLE(device.as_raw_handle()),
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const question).cast()),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(answer.as_mut_ptr().cast()),
            size_of_val(&answer) as u32,
            Some(&raw mut written),
            None,
        )
    }
    .ok()?;
    if (written as usize) < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return None;
    }
    // SAFETY: the room is larger than the structure, aligned for it, and holds plain numbers.
    let about = unsafe { answer.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>().read() };
    let bytes: Vec<u8> = answer.iter().flat_map(|word| word.to_ne_bytes()).collect();
    let text = |at: u32| {
        // Zero says that there is none.
        let from = bytes.get(at as usize..).filter(|_| at != 0)?;
        let text = from.split(|&byte| byte == 0).next()?;
        Some(String::from_utf8_lossy(text).trim().to_owned())
    };
    let parts = [text(about.VendorIdOffset), text(about.ProductIdOffset)];
    let parts: Vec<String> = parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    Some(Maker {
        model: parts.join(" "),
        on_a_plug: [BusTypeUsb, BusTypeSd, BusTypeMmc].contains(&about.BusType),
    })
}

/// Lets go of the drive at `root` so that it can be taken out: everything is written, and no
/// program has a file on it open. Fails with `ResourceBusy` while one does.
pub fn eject(root: &Path) -> io::Result<()> {
    let letter = root
        .as_os_str()
        .as_encoded_bytes()
        .first()
        .copied()
        .unwrap_or_default();
    if !letter.is_ascii_alphabetic() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let letter = u32::from(letter.to_ascii_uppercase() - b'A');
    let _quiet = Quiet::new();
    match volume(letter) {
        Some(volume) if volume.removable => {}
        Some(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "This drive is built in",
            ));
        }
        None => return Err(io::ErrorKind::NotFound.into()),
    }
    let _aside = watch::aside(root);
    let number = number(&device(letter, 0)?);
    if let Some(port) = number.as_ref().and_then(plug_of) {
        return pull(port);
    }
    open_lid(&device(letter, (GENERIC_READ | GENERIC_WRITE).0)?)
}

/// What sits in the port, when the disk with this number is on something that can be pulled. A
/// stick is one device with the port above it; nothing further up is ever looked at, for that
/// would be a hub with everything on it.
fn plug_of(wanted: &STORAGE_DEVICE_NUMBER) -> Option<u32> {
    let disk = node_of(wanted)?;
    let mut above = 0;
    // SAFETY: it writes a number into a live local.
    let answer = unsafe { CM_Get_Parent(&raw mut above, disk, 0) };
    [(answer == CR_SUCCESS).then_some(above), Some(disk)]
        .into_iter()
        .flatten()
        .find(|node| can_be_pulled(*node))
}

fn can_be_pulled(node: u32) -> bool {
    let mut able = 0_u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: it writes a number into a live local whose size goes with it.
    let answer = unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            node,
            CM_DRP_CAPABILITIES,
            None,
            Some((&raw mut able).cast()),
            &raw mut size,
            0,
        )
    };
    answer == CR_SUCCESS && able & CM_DEVCAP_REMOVABLE.0 != 0
}

/// Asks Windows to let go of a device. It asks every program and driver first.
fn pull(node: u32) -> io::Result<()> {
    let mut why = PNP_VETO_TYPE(0);
    let mut who = [0_u16; 261];
    for _ in 0..TRIES {
        // SAFETY: both are live locals, and the second says how long it is. With them given
        // Windows shows no window of its own.
        let answer =
            unsafe { CM_Request_Device_EjectW(node, Some(&raw mut why), Some(&mut who), 0) };
        if answer == CR_SUCCESS && why.0 == 0 {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(io::ErrorKind::ResourceBusy.into())
}

/// Takes the files off a disc or a card and opens the lid. It is never forced: while anything
/// is open the lock is refused, and nothing has happened.
fn open_lid(device: &File) -> io::Result<()> {
    let ask = |what: u32, word: &[u8]| {
        // SAFETY: the device is open, and the word is a live local whose size goes with it.
        unsafe {
            DeviceIoControl(
                HANDLE(device.as_raw_handle()),
                what,
                (!word.is_empty()).then_some(word.as_ptr().cast()),
                word.len() as u32,
                None,
                0,
                None,
                None,
            )
        }
        .map_err(|why| error(&why))
    };
    let mut tries = 0;
    while ask(FSCTL_LOCK_VOLUME, &[]).is_err() {
        tries += 1;
        if tries == TRIES {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    ask(FSCTL_DISMOUNT_VOLUME, &[])?;
    // Not every drive has a latch to let go of.
    let _ = ask(IOCTL_STORAGE_MEDIA_REMOVAL, &[0]);
    ask(IOCTL_STORAGE_EJECT_MEDIA, &[])
}

/// The place in the tree of devices of the disk with this number.
fn node_of(wanted: &STORAGE_DEVICE_NUMBER) -> Option<u32> {
    /// The list of disks, given back when it is done with.
    struct List(HDEVINFO);

    impl Drop for List {
        fn drop(&mut self) {
            // SAFETY: the list is open and closed once.
            let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }

    let class = &GUID_DEVINTERFACE_DISK;
    let which = DIGCF_PRESENT | DIGCF_DEVICEINTERFACE;
    // SAFETY: the class is a constant.
    let list = List(unsafe { SetupDiGetClassDevsW(Some(class), None, None, which) }.ok()?);
    (0..256).find_map(|at| {
        let mut face = SP_DEVICE_INTERFACE_DATA {
            cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..SP_DEVICE_INTERFACE_DATA::default()
        };
        // SAFETY: the list is open, and the structure says its own size.
        unsafe { SetupDiEnumDeviceInterfaces(list.0, None, class, at, &raw mut face) }.ok()?;
        let mut about = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..SP_DEVINFO_DATA::default()
        };
        // Words, so that the structure at its start lies as it has to.
        let mut room = [0_u32; 512];
        let detail = room
            .as_mut_ptr()
            .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        // SAFETY: the room is larger than the structure, whose first field is its own size.
        unsafe {
            (&raw mut (*detail).cbSize)
                .write(size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32);
        }
        // SAFETY: everything is a live local, and the size of the room goes with it.
        let answer = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                list.0,
                &raw const face,
                Some(detail),
                size_of_val(&room) as u32,
                None,
                Some(&raw mut about),
            )
        };
        answer.ok()?;
        // The path is behind the size, in letters of two bytes.
        let letters: Vec<u16> = room
            .iter()
            .skip(1)
            .flat_map(|word| [*word as u16, (*word >> 16) as u16])
            .collect();
        let disk = open_device(Path::new(&words(&letters)), 0).ok()?;
        let number = number(&disk)?;
        let is_it =
            (number.DeviceType, number.DeviceNumber) == (wanted.DeviceType, wanted.DeviceNumber);
        is_it.then_some(about.DevInst)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drive_of_the_system_is_listed_and_stays_where_it_is() {
        let own = format!(r"{}\", std::env::var("SystemDrive").unwrap());
        let own = PathBuf::from(own);
        let volumes = volumes();
        let system = volumes.iter().find(|volume| volume.root == own).unwrap();
        assert!(!system.removable && system.size > 0, "{system:?}");
        assert!(letters() != 0);
        assert_eq!(eject(&own).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert!(eject(Path::new(r"\\server\share")).is_err());
    }

    #[test]
    fn text_ends_at_the_nul() {
        assert_eq!(words(&[65, 66, 0, 67]), "AB");
        assert_eq!(words(&[65]), "A");
    }
}
