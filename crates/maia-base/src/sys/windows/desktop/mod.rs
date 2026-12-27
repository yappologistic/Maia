//! What Windows itself does for a program: opening files with others, its drives, how it is set to
//! look. A desktop of freedesktop.org is spoken to over D-Bus and by its files, so Linux has none
//! of this.
//!
//! Nothing here changes which program opens what, and everything that is run is run by the shell
//! of Windows, which asks the person where it should.

mod drives;
mod look;
mod open;
mod printer;
mod programs;

pub use drives::{eject, letters, volumes};
pub use look::{look, set_wallpaper};
pub use open::{choose_program, open, open_address, print, run};
pub use printer::printer;
pub use programs::{open_with, programs_for};

pub use crate::sys::desktop::{Look, Program, Volume};

use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::core::PWSTR;

/// The part of Windows that lets programs talk to each other, ready on this thread until this is
/// dropped.
struct Shell(bool);

impl Shell {
    fn ready() -> Self {
        // SAFETY: it takes no pointer. Each success is undone by `drop`, on the same thread: the
        // type is not sent, for it is only ever a local.
        let answer =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        // It may be ready already, in another way that does as well.
        Self(answer != RPC_E_CHANGED_MODE && answer.is_ok())
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: it undoes what `ready` did on this thread.
            unsafe { CoUninitialize() };
        }
    }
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
