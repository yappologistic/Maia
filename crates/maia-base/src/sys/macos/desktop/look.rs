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

/// What is set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// Whether programs should be dark, when that is said.
    pub dark: Option<bool>,
    /// The accent colour in sRGB, each part from 0 to 1.
    pub accent: Option<[f32; 3]>,
    /// More contrast is asked for.
    pub high_contrast: bool,
}

/// How macOS is set to look now. Takes some microseconds.
pub fn look() -> Look {
    autoreleasepool(|_| {
        let settings = NSUserDefaults::standardUserDefaults();
        let style = settings.stringForKey(&NSString::from_str("AppleInterfaceStyle"));
        let accent = settings.objectForKey(&NSString::from_str("AppleAccentColor"));
        let accent = accent.and_then(|it| it.downcast::<NSNumber>().ok());
        Look {
            // Light is what it is without any word of it.
            dark: Some(style.is_some_and(|style| style.to_string() == "Dark")),
            accent: accent.and_then(|accent| colour(accent.as_i64())),
            high_contrast: workspace().is_some_and(|workspace| {
                // SAFETY: the object has this method, which takes nothing and gives a BOOL.
                unsafe { msg_send![&*workspace, accessibilityDisplayShouldIncreaseContrast] }
            }),
        }
    })
}

/// The accent colours by the numbers that macOS has for them. Without a number each program has
/// its own colour. The colours are those of Apple's Human Interface Guidelines.
fn colour(number: i64) -> Option<[f32; 3]> {
    let [red, green, blue] = match number {
        -1 => [142, 142, 147],
        0 => [255, 59, 48],
        1 => [255, 149, 0],
        2 => [255, 204, 0],
        3 => [40, 205, 65],
        4 => [0, 122, 255],
        5 => [175, 82, 222],
        6 => [255, 45, 85],
        _ => return None,
    };
    Some([red, green, blue].map(|part: u8| f32::from(part) / 255.0))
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
        assert!(colour(4).is_some() && colour(-2).is_none());
    }
}
