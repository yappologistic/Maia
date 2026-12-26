//! What a release says about itself. All of it comes from the network and is taken only where
//! it is exactly what the project's own releases look like.

use serde::Deserialize;

use super::REPOSITORY;

/// The processor of this build, as the names of the files have it.
#[cfg(target_arch = "aarch64")]
const PROCESSOR: &str = "aarch64";
#[cfg(not(target_arch = "aarch64"))]
const PROCESSOR: &str = "x86_64";
/// The same as Debian calls it.
#[cfg(target_arch = "aarch64")]
const DEBIAN: &str = "arm64";
#[cfg(not(target_arch = "aarch64"))]
const DEBIAN: &str = "amd64";

/// The sums of every download.
pub(super) const SUMS: &str = "SHA256SUMS";
/// The longest description that is kept, in characters. Only its first lines are shown.
const LONGEST_NOTES: usize = 20_000;
/// More files than this no release has.
const MOST_FILES: usize = 200;

/// A release that is newer than the program that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Its version as the release is tagged: `v1.2.3`.
    pub version: String,
    /// What is new, in its own words.
    pub notes: String,
    pub(super) files: Vec<Download>,
}

/// A file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Download {
    pub(super) name: String,
    pub(super) address: String,
    /// What the server says of it, when it does.
    pub(super) size: Option<u64>,
    pub(super) sum: Option<String>,
}

/// What an answer is about.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Found {
    Release(Release),
    /// One of this version without a program for this processor.
    Incomplete(String),
}

/// The names of the files for this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Program,
    Image,
    Deb,
    Rpm,
    Pacman,
}

impl Kind {
    pub(super) fn file(self, number: &str) -> String {
        match self {
            Self::Program => format!("maia-linux-{PROCESSOR}"),
            Self::Image => format!("Maia-{number}-{PROCESSOR}.AppImage"),
            Self::Deb => format!("maia_{number}_{DEBIAN}.deb"),
            Self::Rpm => format!("maia-{number}-1.{PROCESSOR}.rpm"),
            Self::Pacman => format!("maia-{number}-1-{PROCESSOR}.pkg.tar.zst"),
        }
    }
}

impl Release {
    /// The version without the `v`.
    pub fn number(&self) -> &str {
        self.version.trim_start_matches(['v', 'V'])
    }

    pub(super) fn file(&self, name: &str) -> Option<&Download> {
        self.files.iter().find(|file| file.name == name)
    }
}

/// A version number, and whether it is one before the release proper (`1.2.0-beta`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Version {
    number: [u64; 3],
    early: bool,
}

fn version(text: &str) -> Option<Version> {
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let (text, _) = text.split_once('+').unwrap_or((text, ""));
    let (text, early) = match text.split_once('-') {
        Some((number, _)) => (number, true),
        None => (text, false),
    };
    let mut number = [0; 3];
    let mut parts = text.split('.');
    for (at, place) in number.iter_mut().enumerate() {
        match parts.next() {
            // Bytes first: a parser of numbers would take "+1".
            Some(part) if part.bytes().all(|byte| byte.is_ascii_digit()) => {
                *place = part.parse().ok()?;
            }
            None if at > 0 => {}
            _ => return None,
        }
    }
    parts.next().is_none().then_some(Version { number, early })
}

/// Whether `candidate` is a finished version later than `current`.
pub(super) fn is_newer(current: &str, candidate: &str) -> bool {
    let (Some(current), Some(candidate)) = (version(current), version(candidate)) else {
        return false;
    };
    let later = candidate.number > current.number;
    let finished = candidate.number == current.number && current.early;
    !candidate.early && (later || finished)
}

/// Reads the answer for the latest release. `None` when it is about none.
pub(super) fn parse(answer: &[u8]) -> Option<Found> {
    #[derive(Deserialize)]
    struct Answer {
        tag_name: String,
        #[serde(default)]
        body: Option<String>,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        prerelease: bool,
        #[serde(default)]
        assets: Vec<Asset>,
    }
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        browser_download_url: String,
        size: Option<u64>,
        digest: Option<String>,
    }
    let answer: Answer = serde_json::from_slice(answer).ok()?;
    let tag = answer.tag_name;
    // It becomes part of names of files.
    let plain = tag
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.');
    version(&tag).filter(|version| plain && !version.early)?;
    if answer.draft || answer.prerelease {
        return None;
    }
    let below = format!("https://github.com/{REPOSITORY}/releases/download/{tag}/");
    let files = answer.assets.into_iter().take(MOST_FILES);
    let files = files.filter(|file| file.browser_download_url == format!("{below}{}", file.name));
    let files = files.map(|file| Download {
        sum: file
            .digest
            .as_deref()
            .and_then(|digest| sum(digest.strip_prefix("sha256:")?)),
        size: file.size,
        name: file.name,
        address: file.browser_download_url,
    });
    let release = Release {
        notes: answer
            .body
            .unwrap_or_default()
            .trim()
            .chars()
            .take(LONGEST_NOTES)
            .collect(),
        files: files.collect(),
        version: tag,
    };
    let program = Kind::Program.file("");
    let has_sum = release
        .file(&format!("{program}.sha256"))
        .or(release.file(SUMS));
    Some(if release.file(&program).is_some() && has_sum.is_some() {
        Found::Release(release)
    } else {
        Found::Incomplete(release.version)
    })
}

/// A SHA-256 in hexadecimal, in lower case.
pub(super) fn sum(text: &str) -> Option<String> {
    let fits = text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
    fits.then(|| text.to_ascii_lowercase())
}

/// The sum that a list as `sha256sum` writes it has for the file called `name`.
pub(super) fn sum_of(list: &str, name: &str) -> Option<String> {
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
    fn versions_are_compared_as_numbers() {
        assert!(is_newer("0.2.0", "v0.10.0"));
        for (current, candidate) in [
            ("0.2.0", "v0.2.0"),
            ("0.3.0", "0.2.9"),
            ("0.2.0", "garbage"),
            ("0.2.0", "1.2.3.4"),
            ("0.2.0", "+1.0"),
            ("0.2.0", "v1.0.0-beta"),
            ("0.2.0", ""),
            ("0.2.0", "99999999999999999999.0"),
        ] {
            assert!(!is_newer(current, candidate), "{candidate}");
        }
        assert!(is_newer("1.0.0-beta.2", "v1.0.0") && is_newer("1.0", "1.0.1"));
    }

    fn answer(tag: &str, host: &str, more: &str) -> Vec<u8> {
        let program = Kind::Program.file("");
        let file = |name: &str| {
            let address = format!("{host}/{REPOSITORY}/releases/download/{tag}/{name}");
            format!(r#"{{"name":"{name}","browser_download_url":"{address}","size":7}}"#)
        };
        let files = [file(&program), file(&format!("{program}.sha256"))].join(",");
        format!(r#"{{"tag_name":"{tag}","body":" New. ","assets":[{files}]{more}}}"#).into_bytes()
    }

    #[test]
    fn only_the_projects_own_files_are_taken() {
        let github = "https://github.com";
        let Some(Found::Release(release)) = parse(&answer("v9.9.9", github, "")) else {
            panic!("a release");
        };
        assert_eq!(
            (release.number(), release.notes.as_str()),
            ("9.9.9", "New.")
        );
        let incomplete = Some(Found::Incomplete("v9.9.9".into()));
        assert_eq!(
            parse(&answer("v9.9.9", "https://evil.example", "")),
            incomplete
        );
        assert_eq!(
            parse(&answer("v9.9.9", "https://github.com.evil", "")),
            incomplete
        );
        assert_eq!(parse(br#"{"tag_name":"v9.9.9","assets":[]}"#), incomplete);
        for tag in [
            "v1.2.3-../../x",
            "v1.2.3+a/b",
            "v1.2.3-beta",
            "../1",
            "x",
            "",
        ] {
            assert_eq!(parse(&answer(tag, github, "")), None, "{tag}");
        }
        assert_eq!(
            parse(&answer("v9.9.9", github, r#","prerelease":true"#)),
            None
        );
        assert_eq!(parse(&answer("v9.9.9", github, r#","draft":true"#)), None);
        assert_eq!(parse(b"<html>"), None);
    }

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
