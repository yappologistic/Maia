//! Linux reads none of these files itself: that is what the programs of the desktop are for.

#[cfg(test)]
mod trust;

use std::path::{Path, PathBuf};

use crate::icons::SystemIcon;
use crate::pixels::Pixels;

#[expect(
    clippy::unnecessary_wraps,
    reason = "on another system there may be none"
)]
pub(crate) fn fonts(_: &Path, data: &Path) -> Option<PathBuf> {
    Some(data.join("fonts"))
}

pub(crate) mod pictures {
    use std::path::Path;

    use crate::picture::Picture;
    use crate::thumbnail::Surroundings;

    /// Whether files with this ending can have one.
    pub(crate) fn can(_: &str) -> bool {
        false
    }

    pub(crate) fn make(_: &Path, _: u32, _: &Surroundings<'_>) -> Option<Picture> {
        None
    }
}

pub(crate) mod pdf {
    use std::path::Path;

    use maia_base::tool::Tools;
    use maia_base::work::Cancel;

    use crate::picture::Picture;

    pub(crate) const CAN: bool = false;

    /// There is never one.
    #[derive(Debug)]
    pub(crate) enum Pdf {}

    impl Pdf {
        pub(crate) fn open(_: &Path, _: &Tools, _: &Cancel) -> Option<Self> {
            None
        }

        pub(crate) fn pages(&self) -> u32 {
            match *self {}
        }

        pub(crate) fn draw(&self, _: u32, _: u32, _: &Tools, _: &Cancel) -> Option<Picture> {
            match *self {}
        }
    }
}

pub(crate) mod facts {
    use std::path::Path;

    use maia_base::tool::Tools;
    use maia_base::work::Cancel;

    use crate::facts::Fact;

    pub(crate) const CAN: bool = false;

    pub(crate) fn read(_: &Path, _: &Tools, _: &Cancel) -> Fact {
        Fact::default()
    }
}

/// The desktop has a theme for them.
pub(crate) fn icon(_: &SystemIcon, _: u32) -> Option<Pixels> {
    None
}

pub(crate) fn sign_fonts() -> Vec<PathBuf> {
    vec![]
}
