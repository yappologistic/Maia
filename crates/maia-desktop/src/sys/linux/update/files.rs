//! The files of a release that are for this computer, and the sums that they must have.

use serde::Deserialize;

/// The processor of this build, as the names of the files have it.
const PROCESSOR: &str = std::env::consts::ARCH;
/// The same as Debian calls it.
#[cfg(target_arch = "aarch64")]
const DEBIAN: &str = "arm64";
#[cfg(not(target_arch = "aarch64"))]
const DEBIAN: &str = "amd64";

/// The sums of every download.
pub(crate) const SUMS: &str = "SHA256SUMS";

/// A file as an answer lists it.
#[derive(Deserialize)]
pub(crate) struct Listed {
    pub(crate) name: String,
    #[serde(rename = "browser_download_url")]
    pub(crate) address: String,
    size: Option<u64>,
    digest: Option<String>,
}

/// A file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Download {
    pub(crate) name: String,
    pub(crate) address: String,
    /// What the server says of it, when it does.
    pub(super) size: Option<u64>,
    pub(super) sum: Option<String>,
}

impl From<Listed> for Download {
    fn from(file: Listed) -> Self {
        let digest = file.digest.as_deref();
        Self {
            sum: digest.and_then(|digest| sum(digest.strip_prefix("sha256:")?)),
            size: file.size,
            name: file.name,
            address: file.address,
        }
    }
}

/// The files of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Files(pub(super) Vec<Download>);

impl Files {
    pub(crate) fn of(files: impl Iterator<Item = Listed>) -> Self {
        Self(files.map(Into::into).collect())
    }

    /// Whether the program is among them, for this processor and with its sum.
    pub(crate) fn are_complete(&self) -> bool {
        let program = Kind::Program.file("");
        let has_sum = self.get(&format!("{program}.sha256")).or(self.get(SUMS));
        self.get(&program).is_some() && has_sum.is_some()
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Download> {
        self.0.iter().find(|file| file.name == name)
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

/// A SHA-256 in hexadecimal, in lower case.
pub(crate) fn sum(text: &str) -> Option<String> {
    let fits = text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
    fits.then(|| text.to_ascii_lowercase())
}

/// The sum that a list as `sha256sum` writes it has for the file called `name`.
pub(crate) fn sum_of(list: &str, name: &str) -> Option<String> {
    list.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        let (first, second) = (words.next()?, words.next()?);
        let names = second.strip_prefix('*').unwrap_or(second) == name && words.next().is_none();
        names.then(|| sum(first)).flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sum_belongs_to_a_name() {
        let hex = "Ab".repeat(32);
        let list = format!("{}  other\n{hex}  maia\n{hex} *star\n", "c".repeat(64));
        assert_eq!(sum_of(&list, "maia"), Some(hex.to_lowercase()));
        assert_eq!(sum_of(&list, "star"), Some(hex.to_lowercase()));
        assert_eq!(sum_of(&list, "mai"), None);
        assert_eq!(sum_of("abc  maia", "maia"), None);
        assert_eq!(sum(&"g".repeat(64)), None);
    }
}
