//! What the window asks of the system itself, past what it draws.

use crate::sys;

/// Has the system round the window as one with a toolbar, or as it does by itself. Only macOS makes
/// a difference there, from version 26 on. To be asked on the thread that has the window. True once
/// there is a window that it was done to.
pub fn round(on: bool) -> bool {
    sys::window::round(on)
}
