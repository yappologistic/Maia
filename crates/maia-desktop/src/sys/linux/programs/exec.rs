//! The command line of a desktop entry, with its codes replaced.

use std::ffi::OsString;
use std::path::PathBuf;

use maia_base::uri;

use super::Application;

/// What an application is asked to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    File(PathBuf),
    /// Anything else, a web page or a mail to write.
    Address(String),
}

impl Target {
    fn path(&self) -> OsString {
        match self {
            Self::File(path) => path.clone().into_os_string(),
            Self::Address(address) => address.into(),
        }
    }

    pub(super) fn address(&self) -> String {
        match self {
            Self::File(path) => uri::from_path(path),
            Self::Address(address) => address.clone(),
        }
    }
}

/// One argument of the command, as pieces.
#[derive(Debug, Default)]
struct Word {
    /// Text and the places where a file goes.
    pieces: Vec<Piece>,
    /// It was in quotes, so it stays even when it is empty.
    quoted: bool,
}

#[derive(Debug)]
enum Piece {
    Text(String),
    /// The one file of this run.
    File,
    /// The same as an address.
    Address,
    /// Every file, each an argument of its own.
    Files,
    /// Every file as an address.
    Addresses,
    /// `--icon` and its name.
    Icon,
}

/// What is to be run for `application` to open `files`: one command, or one for each file when
/// it takes only one at a time. None for an application that names no program.
pub(crate) fn commands(application: &Application, files: &[Target]) -> Vec<Vec<OsString>> {
    let words = words(application);
    if words.is_empty() {
        return Vec::new();
    }
    let has = |wanted: fn(&Piece) -> bool| words.iter().flat_map(|word| &word.pieces).any(wanted);
    let one_each = has(|piece| matches!(piece, Piece::File | Piece::Address))
        && !has(|piece| matches!(piece, Piece::Files | Piece::Addresses));
    // An entry that says nothing of files gets them at the end.
    let at_end = !has(|piece| !matches!(piece, Piece::Text(_) | Piece::Icon));
    if one_each && files.len() > 1 {
        return files
            .iter()
            .map(|file| command(application, &words, std::slice::from_ref(file), at_end))
            .collect();
    }
    vec![command(application, &words, files, at_end)]
}

fn command(
    application: &Application,
    words: &[Word],
    files: &[Target],
    at_end: bool,
) -> Vec<OsString> {
    let addresses = || files.iter().map(|file| OsString::from(file.address()));
    let paths = || files.iter().map(Target::path);
    let mut out: Vec<OsString> = Vec::new();
    for word in words {
        let mut argument = OsString::new();
        for piece in &word.pieces {
            match piece {
                Piece::Text(text) => argument.push(text),
                Piece::File => argument.push(paths().next().unwrap_or_default()),
                Piece::Address => argument.push(addresses().next().unwrap_or_default()),
                Piece::Files => out.extend(paths()),
                Piece::Addresses => out.extend(addresses()),
                Piece::Icon if application.icon.is_empty() => {}
                Piece::Icon => out.extend(["--icon".into(), application.icon.as_str().into()]),
            }
        }
        if !argument.is_empty() || word.quoted {
            out.push(argument);
        }
    }
    if at_end {
        out.extend(paths());
    }
    out
}

/// Takes the command apart: words between blanks, double quotes around some, in which a
/// backslash makes the next character itself, and codes that start with `%`.
fn words(application: &Application) -> Vec<Word> {
    let mut words = Vec::new();
    let mut word = Word::default();
    let mut quoted = false;
    let mut chars = application.exec.chars();
    let end = |word: &mut Word, words: &mut Vec<Word>| {
        if !word.pieces.is_empty() || word.quoted {
            words.push(std::mem::take(word));
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.quoted = true;
            }
            '\\' if quoted => word.push_text(chars.next().into_iter().collect::<String>().as_str()),
            c if c.is_ascii_whitespace() && !quoted => end(&mut word, &mut words),
            '%' => match chars.next() {
                Some('f') => word.pieces.push(Piece::File),
                Some('u') => word.pieces.push(Piece::Address),
                Some('F') => word.pieces.push(Piece::Files),
                Some('U') => word.pieces.push(Piece::Addresses),
                Some('i') => word.pieces.push(Piece::Icon),
                Some('c') => word.push_text(&application.name),
                Some('k') => word.push_text(&application.file.to_string_lossy()),
                Some('%') => word.push_text("%"),
                // Codes that older versions of the specification had stand for nothing.
                _ => {}
            },
            c => word.push_text(c.encode_utf8(&mut [0; 4])),
        }
    }
    end(&mut word, &mut words);
    words
}

impl Word {
    fn push_text(&mut self, text: &str) {
        match self.pieces.last_mut() {
            Some(Piece::Text(before)) => before.push_str(text),
            _ => self.pieces.push(Piece::Text(text.to_owned())),
        }
    }
}
