//! macOS has a program for each, which can be shut in like any other.

pub(crate) mod facts;
pub(crate) mod pdf;
pub(crate) mod pictures;

use std::path::{Path, PathBuf};

use maia_base::own::icons;
use maia_base::paths::Known;

use crate::font::trace::Mask;
use crate::icons::{DriveIcon, SystemIcon, Without};
use crate::pixels::Pixels;

#[expect(
    clippy::unnecessary_wraps,
    reason = "on another system there may be none"
)]
pub(crate) fn fonts(home: &Path, _: &Path) -> Option<PathBuf> {
    Some(home.join("Library/Fonts"))
}

/// What the Finder shows.
pub(crate) fn icon(asked: &SystemIcon, side: u32, dark: bool) -> Result<Pixels, Without> {
    let of = match asked {
        SystemIcon::Folder => icons::Of::Folder,
        SystemIcon::Labelled(end, label) => icons::Of::Labelled(end.clone(), *label),
        SystemIcon::Place(known) => match known {
            Known::Desktop => icons::Of::Place(icons::Place::Desktop),
            Known::Downloads => icons::Of::Place(icons::Place::Downloads),
            Known::Documents => icons::Of::Place(icons::Place::Documents),
            Known::Music => icons::Of::Place(icons::Place::Music),
            Known::Pictures => icons::Of::Place(icons::Place::Pictures),
            Known::Videos => icons::Of::Place(icons::Place::Movies),
            Known::Public => icons::Of::Place(icons::Place::Public),
            Known::Templates => icons::Of::Folder,
        },
        SystemIcon::Program => icons::Of::Program,
        SystemIcon::Link => icons::Of::Link,
        SystemIcon::Package(end) => icons::Of::Package(end.clone()),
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
    let picture = icons::icon(&of, side, dark).map_err(|why| match why {
        icons::Without::Plain => Without::Plain,
        icons::Without::Later => Without::Later,
    })?;
    let [width, height] = picture.size;
    Pixels::new(width, height, picture.rgba).ok_or(Without::Plain)
}

/// What `each` makes of SF Symbols, one after the other, as far as this macOS has them.
pub(crate) fn symbols<T>(names: &[(&str, u16)], mut each: impl FnMut(Option<Mask>) -> T) -> Vec<T> {
    let mask = |symbol: icons::Symbol| Mask {
        size: symbol.size,
        cover: symbol.cover,
        middle: symbol.middle,
        text: symbol.text,
    };
    icons::symbols(names, |symbol| each(symbol.map(mask)))
}

/// They are no font that can be read.
pub(crate) fn sign_fonts() -> Vec<PathBuf> {
    vec![]
}
