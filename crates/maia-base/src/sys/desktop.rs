//! What the systems that are their own desktop say of it, each in its own way.

use std::path::PathBuf;

/// More programs than this for one ending are not listed.
pub(crate) const MOST_PROGRAMS: usize = 40;

/// A program that opens files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// What tells it from the others. On macOS it is the path of its bundle.
    pub id: String,
    /// What it is called.
    pub name: String,
}

/// A drive or volume that files are on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volume {
    /// Where it is, `E:\` or `/Volumes/Photos`.
    pub root: PathBuf,
    /// The name it was given; that of a share on Windows is `\\server\share`.
    pub name: String,
    /// What it is formatted as, `NTFS`; in words on macOS, and nothing for a share on Windows.
    pub filesystem: String,
    /// Its bytes; 0 for a share, which might take long to say.
    pub size: u64,
    /// Its disk, the same text for all that are on one.
    pub disk: String,
    /// What the maker calls the disk; macOS says it only to those who ask much longer.
    pub model: String,
    /// It can be taken out.
    pub removable: bool,
    /// Another computer has it.
    pub remote: bool,
}

/// How the system is set to look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// Whether programs should be dark, when that is said.
    pub dark: Option<bool>,
    /// The accent colour in sRGB, each part from 0 to 1.
    pub accent: Option<[f32; 3]>,
    /// The accent colour as Windows has it in light windows and in dark ones.
    pub shades: Option<[[f32; 3]; 2]>,
    /// More contrast is asked for.
    pub high_contrast: bool,
    /// The colours that a contrast theme of Windows has: the ground, what is written on it, what is chosen,
    /// and links.
    pub contrast: Option<[[f32; 3]; 4]>,
    /// Windows may let through what is behind them. The person, a battery that runs low or a
    /// remote session can be against it.
    pub translucent: bool,
    /// How large the signs in sidebars are: 0 is the usual size, -1 a smaller and 1 a larger one.
    /// Only macOS has a setting for it.
    pub sidebar: i8,
}
