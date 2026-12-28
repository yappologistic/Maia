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

pub use drives::{eject, letters, volumes};
pub use look::{look, set_wallpaper};
pub use open::{choose_program, open, open_address, print, run, show};
pub use printer::printer;
pub use programs::{open_with, programs_for};

pub use crate::sys::desktop::{Look, Program, Volume};

use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::PWSTR;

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
