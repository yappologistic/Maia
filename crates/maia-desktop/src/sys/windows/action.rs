//! A command of the person's own, taken apart here: the shells of Windows would read a name as a
//! part of the command, whatever is around it.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::action::words;

/// The program and its arguments for `command`. Each place gives words of its own, or a part of
/// one when it stands within a word.
pub(crate) fn filled(
    command: &str,
    folder: &Path,
    files: &[PathBuf],
) -> Result<Vec<OsString>, String> {
    let names = || files.iter().filter_map(|file| file.file_name());
    let mut out = Vec::new();
    for word in words(command) {
        match word.as_str() {
            "%F" => out.extend(files.iter().map(OsString::from)),
            "%n" => out.extend(names().map(OsStr::to_owned)),
            "%f" => out.extend(files.first().map(OsString::from)),
            _ if word.contains("%F") || word.contains("%n") => {
                return Err(
                    "%F and %n stand for several words, so nothing can be around them".into(),
                );
            }
            _ => out.push(within(&word, folder, files.first())),
        }
    }
    if out.is_empty() {
        return Err("There is nothing to run".into());
    }
    Ok(out)
}

/// `word` with its places filled in, once: a file may be called `%d`.
fn within(word: &str, folder: &Path, first: Option<&PathBuf>) -> OsString {
    let mut out = OsString::new();
    let mut rest = word;
    while let Some((before, after)) = rest.split_once('%') {
        out.push(before);
        let place = after.chars().next();
        match place {
            Some('d') => out.push(folder),
            Some('f') => out.push(first.map_or(OsStr::new(""), |file| file.as_os_str())),
            Some('%') => out.push("%"),
            _ => {
                out.push("%");
                rest = after;
                continue;
            }
        }
        rest = after.get(1..).unwrap_or_default();
    }
    out.push(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(command: &str, files: &[&str]) -> Vec<String> {
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        let words = filled(command, Path::new(r"D:\a b"), &files).unwrap();
        words
            .iter()
            .map(|word| word.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn a_name_stays_one_word_and_means_nothing() {
        let files = [r"D:\a b\x & calc.txt", r"D:\a b\%d.txt"];
        assert_eq!(said("app %F", &files), ["app", files[0], files[1]]);
        assert_eq!(said("app %n", &files), ["app", "x & calc.txt", "%d.txt"]);
        assert_eq!(
            said("app /in=%d \"/f %f\" 100%% 5%", &files),
            [
                "app",
                r"/in=D:\a b",
                r"/f D:\a b\x & calc.txt",
                "100%",
                "5%"
            ]
        );
        assert_eq!(said("app --at %f", &files[1..]), ["app", "--at", files[1]]);
        assert_eq!(said("app %f %F", &[]), ["app"]);
        for bad in ["app x%F", "app \"%n y\"", " "] {
            assert!(filled(bad, Path::new("d"), &[]).is_err(), "{bad}");
        }
    }
}
