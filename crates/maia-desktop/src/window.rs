//! What the window asks of the system itself, past what it draws.

use maia_base::Wake;

use crate::sys;

/// Has the system round the window as one with a toolbar, or as it does by itself. Only macOS makes
/// a difference there, from version 26 on. To be asked on the thread that has the window. True once
/// there is a window that it was done to.
pub fn round(on: bool) -> bool {
    sys::window::round(on)
}

/// How many points at its top the system covers of the window while that fills the screen: on macOS
/// its menus and the title bar, as long as the pointer is at the top of the screen. `wake` is called
/// when that changes.
pub fn covered(wake: &Wake) -> f32 {
    sys::window::covered(wake)
}
