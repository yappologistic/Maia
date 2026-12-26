//! Setting the wallpaper of the desktop.

use std::path::Path;

use maia_base::tool::Tools;

use crate::place::Session;
use crate::sys;

/// Whether every desktop can show a picture with this extension, in lower case.
pub fn is_wallpaper(extension: &str) -> bool {
    matches!(extension, "jpg" | "jpeg" | "png" | "webp")
}

/// Sets `picture`, an absolute path, as the wallpaper of this session. Blocks.
pub fn set(session: &Session, tools: &Tools, picture: &Path) -> Result<(), String> {
    sys::wallpaper::set(session, tools, picture)
}
