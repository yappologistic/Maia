//! Windows has calls for them, and what it cannot read itself, codecs of its shop do.

pub(crate) mod facts;
pub(crate) mod pdf;
pub(crate) mod pictures;

use std::path::{Path, PathBuf};

use maia_base::own::icons;

use crate::icons::{DriveIcon, SystemIcon};
use crate::pixels::Pixels;

/// A font is installed there by a note in the registry, which is not ours to write in.
pub(crate) fn fonts(_: &Path, _: &Path) -> Option<PathBuf> {
    None
}

/// What the Explorer shows.
pub(crate) fn icon(asked: &SystemIcon, side: u32) -> Option<Pixels> {
    let of = match asked {
        SystemIcon::Folder => icons::Of::Folder,
        SystemIcon::Place(path) => icons::Of::Place(path.clone()),
        SystemIcon::Kind(end) => icons::Of::Kind(end.clone()),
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

/// The one of Windows 11 before the one of Windows 10.
pub(crate) fn sign_fonts() -> Vec<PathBuf> {
    let fonts = icons::fonts();
    ["SegoeIcons.ttf", "segmdl2.ttf"]
        .map(|name| fonts.join(name))
        .into()
}
