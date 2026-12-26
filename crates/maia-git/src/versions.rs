//! What a program of a repository's own was like when the person was asked about it. A yes is for
//! that: a pull or a script can put another file in its place under the same name.
//!
//! What such a program runs in turn is not followed. A script says anything only to its shell.

use std::path::{Path, PathBuf, is_separator};
use std::time::SystemTime;

use maia_base::folder::{About, Folder, Id, Kind};
use maia_base::paths::real;
use maia_base::tool::Tool;

/// Words of a command that are looked at. Longer ones are not written by people.
const MOST_WORDS: usize = 1000;

/// The files a program is made of, as they are at one moment. They compare equal while nobody
/// wrote to them or put others in their place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Versions(Vec<Version>);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    path: PathBuf,
    /// The disk and the number on it.
    file: (u64, u128),
    size: u64,
    mode: Option<u32>,
    /// When it was written, which anyone can set back.
    written: SystemTime,
    /// When anything about it changed, which only the system sets.
    changed: SystemTime,
}

impl Versions {
    /// Of a program that is one file.
    pub(crate) fn of_file(path: &Path) -> Self {
        Self(version(path.to_owned()).into_iter().collect())
    }

    /// Of a command that git runs in `folder`: the files that it names. Of those elsewhere only
    /// programs count, as others may be what it writes to.
    pub(crate) fn of_command(folder: &Path, command: &str) -> Self {
        let mut found: Vec<Version> = Vec::new();
        for word in words(command) {
            // Behind `$PWD/` or `$(git rev-parse --show-toplevel)/` comes a path from the top.
            let below = word
                .split_once(is_separator)
                .map(|(_, below)| folder.join(below));
            let named = [Some(folder.join(&word)), below];
            let versions = named.into_iter().flatten().filter_map(version);
            found.extend(
                versions
                    .filter(|it| it.path.starts_with(folder) || Tool::program(&it.path).is_ok()),
            );
        }
        found.sort_unstable();
        found.dedup();
        Self(found)
    }
}

fn version(path: PathBuf) -> Option<Version> {
    let about = look(&path).filter(|about| about.kind == Kind::File)?;
    let Id { disk, number } = about.id;
    Some(Version {
        path,
        file: (disk, number),
        size: about.size,
        mode: about.rights.map(|rights| rights.mode),
        written: about.modified,
        changed: about.changed,
    })
}

/// What the file is that `path` leads to. It need not be one that can be read.
pub(crate) fn look(path: &Path) -> Option<About> {
    let path = real(path).ok()?;
    let folder = Folder::open(path.parent()?, true).ok()?;
    folder.look(path.file_name()?).ok()
}

/// The words of a command, about as a shell reads them.
fn words(command: &str) -> Vec<String> {
    // An address that is a command begins like this.
    let command = command.strip_prefix("ext::").unwrap_or(command);
    let mut words = vec![String::new()];
    let mut quote = None;
    // Between brackets a command begins anew, also within a quote.
    let mut around = Vec::new();
    let mut letters = command.chars();
    while let Some(letter) = letters.next() {
        let is_end = quote.is_none()
            && (letter.is_whitespace()
                || matches!(letter, ';' | '|' | '&' | '<' | '>' | '=' | '!'))
            || quote != Some('\'') && matches!(letter, '(' | ')' | '`');
        if is_end {
            if words.len() == MOST_WORDS {
                break;
            }
            words.push(String::new());
            match letter {
                '(' => around.push(quote.take()),
                ')' => quote = around.pop().flatten(),
                _ => {}
            }
        } else if quote == Some(letter) {
            quote = None;
        } else if quote.is_none() && matches!(letter, '\'' | '"') {
            quote = Some(letter);
        } else if let Some(word) = words.last_mut() {
            let is_escape = letter == '\\' && quote != Some('\'');
            word.extend(if is_escape {
                letters.next()
            } else {
                Some(letter)
            });
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_read_as_a_shell_does() {
        for (command, read) in [
            ("tools/sign --fast %f", vec!["tools/sign", "--fast", "%f"]),
            (
                r#"!sh 'my (tools/a' "b c" d\ e"#,
                vec!["sh", "my (tools/a", "b c", "d e"],
            ),
            ("ext::a|b;c&&d", vec!["a", "b", "c", "d"]),
            (
                r#""$(git rev-parse "a b")/tools/x y" z"#,
                vec!["$", "git", "rev-parse", "a b", "/tools/x y", "z"],
            ),
            ("", vec![]),
        ] {
            assert_eq!(words(command), read, "{command}");
        }
    }
}
