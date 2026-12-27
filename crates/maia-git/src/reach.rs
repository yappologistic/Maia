//! Whether a repository would have git look for files on another computer.
//!
//! Going into a folder is enough for git to be asked about it, and its settings may name files that
//! git reads right away: more settings, what to ignore, objects kept somewhere else. Windows signs
//! in to the computer such a name is about, so a folder out of a download could have it show the
//! person's password there. git itself opens them, so they are looked for before it runs.

use std::path::{Path, PathBuf};

use maia_base::files::read_start;
use maia_base::paths::{home, leads_away};

use crate::paths::from_git;

/// Settings take a few kilobytes, and so does the list of places with objects.
const LONGEST: u64 = 4 << 20;
/// Files with settings that lead to each other. With more, it is up to something.
const MOST: usize = 50;

/// Whether the repository at `root` leads away from where it is, by the settings in the folder
/// `own` of this work tree or in the one that its work trees share. Reads the disk.
pub(crate) fn reaches_out(root: &Path, own: &Path, shared: &Path) -> bool {
    let mut settings = vec![shared.join("config"), own.join("config.worktree")];
    let mut at = 0;
    while let Some(file) = settings.get(at).cloned() {
        at += 1;
        let Some(text) = read_start(&file, LONGEST) else {
            continue;
        };
        for (key, path) in paths(&text) {
            if leads_away(root, &path) || at > MOST {
                return true;
            }
            if key == b"path" {
                settings.push(beside(&file, &path));
            }
        }
    }
    let mut stores = vec![shared.join("objects")];
    let mut at = 0;
    while let Some(store) = stores.get(at).cloned() {
        at += 1;
        let list = read_start(&store.join("info").join("alternates"), LONGEST);
        for line in list.unwrap_or_default().split(|&byte| byte == b'\n') {
            let line = line.trim_ascii();
            if line.is_empty() {
                continue;
            }
            let path = from_git(&plain(line));
            if leads_away(root, &path) || at > MOST {
                return true;
            }
            stores.push(store.join(path));
        }
    }
    false
}

/// The file that a setting in `file` names.
fn beside(file: &Path, path: &Path) -> PathBuf {
    match path.strip_prefix("~") {
        Ok(rest) => home().join(rest),
        Err(_) => file.parent().unwrap_or(file).join(path),
    }
}

/// Every setting that may name a file, as its last word in lower case and what it says. Where the
/// heading of a section ends is not looked for, so there may be some too many. The address of a
/// remote is none: git goes there only when it is told to.
fn paths(text: &[u8]) -> Vec<(Vec<u8>, PathBuf)> {
    const REMOTE: [&[u8]; 3] = [b"url", b"pushurl", b"insteadof"];
    let text = joined(text);
    let mut found = Vec::new();
    for line in text.split(|&byte| byte == b'\n') {
        for equals in memchr::memchr_iter(b'=', line) {
            let Some((before, after)) = line.split_at_checked(equals) else {
                continue;
            };
            let before = before.trim_ascii_end();
            let word = before.iter().rev();
            let word = word.take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'-');
            let key = before
                .get(before.len() - word.count()..)
                .unwrap_or_default();
            let key = key.to_ascii_lowercase();
            if !REMOTE.contains(&key.as_slice()) {
                let value = plain(after.get(1..).unwrap_or_default().trim_ascii());
                let value = value.strip_prefix(b":(optional)").unwrap_or(&value);
                found.push((key, from_git(value)));
            }
        }
    }
    found
}

/// `text` with the lines as one that go on after a backslash.
fn joined(text: &[u8]) -> Vec<u8> {
    let mut whole = Vec::with_capacity(text.len());
    for line in text.split_inclusive(|&byte| byte == b'\n') {
        let ended = line.strip_suffix(b"\r\n").or(line.strip_suffix(b"\n"));
        let slashes = |line: &[u8]| line.iter().rev().take_while(|&&it| it == b'\\').count();
        let goes_on = ended.filter(|line| slashes(line) % 2 == 1);
        whole.extend(goes_on.map_or(line, |line| line.strip_suffix(b"\\").unwrap_or(line)));
    }
    whole
}

/// A value without its quotes, wherever they are, and with what a backslash stands before.
fn plain(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    let mut bytes = value.iter().copied();
    while let Some(byte) = bytes.next() {
        match byte {
            b'"' => {}
            b'\\' => out.extend(bytes.next()),
            byte => out.push(byte),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_name_a_file_is_read() {
        let named = |text: &str| -> Vec<(String, PathBuf)> {
            paths(text.as_bytes())
                .into_iter()
                .map(|(key, path)| (String::from_utf8(key).unwrap(), path))
                .collect()
        };
        for text in [
            "[include]\n\tpath = //nas/x\n",
            "[include] PATH=\"//nas/x\"",
            "[include]\r\n path = \\\r\n  //nas/x\r\n",
            "[include]\npath = /\"/na\"s/x",
            "[include]\npath = :(optional)//nas/x",
            "[includeIf \"gitdir:a\"]path=//nas/x",
        ] {
            let found = named(text);
            let wanted = ("path".to_owned(), from_git(b"//nas/x"));
            assert!(found.contains(&wanted), "{text}: {found:?}");
        }
        assert_eq!(named("[remote \"a\"]\n\turl = //nas/x\n[core]\nbare"), []);
        let back = plain(br#""\\\\nas\\x""#);
        assert_eq!(back, br"\\nas\x");
    }

    #[test]
    fn settings_that_lead_in_a_circle_end() {
        let at = crate::testing::Fixture::new();
        let git = at.root().join(".git");
        at.git(&["config", "include.path", "more"]);
        at.write(".git/more", "[include]\n\tpath = more\n");
        assert!(
            reaches_out(at.root(), &git, &git),
            "that is no repository to look into"
        );
    }

    #[test]
    #[cfg(windows)]
    fn a_repository_that_leads_to_another_computer_is_left_alone() {
        use crate::Repository;
        let at = crate::testing::Fixture::new();
        let is_seen = || Repository::around(at.root(), &at.tools()).is_some();
        assert!(is_seen());
        let settings = at.text(".git/config");
        for more in [
            "[include]\n\tpath = //nas.invalid/x/config\n",
            "[core]\n\texcludesFile = \\\\\\\\nas.invalid\\\\x\\\\ignored\n",
            "[include]\n\tpath = more\n",
        ] {
            at.write(".git/more", "[core]\nattributesFile = //nas.invalid/x/a\n");
            at.write(".git/config", format!("{settings}{more}"));
            assert!(!is_seen(), "{more}");
        }
        at.write(".git/config", &settings);
        assert!(is_seen());
        at.write(".git/objects/info/alternates", "//nas.invalid/x/objects\n");
        assert!(!is_seen());
    }
}
