//! What Windows itself does for a program: opening files with others, its drives, how it is set to
//! look. A desktop of freedesktop.org is spoken to over D-Bus and by its files, so Linux has none
//! of this.
//!
//! Nothing here changes which program opens what, for which there is `registry`. Everything that is
//! run is run by the shell of Windows, which asks the person where it should.

mod drives;
mod look;
mod open;
mod printer;
mod programs;
mod properties;
mod shown;

pub use drives::{eject, letters, volumes};
pub use look::{Changes, look, set_wallpaper};
pub use open::{choose_program, open, open_address, print, run, run_as_administrator, show};
pub use printer::printer;
pub use programs::{open_with, programs_for};
pub use properties::properties;
pub use shown::Shown;

pub use crate::sys::desktop::{Look, Program, Volume};

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetErrorMode};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
use windows::core::PWSTR;

/// Whether the person signs out or the computer shuts down. Nothing new should begin then.
pub fn session_ends() -> bool {
    // SAFETY: it only reads one number of the system.
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

/// From now on a program that cannot be started is an error for this one, and for those that it
/// starts. Windows would show a box about it, and whoever started it would wait for an answer.
pub fn without_boxes() {
    // SAFETY: it only sets how this process hears of errors.
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS) };
}

/// Text that the shell made for the caller to free.
///
/// # Safety
///
/// `text` is null, or a text with a nul at its end that `CoTaskMemFree` is for and that nobody
/// uses after this.
unsafe fn taken(text: PWSTR) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: the caller says so.
    let words = unsafe { text.to_string() }.ok();
    // SAFETY: the same; it is not used again.
    unsafe { CoTaskMemFree(Some(text.0.cast())) };
    words
}
