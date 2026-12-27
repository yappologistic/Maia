//! Lines for a project's `.gitignore`.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use maia_base::files::{read_start, write_whole};
use maia_base::names::shown;
use maia_base::say;

use crate::git::{Git, settled};
use crate::paths::{self, AT_ONCE, list_from_git};
use crate::repository::{Repository, odd};

/// No list of patterns is as long.
const LARGEST: u64 = 4 << 20;

/// What came of adding lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ignored {
    /// The lines that were asked for.
    pub lines: Vec<String>,
    /// How many of them were not there yet.
    pub added: usize,
    /// What git tracks all the same, because it did before.
    pub tracked: Vec<String>,
}

impl Ignored {
    /// "Added /build/ to .gitignore"
    pub fn note(&self) -> String {
        let what = match self.lines.as_slice() {
            [one] => one.clone(),
            several => say::count(several.len(), "line", "lines"),
        };
        let mut note = if self.added == 0 {
            format!(".gitignore already has {what}")
        } else {
            format!("Added {what} to .gitignore")
        };
        match self.tracked.as_slice() {
            [] => {}
            [one] => {
                let _ = write!(
                    note,
                    "; git still tracks {one} until it's removed with git rm --cached"
                );
            }
            several => {
                let _ = write!(
                    note,
                    "; git still tracks {} of them until they're removed with git rm --cached",
                    several.len()
                );
            }
        }
        note
    }
}

/// A name with what git would read as a pattern escaped. `None` for one that no line can hold.
fn escaped(name: &str) -> Option<String> {
    if name.is_empty() || name.contains(['\n', '\r', '\0', '\u{fffd}']) {
        return None;
    }
    let mut line = String::with_capacity(name.len() + 2);
    for letter in name.chars() {
        if matches!(letter, '*' | '?' | '[' | '\\') {
            line.push('\\');
        }
        line.push(letter);
    }
    Some(line)
}

/// The line that ignores one file or folder and nothing else: "/build/". `path` is from the
/// top of the work tree. `None` for a name that can't be in a line.
pub fn line_for(path: &Path, is_folder: bool) -> Option<String> {
    let name = escaped(&paths::text(path))?;
    // git drops spaces at the end unless they are escaped.
    let bare = name.trim_end_matches(' ');
    let spaces = "\\ ".repeat(name.len() - bare.len());
    let end = if is_folder { "/" } else { "" };
    Some(format!("/{bare}{spaces}{end}"))
}

/// The line that ignores every file with an extension: "*.log".
pub fn line_for_extension(extension: &str) -> Option<String> {
    let extension = escaped(extension)?;
    (!extension.ends_with(' ')).then(|| format!("*.{extension}"))
}

/// The extension that all of them have, when they are all files (`false` says so) and there is
/// one.
pub fn shared_extension<'a>(mut items: impl Iterator<Item = (&'a Path, bool)>) -> Option<String> {
    let extension = |(path, is_folder): (&Path, bool)| {
        let extension = path.extension().filter(|_| !is_folder)?;
        let extension = extension.to_str().filter(|extension| !extension.is_empty());
        extension.map(str::to_owned)
    };
    let first = extension(items.next()?)?;
    items
        .all(|item| extension(item).as_ref() == Some(&first))
        .then_some(first)
}

/// Adds lines to the `.gitignore` at the top of a work tree, but for those it has. `paths` are
/// what they are for, wherever they are said from. Blocks: for a worker.
pub fn ignore(
    repository: &Repository,
    lines: Vec<String>,
    paths: &[PathBuf],
) -> io::Result<Ignored> {
    let file = repository.root().join(".gitignore");
    let old = match std::fs::symlink_metadata(&file) {
        // git reads none through a link either.
        Ok(about) if !about.is_file() => return Err(odd("The .gitignore here is no plain file")),
        Ok(about) if about.len() > LARGEST => return Err(odd("The .gitignore is too large")),
        Ok(_) => {
            let old = read_start(&file, LARGEST);
            Some(old.ok_or_else(|| odd("The .gitignore can't be read"))?)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let is_new = old.is_none();
    let mut text = old.unwrap_or_default();
    let added = add(&mut text, &lines);
    if added > 0 {
        if is_new {
            // With the permissions of any new file: others work on the project too.
            let mut options = OpenOptions::new();
            let mut file = options.write(true).create_new(true).open(&file)?;
            file.write_all(&text)?;
        } else {
            write_whole(&file, &text)?;
        }
    }
    let tracked = tracked(repository, paths)?;
    Ok(Ignored {
        lines,
        added,
        tracked,
    })
}

/// Adds those of `lines` to the text of a `.gitignore` that it does not have, and says how many.
fn add(text: &mut Vec<u8>, lines: &[String]) -> usize {
    let had: HashSet<&[u8]> = text
        .split(|&byte| byte == b'\n')
        .flat_map(|line| [line, line.trim_ascii_end()])
        .collect();
    let mut new: Vec<&str> = Vec::new();
    for line in lines {
        if !had.contains(line.as_bytes()) && !new.contains(&line.as_str()) {
            new.push(line);
        }
    }
    // As the lines end that are there.
    let is_dos = memchr::memmem::find(text, b"\r\n").is_some();
    let end: &[u8] = if is_dos { b"\r\n" } else { b"\n" };
    if !new.is_empty() && text.last().is_some_and(|&byte| byte != b'\n') {
        text.extend_from_slice(end);
    }
    for line in &new {
        text.extend_from_slice(line.as_bytes());
        text.extend_from_slice(end);
    }
    new.len()
}

/// Those that git tracks, or something in them.
fn tracked(repository: &Repository, paths: &[PathBuf]) -> io::Result<Vec<String>> {
    let git = Git::open(repository)?;
    // As git names them.
    let from_top = |path: &PathBuf| repository.relative(path).unwrap_or(path).to_owned();
    let paths: Vec<PathBuf> = paths.iter().map(from_top).collect();
    let mut found = Vec::new();
    for some in paths.chunks(AT_ONCE) {
        let tool = git.read()?.args(["ls-files", "-z", "--"]).args(some);
        let told = settled(tool.run()?)?;
        let files: Vec<PathBuf> = list_from_git(&told).collect();
        let is_tracked = |path: &&PathBuf| files.iter().any(|file| file.starts_with(path));
        let names = some.iter().filter(is_tracked);
        found.extend(names.map(shown));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use maia_base::names::unfit;

    use super::*;
    use crate::testing::Fixture;

    #[test]
    fn git_reads_the_lines_as_the_names_they_are_for() {
        let at = Fixture::new();
        at.commit("tracked.env", "A=1\n", "Start");
        at.write(".gitignore", "target/");
        // Not every system takes every name.
        let is_a_name = |name: &str| unfit(OsStr::new(name.trim_end_matches('/'))).is_none();
        let mut lines = vec![
            ("notes [d].txt", "/notes \\[d].txt"),
            ("notes [draft]*.txt", "/notes \\[draft]\\*.txt"),
            ("back\\slash", "/back\\\\slash"),
            ("end  ", "/end\\ \\ "),
            ("!x", "/!x"),
            ("#y", "/#y"),
            ("logs/", "/logs/"),
            ("tracked.env", "/tracked.env"),
        ];
        lines.retain(|(name, _)| is_a_name(name));
        let (names, lines): (Vec<&str>, Vec<&str>) = lines.into_iter().unzip();
        for name in ["notes d.txt", "end", "logs/a.log"] {
            at.write(name, "x\n");
        }
        for name in names.iter().filter(|name| !name.ends_with('/')) {
            at.write(name, "A=1\n");
        }
        let made = names.iter().map(|name| {
            line_for(Path::new(name.trim_end_matches('/')), name.ends_with('/')).unwrap()
        });
        let made: Vec<String> = made.collect();
        assert_eq!(made, lines);
        let paths: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
        let told = ignore(&at.repository(), made.clone(), &paths).unwrap();
        assert_eq!(
            (told.added, &*told.tracked),
            (lines.len(), &["tracked.env".to_owned()][..])
        );
        assert_eq!(
            told.note(),
            format!(
                "Added {} lines to .gitignore; git still tracks tracked.env until it's removed \
                 with git rm --cached",
                lines.len()
            )
        );
        let whole = format!("target/\n{}\n", lines.join("\n"));
        assert_eq!(at.text(".gitignore"), whole);
        let left = at.git(&["ls-files", "--others", "--exclude-standard"]);
        assert_eq!(left, ".gitignore\nend\nnotes d.txt");
        let again = ignore(&at.repository(), made[..3].to_vec(), &paths[..3]).unwrap();
        assert_eq!(again.note(), ".gitignore already has 3 lines");
    }

    #[test]
    fn new_lines_end_as_the_old_ones() {
        let at = Fixture::new();
        at.write(".gitignore", "a\r\nb");
        let told = ignore(&at.repository(), vec!["a".into(), "c".into()], &[]).unwrap();
        assert_eq!(told.added, 1);
        assert_eq!(at.text(".gitignore"), "a\r\nb\r\nc\r\n");
    }

    #[test]
    fn a_new_file_is_for_everyone_and_a_link_is_left_alone() {
        let at = Fixture::new();
        let lines = || vec!["*.log".to_owned()];
        let told = ignore(&at.repository(), lines(), &[]).unwrap();
        assert_eq!(told.note(), "Added *.log to .gitignore");
        let file = at.root().join(".gitignore");
        let rights = crate::versions::look(&file).unwrap().rights;
        assert!(rights.is_none_or(|rights| rights.mode & 0o044 != 0));
        std::fs::remove_file(&file).unwrap();
        let elsewhere = at.outside("precious");
        std::fs::write(&elsewhere, "x\n").unwrap();
        if !maia_testkit::link(&elsewhere, &file) {
            return;
        }
        assert!(ignore(&at.repository(), lines(), &[]).is_err());
        assert_eq!(std::fs::read_to_string(elsewhere).unwrap(), "x\n");
    }

    #[test]
    fn an_extension_is_offered_when_all_have_it() {
        let shared = |items: &[(&str, bool)]| {
            shared_extension(
                items
                    .iter()
                    .map(|&(path, folder)| (Path::new(path), folder)),
            )
        };
        assert_eq!(
            shared(&[("/a/x.log", false), ("/a/y.log", false)]),
            Some("log".into())
        );
        assert_eq!(shared(&[("/a/x.log", false), ("/a/y.txt", false)]), None);
        assert_eq!(shared(&[("/a/.env", false)]), None);
        assert_eq!(shared(&[("/a/x.log", true)]), None);
        assert_eq!(line_for_extension("log").as_deref(), Some("*.log"));
        assert_eq!(line_for(Path::new("two\nlines"), false), None);
    }
}
