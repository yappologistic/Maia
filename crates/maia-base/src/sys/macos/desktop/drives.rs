//! The volumes that are mounted.

use std::ffi::CStr;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_foundation::{
    NSFileManager, NSNumber, NSString, NSURL, NSURLResourceKey, NSURLVolumeIsEjectableKey,
    NSURLVolumeIsInternalKey, NSURLVolumeIsLocalKey, NSURLVolumeIsRemovableKey,
    NSURLVolumeIsRootFileSystemKey, NSURLVolumeLocalizedFormatDescriptionKey, NSURLVolumeNameKey,
    NSURLVolumeTotalCapacityKey, NSVolumeEnumerationOptions,
};

use super::path_of;

/// A volume that files are on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volume {
    /// Where it is, `/Volumes/Photos`.
    pub root: PathBuf,
    /// The name it was given.
    pub name: String,
    /// What it is formatted as, in words.
    pub filesystem: String,
    /// Its bytes; 0 for a share, which might take long to say.
    pub size: u64,
    /// Its disk, the same text for all that are on one.
    pub disk: String,
    /// What the maker calls the disk; macOS says it only to those who ask much longer.
    pub model: String,
    /// It can be taken out.
    pub removable: bool,
    /// Another computer has it.
    pub remote: bool,
}

/// A sign that changes when a volume comes or goes. It asks no disk.
pub fn letters() -> u64 {
    let mounts = crate::sys::mounts::all().into_iter();
    let mut points: Vec<PathBuf> = mounts.map(|mount| mount.path).collect();
    points.sort();
    let mut sign = DefaultHasher::new();
    points.hash(&mut sign);
    sign.finish()
}

/// Every volume that is not one of those macOS keeps to itself. A disk that sleeps may take
/// seconds.
pub fn volumes() -> Vec<Volume> {
    autoreleasepool(|_| {
        let shown = NSVolumeEnumerationOptions::SkipHiddenVolumes;
        let files = NSFileManager::defaultManager();
        let urls = files.mountedVolumeURLsIncludingResourceValuesForKeys_options(None, shown);
        let urls = urls.map(|urls| urls.to_vec()).unwrap_or_default();
        urls.iter().filter_map(|url| volume(url)).collect()
    })
}

fn volume(url: &NSURL) -> Option<Volume> {
    let root = path_of(url)?;
    // SAFETY: these are constants of the framework, and never change.
    let keys = unsafe {
        [
            NSURLVolumeIsLocalKey,
            NSURLVolumeIsInternalKey,
            NSURLVolumeIsRemovableKey,
            NSURLVolumeIsEjectableKey,
            NSURLVolumeIsRootFileSystemKey,
        ]
    };
    let [local, internal, removable, ejectable, system] =
        keys.map(|key| about(url, key).and_then(|it| it.downcast::<NSNumber>().ok()));
    let is = |what: &Option<Retained<NSNumber>>| what.as_ref().is_some_and(|it| it.as_bool());
    // SAFETY: as above.
    let (name, format, size) = unsafe {
        (
            NSURLVolumeNameKey,
            NSURLVolumeLocalizedFormatDescriptionKey,
            NSURLVolumeTotalCapacityKey,
        )
    };
    let words = |key| {
        let words = about(url, key)?.downcast::<NSString>().ok()?;
        Some(words.to_string())
    };
    let mut volume = Volume {
        name: words(name).unwrap_or_default(),
        remote: local.is_some() && !is(&local),
        ..Volume::default()
    };
    // A server that is gone lets everything wait that asks more of it.
    if !volume.remote {
        let size = about(url, size).and_then(|it| it.downcast::<NSNumber>().ok());
        volume.size = size.map_or(0, |size| size.as_u64());
        volume.filesystem = words(format).unwrap_or_default();
        volume.disk = disk_of(&root).unwrap_or_default();
        // One in a port is neither removable nor internal, a card may be both.
        let external = internal.is_some() && !is(&internal);
        volume.removable = !is(&system) && (external || is(&removable) || is(&ejectable));
    }
    volume.root = root;
    Some(volume)
}

fn about(url: &NSURL, key: &NSURLResourceKey) -> Option<Retained<AnyObject>> {
    let mut value = None;
    // SAFETY: whoever asks looks at what class the answer is of before it is used.
    unsafe { url.getResourceValue_forKey_error(&mut value, key) }.ok()?;
    value
}

/// `disk4` of a volume on `/dev/disk4s1`.
fn disk_of(root: &Path) -> Option<String> {
    let root = std::ffi::CString::new(root.as_os_str().as_encoded_bytes()).ok()?;
    let mut about = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: the path ends in a nul and lives until the call is back, and there is room for the
    // answer.
    if unsafe { libc::statfs(root.as_ptr(), about.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: the call succeeded, so it is filled in.
    let about = unsafe { about.assume_init() };
    // SAFETY: the system ends the name with a nul within its field.
    let device = unsafe { CStr::from_ptr(about.f_mntfromname.as_ptr()) };
    Some(whole(device.to_str().ok()?).to_owned())
}

/// The disk that a device is a part of.
fn whole(device: &str) -> &str {
    let name = device.strip_prefix("/dev/").unwrap_or(device);
    let number = name.strip_prefix("disk").unwrap_or_default();
    let digits = number.bytes().take_while(u8::is_ascii_digit).count();
    name.get(.."disk".len() + digits)
        .filter(|_| digits > 0)
        .unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_disk_of_the_system_is_listed_and_stays_where_it_is() {
        let volumes = volumes();
        let system = volumes.iter().find(|it| it.root == Path::new("/")).unwrap();
        assert!(
            !system.removable && !system.remote && system.size > 0,
            "{system:?}"
        );
        assert!(system.disk.starts_with("disk"), "{system:?}");
    }

    #[test]
    fn a_part_is_of_a_disk() {
        assert_eq!(whole("/dev/disk4s1"), "disk4");
        assert_eq!(whole("/dev/disk12"), "disk12");
        assert_eq!(whole("//me@nas/files"), "//me@nas/files");
        assert_eq!(whole("diskette"), "diskette");
    }
}
