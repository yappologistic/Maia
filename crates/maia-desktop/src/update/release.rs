//! What a release says about itself. All of it comes from the network and is taken only where
//! it is exactly what the project's own releases look like.

use serde::Deserialize;

use super::REPOSITORY;
use crate::sys::update::{Files, Listed};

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
    pub(crate) files: Files,
}

/// What an answer is about.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Found {
    Release(Release),
    /// One of this version without anything for this computer.
    Incomplete(String),
}

impl Release {
    /// The version without the `v`.
    pub fn number(&self) -> &str {
        self.version.trim_start_matches(['v', 'V'])
    }

    /// The page about it.
    pub fn page(&self) -> String {
        format!(
            "https://github.com/{REPOSITORY}/releases/tag/{}",
            self.version
        )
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
pub(crate) fn is_newer(current: &str, candidate: &str) -> bool {
    let (Some(current), Some(candidate)) = (version(current), version(candidate)) else {
        return false;
    };
    let later = candidate.number > current.number;
    let finished = candidate.number == current.number && current.early;
    !candidate.early && (later || finished)
}

/// Reads the answer for the latest release. `None` when it is about none.
pub(crate) fn parse(answer: &[u8]) -> Option<Found> {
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
        assets: Vec<Listed>,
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
    let files = files.filter(|file| file.address == format!("{below}{}", file.name));
    let release = Release {
        notes: answer
            .body
            .unwrap_or_default()
            .trim()
            .chars()
            .take(LONGEST_NOTES)
            .collect(),
        files: Files::of(files),
        version: tag,
    };
    Some(if release.files.are_complete() {
        Found::Release(release)
    } else {
        Found::Incomplete(release.version)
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
        // What there is for each system.
        let program = format!("maia-linux-{}", std::env::consts::ARCH);
        let sums = format!("{program}.sha256");
        let setup = format!("Maia-9.9.9-windows-{}-setup.exe", std::env::consts::ARCH);
        let file = |name: &str| {
            let address = format!("{host}/{REPOSITORY}/releases/download/{tag}/{name}");
            format!(r#"{{"name":"{name}","browser_download_url":"{address}","size":7}}"#)
        };
        let image = "Maia-9.9.9-macos-universal.dmg";
        let files = [&program, &sums, &setup, "SHA256SUMS", image]
            .map(file)
            .join(",");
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
}
