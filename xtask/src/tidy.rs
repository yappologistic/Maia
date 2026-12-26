//! `cargo xtask tidy`: rules of the repository that neither the compiler nor Clippy checks.
//!
//! It looks at every file Git knows or would take. Each rule is a function from the text of a
//! file to what is wrong with it, so that its tests can feed it what it has to find.

mod manifests;
mod secrets;
mod source;
mod workflows;

use std::path::Path;
use std::process::Command;

/// The largest file that is not listed in [`BINARIES`].
const LARGEST: usize = 1_000_000;

/// Files that are not text, and where. Anything else that is none does not belong here: nobody
/// can review it.
const BINARIES: [&str; 4] = [
    "assets/",
    "docs/images/",
    "packaging/icons/",
    "crates/maia-media/samples/",
];
/// What such a file may be.
const BINARY_KINDS: [&str; 7] = ["ttf", "png", "ico", "webp", "jpg", "gif", "mp4"];

/// Looks at everything and says what it found, one line each.
pub(crate) fn check(root: &Path) -> Result<Vec<String>, String> {
    let mut problems = Vec::new();
    for path in files(root)? {
        let bytes = match std::fs::read(root.join(&path)) {
            Ok(bytes) => bytes,
            // Deleted, and Git has not been told yet.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("{path}: {error}")),
        };
        let before = problems.len();
        match std::str::from_utf8(&bytes) {
            Ok(text) if !text.contains('\0') => {
                if bytes.len() > LARGEST && path != "Cargo.lock" {
                    problems.push("it is too large to be reviewed".to_owned());
                }
                text_rules(&path, text, &mut problems);
            }
            _ => binary_rules(&path, &bytes, &mut problems),
        }
        for problem in problems.iter_mut().skip(before) {
            *problem = format!("{path}: {problem}");
        }
    }
    Ok(problems)
}

/// The files Git has, and those it would take.
#[expect(
    clippy::disallowed_methods,
    reason = "this is no part of Maia, and uses nothing of it"
)]
fn files(root: &Path) -> Result<Vec<String>, String> {
    let listed = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(root)
        .output()
        .map_err(|error| format!("git cannot be run: {error}"))?;
    if !listed.status.success() {
        return Err("git cannot list the files".to_owned());
    }
    let mut files: Vec<String> = listed
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect();
    files.sort_unstable();
    files.dedup();
    Ok(files)
}

fn text_rules(path: &str, text: &str, problems: &mut Vec<String>) {
    secrets::check(path, text, problems);
    let name = path.rsplit('/').next().unwrap_or(path);
    if Path::new(path)
        .extension()
        .is_some_and(|ending| ending == "rs")
    {
        source::check(path, text, problems);
    } else if name == "Cargo.toml" {
        manifests::check(path, text, problems);
    } else if workflows::is_one(path) {
        workflows::check(path, text, problems);
    } else if path.starts_with(".cargo/") || path.contains("/.cargo/") {
        manifests::settings(text, problems);
    }
    if name == "Cargo.lock" {
        manifests::lock(text, problems);
    }
}

fn binary_rules(path: &str, bytes: &[u8], problems: &mut Vec<String>) {
    let kind = path.rsplit('.').next().unwrap_or_default();
    let known = BINARIES.iter().any(|folder| path.starts_with(folder));
    if !known || !BINARY_KINDS.contains(&kind) {
        problems.push("it is not text, so nobody can review it".to_owned());
    } else if !is_of_kind(kind, bytes) {
        problems.push(format!("it is no {kind}, whatever its name says"));
    }
}

/// Whether a file begins as those of its kind do.
fn is_of_kind(kind: &str, bytes: &[u8]) -> bool {
    match kind {
        "ttf" => bytes.starts_with(b"\0\x01\0\0"),
        "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "ico" => bytes.starts_with(b"\0\0\x01\0"),
        "webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        "jpg" => bytes.starts_with(b"\xff\xd8\xff"),
        "gif" => bytes.starts_with(b"GIF8"),
        "mp4" => bytes.get(4..8) == Some(b"ftyp"),
        _ => false,
    }
}

/// Lines with their numbers, counted from 1 as editors do.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().enumerate().map(|(at, line)| (at + 1, line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_among_the_files_is_found() {
        let mut problems = Vec::new();
        let program = b"\x7fELF\x02\x01\x01\0";
        binary_rules("tools/helper", program, &mut problems);
        binary_rules("assets/helper.so", program, &mut problems);
        assert_eq!(problems.len(), 2);
        binary_rules("assets/fonts/Font.ttf", b"\0\x01\0\0\0\x10", &mut problems);
        assert_eq!(problems.len(), 2);
        for kind in BINARY_KINDS {
            binary_rules(&format!("assets/true.{kind}"), program, &mut problems);
        }
        assert_eq!(problems.len(), 2 + BINARY_KINDS.len(), "{problems:?}");
    }
}
