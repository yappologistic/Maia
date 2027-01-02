//! Windows has calls for them, and what it cannot read itself, codecs of its shop do.

pub(crate) mod facts;
pub(crate) mod pdf;
pub(crate) mod pictures;

use std::path::{Path, PathBuf};

use maia_base::own::icons;

use crate::font::trace::Mask;
use crate::icons::{DriveIcon, SystemIcon, Without};
use crate::pixels::Pixels;

/// A font is installed there by a note in the registry, which is not ours to write in.
pub(crate) fn fonts(_: &Path, _: &Path) -> Option<PathBuf> {
    None
}

/// What the Explorer shows, which is the same in a dark window.
pub(crate) fn icon(asked: &SystemIcon, side: u32, _: bool) -> Result<Pixels, Without> {
    match asked {
        // A program here has an ending, and a shortcut shows by itself that it is one.
        SystemIcon::Program | SystemIcon::Link => Err(Without::Plain),
        _ => drawn(asked, side).ok_or(Without::Later),
    }
}

fn drawn(asked: &SystemIcon, side: u32) -> Option<Pixels> {
    let of = match asked {
        SystemIcon::Folder | SystemIcon::Labelled(..) | SystemIcon::Package(_) => icons::Of::Folder,
        SystemIcon::Place(known) => icons::Of::Place(*known),
        SystemIcon::Kind(end) => icons::Of::Kind(end.clone()),
        SystemIcon::Program | SystemIcon::Link => return None,
        SystemIcon::Computer => icons::Of::Computer,
        SystemIcon::Bin => icons::Of::Bin,
        SystemIcon::Own(path, _) => icons::Of::Own(path.clone()),
        SystemIcon::Drive(drive) => icons::Of::Drive(match drive {
            DriveIcon::Fixed => icons::Drive::Fixed,
            DriveIcon::Removable => icons::Drive::Removable,
            DriveIcon::Network => icons::Drive::Network,
        }),
    };
    let picture = icons::icon(&of, side)?;
    let [width, height] = picture.size;
    Pixels::new(width, height, picture.rgba)
}

/// Its programs take their signs from a font.
pub(crate) fn symbols<T>(_: &[(&str, u16)], _: impl FnMut(Option<Mask>) -> T) -> Vec<T> {
    vec![]
}

/// The one of Windows 11 before the one of Windows 10.
pub(crate) fn sign_fonts() -> Vec<PathBuf> {
    let fonts = icons::fonts();
    ["SegoeIcons.ttf", "segmdl2.ttf"]
        .map(|name| fonts.join(name))
        .into()
}
