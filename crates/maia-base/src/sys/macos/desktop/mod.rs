//! What macOS itself does for a program: which applications open what, its disks, how it is set to
//! look. A desktop of freedesktop.org is spoken to over D-Bus and by its files, so Linux has none
//! of this.
//!
//! Which application opens what is changed only by [`opening`], for folders.

mod changes;
mod drives;
pub mod kinds;
mod look;
pub mod opening;
mod programs;
pub mod window;

pub use changes::Changes;
pub(crate) use drives::clearable;
pub use drives::{letters, volumes};
pub use look::{look, set_wallpaper};
pub use programs::programs_for;

pub use crate::sys::desktop::{Look, Program, Volume};

use std::path::{Path, PathBuf};

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSString, NSURL};

// The classes below are found by name, so the frameworks they are in have to be there.
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}
#[link(name = "UniformTypeIdentifiers", kind = "framework")]
unsafe extern "C" {}

/// The one object that knows of applications and of the desktop.
pub(crate) fn workspace() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"NSWorkspace")?;
    // SAFETY: the class has this method, which takes nothing and gives an object or nil.
    unsafe { msg_send![class, sharedWorkspace] }
}

pub(crate) fn url_of(path: &Path) -> Option<Retained<NSURL>> {
    let path = path.to_str()?;
    Some(NSURL::fileURLWithPath(&NSString::from_str(path)))
}

/// Does `act` while what macOS draws in this thread is for a `dark` window or a light one.
pub(crate) fn drawn_for<T>(dark: bool, act: impl FnOnce() -> T) -> T {
    let name = if dark {
        "NSAppearanceNameDarkAqua"
    } else {
        "NSAppearanceNameAqua"
    };
    let Some(looks) = AnyClass::get(c"NSAppearance") else {
        return act();
    };
    // SAFETY: the class has these methods, with the types that are written here; what they give is
    // an object or nil. The appearance is one of this thread alone, and it gets back the one that
    // it had.
    unsafe {
        let look: Option<Retained<AnyObject>> =
            msg_send![looks, appearanceNamed: &*NSString::from_str(name)];
        let before: Option<Retained<AnyObject>> = msg_send![looks, currentAppearance];
        let _: () = msg_send![looks, setCurrentAppearance: look.as_deref()];
        let done = act();
        let _: () = msg_send![looks, setCurrentAppearance: before.as_deref()];
        done
    }
}

fn path_of(url: &NSURL) -> Option<PathBuf> {
    url.path().map(|path| PathBuf::from(path.to_string()))
}
