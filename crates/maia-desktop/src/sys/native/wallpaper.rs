use std::path::Path;

use maia_base::own::desktop::set_wallpaper;
use maia_base::say;
use maia_base::tool::Tools;

pub(crate) use super::system::WALLPAPERS;
use crate::place::Session;

/// Sets `picture` as the wallpaper. The system remembers it.
pub(crate) fn set(_: &Session, tools: &Tools, picture: &Path) -> Result<(), String> {
    let set = tools
        .reach_the_system()
        .and_then(|()| set_wallpaper(picture));
    set.map_err(|why| say::error(&why))
}
