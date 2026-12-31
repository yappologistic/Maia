//! Which application opens folders, and which one shows a file that a program wants shown "in the
//! Finder". macOS has a place for each. Both are settings of the one person, and where an
//! application that is named there is gone, the Finder does it.

use std::ffi::c_void;
use std::io;
use std::path::Path;

use objc2::msg_send;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_foundation::{NSString, NSURL};

use super::{url_of, workspace};

/// The kind that a folder is of.
pub const FOLDER: &str = "public.folder";
/// The kind that the top of a drive is of.
pub const VOLUME: &str = "public.volume";
/// What the Finder is called here.
pub const FINDER: &str = "com.apple.finder";

/// Where macOS looks for the application that shows files, among the settings for all programs.
const VIEWER: &str = "NSFileViewer";
/// An application for reading, writing and whatever else.
const ANY_ROLE: u32 = u32::MAX;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFPreferencesAnyApplication: *const c_void;
    static kCFPreferencesCurrentUser: *const c_void;
    static kCFPreferencesAnyHost: *const c_void;
    fn CFPreferencesCopyValue(
        key: *const NSString,
        application: *const c_void,
        user: *const c_void,
        host: *const c_void,
    ) -> *mut AnyObject;
    fn CFPreferencesSetValue(
        key: *const NSString,
        value: *const NSString,
        application: *const c_void,
        user: *const c_void,
        host: *const c_void,
    );
    fn CFPreferencesSynchronize(
        application: *const c_void,
        user: *const c_void,
        host: *const c_void,
    ) -> u8;
}

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn LSCopyDefaultRoleHandlerForContentType(kind: *const NSString, role: u32) -> *mut NSString;
    fn LSSetDefaultRoleHandlerForContentType(
        kind: *const NSString,
        role: u32,
        application: *const NSString,
    ) -> i32;
    fn LSRegisterURL(application: *const NSURL, update: u8) -> i32;
}

/// The application that files are shown in, by its identifier; `None` while that is the Finder.
pub fn viewer() -> Option<String> {
    autoreleasepool(|_| {
        // SAFETY: the texts live through the call, the constants as long as the program. What is
        // copied is ours, and is let go by its owner here.
        let value = unsafe {
            Retained::from_raw(CFPreferencesCopyValue(
                &raw const *NSString::from_str(VIEWER),
                kCFPreferencesAnyApplication,
                kCFPreferencesCurrentUser,
                kCFPreferencesAnyHost,
            ))
        };
        let name = value?.downcast::<NSString>().ok()?.to_string();
        (!name.is_empty()).then_some(name)
    })
}

/// Has files shown in the application `id`, or in the Finder again.
pub fn set_viewer(id: Option<&str>) -> io::Result<()> {
    let id = id.map(NSString::from_str);
    let value = id.as_deref().map_or(std::ptr::null(), std::ptr::from_ref);
    // SAFETY: as above; no value at all takes the setting away.
    let is_written = unsafe {
        CFPreferencesSetValue(
            &raw const *NSString::from_str(VIEWER),
            value,
            kCFPreferencesAnyApplication,
            kCFPreferencesCurrentUser,
            kCFPreferencesAnyHost,
        );
        CFPreferencesSynchronize(
            kCFPreferencesAnyApplication,
            kCFPreferencesCurrentUser,
            kCFPreferencesAnyHost,
        )
    };
    if is_written == 0 {
        return Err(io::Error::other("macOS did not write the setting"));
    }
    Ok(())
}

/// The application that opens what is of `kind`, by its identifier.
pub fn opener(kind: &str) -> Option<String> {
    // SAFETY: the text lives through the call, and what is copied is ours.
    let id = unsafe {
        Retained::from_raw(LSCopyDefaultRoleHandlerForContentType(
            &raw const *NSString::from_str(kind),
            ANY_ROLE,
        ))
    };
    id.map(|id| id.to_string())
}

/// Has the application `id` open what is of `kind`. macOS can refuse that: since version 26 it does
/// for folders, whoever asks.
pub fn set_opener(kind: &str, id: &str) -> io::Result<()> {
    // SAFETY: both texts live through the call.
    let answer = unsafe {
        LSSetDefaultRoleHandlerForContentType(
            &raw const *NSString::from_str(kind),
            ANY_ROLE,
            &raw const *NSString::from_str(id),
        )
    };
    match answer {
        0 => Ok(()),
        code => Err(io::Error::other(format!("macOS refused it ({code})"))),
    }
}

/// Whether macOS knows an application with this identifier.
pub fn is_installed(id: &str) -> bool {
    autoreleasepool(|_| {
        workspace().is_some_and(|workspace| {
            // SAFETY: the object has this method, which takes a text and gives an address or nil.
            let at: Option<Retained<NSURL>> = unsafe {
                msg_send![&*workspace, URLForApplicationWithBundleIdentifier: &*NSString::from_str(id)]
            };
            at.is_some()
        })
    })
}

/// Has macOS read again what the application at `bundle` says of itself.
pub fn register(bundle: &Path) -> io::Result<()> {
    let url = url_of(bundle).ok_or(io::ErrorKind::InvalidInput)?;
    // SAFETY: the address lives through the call.
    match unsafe { LSRegisterURL(&raw const *url, 1) } {
        0 => Ok(()),
        code => Err(io::Error::other(format!(
            "macOS did not take it in ({code})"
        ))),
    }
}

/// Whether the folder at `path` is shown to people as one thing, as an application is.
pub fn is_package(path: &Path) -> bool {
    let Some(name) = path.to_str().map(NSString::from_str) else {
        return false;
    };
    autoreleasepool(|_| {
        workspace().is_some_and(|workspace| {
            // SAFETY: the object has this method, which takes a text and gives a BOOL.
            unsafe { msg_send![&*workspace, isFilePackageAtPath: &*name] }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_set_can_be_read() {
        // Nothing is written: these are the settings of whoever runs the tests.
        assert!(opener(FOLDER).is_some());
        assert!(is_installed(FINDER));
        assert!(!is_installed("io.github.yappologistic.no-such-program"));
        assert_ne!(viewer().as_deref(), Some(""));
    }

    #[test]
    fn an_application_is_one_thing_and_a_folder_is_not() {
        assert!(is_package(Path::new("/System/Applications/TextEdit.app")));
        assert!(!is_package(Path::new("/System/Applications")));
        assert!(!is_package(Path::new("/no/such/folder")));
    }
}
