//! The files of a release that are for this computer.

use crate::sys::downloads::{Files, SUMS};

/// The processor of this build, as the names of the files have it.
const PROCESSOR: &str = std::env::consts::ARCH;
/// The same as Debian calls it.
#[cfg(target_arch = "aarch64")]
const DEBIAN: &str = "arm64";
#[cfg(not(target_arch = "aarch64"))]
const DEBIAN: &str = "amd64";

impl Files {
    /// Whether the program is among them, for this processor and with its sum.
    pub(crate) fn are_complete(&self) -> bool {
        let program = Kind::Program.file("");
        let has_sum = self.get(&format!("{program}.sha256")).or(self.get(SUMS));
        self.get(&program).is_some() && has_sum.is_some()
    }
}

/// The names of the files for this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Program,
    Image,
    Deb,
    Rpm,
    Pacman,
}

impl Kind {
    pub(crate) fn file(self, number: &str) -> String {
        match self {
            Self::Program => format!("maia-linux-{PROCESSOR}"),
            Self::Image => format!("Maia-{number}-{PROCESSOR}.AppImage"),
            Self::Deb => format!("maia_{number}_{DEBIAN}.deb"),
            Self::Rpm => format!("maia-{number}-1.{PROCESSOR}.rpm"),
            Self::Pacman => format!("maia-{number}-1-{PROCESSOR}.pkg.tar.zst"),
        }
    }
}
