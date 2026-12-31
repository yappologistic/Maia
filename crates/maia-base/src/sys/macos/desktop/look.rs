//! How macOS is set to look, and its wallpaper.

use std::ffi::c_void;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;

use objc2::msg_send;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, NSUserDefaults};

use super::{url_of, workspace};
use crate::sys::desktop::Look;

/// How macOS is set to look now. Takes well under a millisecond.
pub fn look() -> Look {
    autoreleasepool(|_| {
        let settings = NSUserDefaults::standardUserDefaults();
        let style = settings.stringForKey(&NSString::from_str("AppleInterfaceStyle"));
        let is_dark = style.is_some_and(|style| style.to_string() == "Dark");
        let size = settings.objectForKey(&NSString::from_str("NSTableViewDefaultSizeMode"));
        let size = size.and_then(|it| it.downcast::<NSNumber>().ok());
        let workspace = workspace();
        let is_flat = workspace.as_ref().is_some_and(|workspace| {
            // SAFETY: the object has this method, which takes nothing and gives a BOOL.
            unsafe { msg_send![&**workspace, accessibilityDisplayShouldReduceTransparency] }
        });
        Look {
            // Light is what it is without any word of it.
            dark: Some(is_dark),
            accent: accent(is_dark),
            high_contrast: workspace.is_some_and(|workspace| {
                // SAFETY: as above.
                unsafe { msg_send![&*workspace, accessibilityDisplayShouldIncreaseContrast] }
            }),
            translucent: !is_flat,
            sidebar: size.map_or(0, |size| sidebar(size.as_i64())),
        }
    })
}

/// The setting has 1 for small, 2 for medium and 3 for large.
fn sidebar(size: i64) -> i8 {
    match size {
        1 => -1,
        3 => 1,
        _ => 0,
    }
}

/// The accent colour as programs of macOS show it, in a `dark` window or a light one. Who has
/// chosen "Multicolour" lets each program have its own, and gets the usual blue here.
fn accent(dark: bool) -> Option<[f32; 3]> {
    let name = if dark {
        "NSAppearanceNameDarkAqua"
    } else {
        "NSAppearanceNameAqua"
    };
    let (looks, colours) = (AnyClass::get(c"NSAppearance")?, AnyClass::get(c"NSColor")?);
    let spaces = AnyClass::get(c"NSColorSpace")?;
    // SAFETY: the classes have these methods since macOS 10.14, with the types that are written
    // here; what they give is an object or nil. The appearance is one of this thread alone, and it
    // gets back the one that it had. Only a colour that was made one of red, green and blue is
    // asked for these.
    unsafe {
        let look: Option<Retained<AnyObject>> =
            msg_send![looks, appearanceNamed: &*NSString::from_str(name)];
        let before: Option<Retained<AnyObject>> = msg_send![looks, currentAppearance];
        let _: () = msg_send![looks, setCurrentAppearance: look.as_deref()];
        let accent: Option<Retained<AnyObject>> = msg_send![colours, controlAccentColor];
        let space: Option<Retained<AnyObject>> = msg_send![spaces, sRGBColorSpace];
        let accent = accent.zip(space).and_then(|(accent, space)| {
            let plain: Option<Retained<AnyObject>> =
                msg_send![&*accent, colorUsingColorSpace: &*space];
            plain
        });
        let _: () = msg_send![looks, setCurrentAppearance: before.as_deref()];
        let accent = accent?;
        let parts: [f64; 3] = [
            msg_send![&*accent, redComponent],
            msg_send![&*accent, greenComponent],
            msg_send![&*accent, blueComponent],
        ];
        Some(parts.map(|part| part.clamp(0.0, 1.0) as f32))
    }
}

unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(
        queue: *const c_void,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
}

/// A picture to set, and where to say how that went.
struct Errand(PathBuf, SyncSender<io::Result<()>>);

/// Makes `picture` the wallpaper of every screen. macOS remembers it, as from its own settings.
/// Not for the main thread, which does it.
pub fn set_wallpaper(picture: &Path) -> io::Result<()> {
    unsafe extern "C" fn work(errand: *mut c_void) {
        // SAFETY: it is the box that was given away below, and this runs once for it.
        let errand = unsafe { Box::from_raw(errand.cast::<Errand>()) };
        let Errand(picture, tell) = *errand;
        // Whoever asked may have given up.
        let _ = tell.try_send(autoreleasepool(|_| on_every_screen(&picture)));
    }

    let (tell, told) = sync_channel(1);
    let errand = Box::into_raw(Box::new(Errand(picture.to_owned(), tell)));
    // SAFETY: the queue is a part of the system and lasts as long as the program; the box is
    // given to `work`, and may go to another thread.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, errand.cast(), work) };
    let patience = Duration::from_secs(10);
    told.recv_timeout(patience)
        .map_err(|_| io::ErrorKind::TimedOut)?
}

/// Screens belong to the main thread, and so does this.
fn on_every_screen(picture: &Path) -> io::Result<()> {
    let gone = || io::Error::other("macOS shows no screen");
    let url = url_of(picture).ok_or(io::ErrorKind::InvalidInput)?;
    let class = AnyClass::get(c"NSScreen").ok_or_else(gone)?;
    // SAFETY: the class has this method, which takes nothing and gives a list.
    let screens: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![class, screens] };
    let (screens, workspace) = (screens.ok_or_else(gone)?, workspace().ok_or_else(gone)?);
    let options = NSDictionary::<NSString, AnyObject>::new();
    for screen in &screens {
        // SAFETY: the object has this method; the address, the screen and the options are of the
        // classes that it takes, and the last word stands for the error it may give.
        let answer: Result<(), Retained<NSError>> = unsafe {
            msg_send![
                &*workspace,
                setDesktopImageURL: &*url,
                forScreen: &*screen,
                options: &*options,
                error: _
            ]
        };
        answer.map_err(|why| io::Error::other(why.localizedDescription().to_string()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_is_light_or_dark() {
        let look = look();
        assert!(look.dark.is_some());
        for dark in [false, true] {
            let accent = accent(dark).unwrap();
            assert!(accent.iter().all(|part| (0.0..=1.0).contains(part)));
        }
    }

    #[test]
    fn a_size_that_nobody_knows_is_the_usual_one() {
        let sizes = [0, 1, 2, 3, 4, -1, i64::MAX].map(sidebar);
        assert_eq!(sizes, [0, -1, 0, 1, 0, 0, 0]);
    }
}
