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
fn workspace() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"NSWorkspace")?;
    // SAFETY: the class has this method, which takes nothing and gives an object or nil.
    unsafe { msg_send![class, sharedWorkspace] }
}

fn url_of(path: &Path) -> Option<Retained<NSURL>> {
    let path = path.to_str()?;
    Some(NSURL::fileURLWithPath(&NSString::from_str(path)))
}

fn path_of(url: &NSURL) -> Option<PathBuf> {
    url.path().map(|path| PathBuf::from(path.to_string()))
}
