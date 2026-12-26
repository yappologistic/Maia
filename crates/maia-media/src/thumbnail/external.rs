//! The thumbnailers that other programs install (`*.thumbnailer` files): films, documents and
//! whatever else someone knows how to picture.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::files;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use super::cache::address_of;
use super::scratch::Scratch;
use crate::picture::{self, Picture};

/// One that takes longer is given up on. A film's first picture takes well below a second.
const PATIENCE: Duration = Duration::from_secs(12);
/// The largest description that is read, and how many. A desktop has a few dozen.
const LARGEST: u64 = 64 << 10;
const MOST: usize = 1000;
/// The largest picture taken from one.
const LARGEST_PICTURE: u64 = 64 << 20;
/// What one may print. Its picture goes to a file, so this is only talk.
const TALK: usize = 1 << 20;

/// The thumbnailers there are, by the type of file they are for.
#[derive(Debug, Default)]
pub(crate) struct Thumbnailers {
    commands: Vec<Vec<String>>,
    by_type: HashMap<String, usize>,
}

impl Thumbnailers {
    /// Reads the descriptions in `folders`. A file in an earlier folder hides one of the same
    /// name in a later one, and one whose program is missing does not count.
    pub(crate) fn read(folders: &[PathBuf], tools: &Tools) -> Self {
        let mut found = Self::default();
        let mut seen = HashSet::new();
        for folder in folders {
            let Ok(entries) = fs::read_dir(folder.join("thumbnailers")) else {
                continue;
            };
            let mut paths: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|end| end == "thumbnailer"))
                .take(MOST)
                .collect();
            paths.sort();
            for path in paths {
                if seen.insert(path.file_name().map(OsStr::to_owned))
                    && let Some(bytes) = files::read_start(&path, LARGEST)
                {
                    found.add(&String::from_utf8_lossy(&bytes), tools);
                }
            }
        }
        found
    }

    fn add(&mut self, text: &str, tools: &Tools) {
        let value = |name: &str| {
            text.lines().find_map(|line| {
                let (known, value) = line.split_once('=')?;
                (known.trim() == name).then(|| value.trim())
            })
        };
        let Some(command) = value("Exec").map(split) else {
            return;
        };
        let program = value("TryExec").or(command.first().map(String::as_str));
        if !program.is_some_and(|program| tools.have(program)) {
            return;
        }
        let index = self.commands.len();
        self.commands.push(command);
        for kind in value("MimeType").unwrap_or_default().split(';') {
            let kind = kind.trim();
            if !kind.is_empty() {
                self.by_type.entry(kind.to_owned()).or_insert(index);
            }
        }
    }

    /// Whether one is there for this type of file.
    pub(crate) fn has(&self, mime: &str) -> bool {
        // Of everything that has no type of its own, none would be right.
        mime != "application/octet-stream" && self.by_type.contains_key(mime)
    }

    /// Has the file at `path` pictured `side` pixels large.
    pub(crate) fn make(
        &self,
        mime: &str,
        path: &Path,
        side: u32,
        with: &Surroundings<'_>,
    ) -> Option<Picture> {
        let command = self.commands.get(*self.by_type.get(mime)?)?;
        let out = with.scratch.file("png")?;
        let (program, arguments) = command.split_first()?;
        let arguments = arguments
            .iter()
            .map(|word| fill_in(word, path, &out, side))
            .collect::<Vec<_>>();
        let answer = with
            .tools
            .tool(program)
            .ok()?
            .args(arguments)
            .timeout(PATIENCE)
            .most_output(TALK)
            .cancel(with.cancel)
            .run();
        if !answer.ok()?.ok() {
            return None;
        }
        let made = files::read_start(&out, LARGEST_PICTURE)?;
        picture::decode(&made, side)
    }
}

/// What a program that is run needs from around it.
#[derive(Clone, Copy)]
pub(crate) struct Surroundings<'a> {
    pub(crate) tools: &'a Tools,
    pub(crate) scratch: &'a Scratch,
    pub(crate) cancel: &'a Cancel,
}

/// The words of a command line. Quotes keep spaces inside a word; there is no shell.
fn split(command: &str) -> Vec<String> {
    let mut words = vec![];
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut letters = command.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' if quoted => word.get_or_insert_default().extend(letters.next()),
            letter if letter.is_whitespace() && !quoted => words.extend(word.take()),
            letter => word.get_or_insert_default().push(letter),
        }
    }
    words.extend(word);
    words
}

/// A word with its codes replaced: `%i` the file, `%u` its address, `%o` where the picture
/// goes, `%s` its size. What is put in is not looked at again, so a file called `%u.mp4` stays
/// one.
fn fill_in(word: &str, path: &Path, out: &Path, side: u32) -> OsString {
    let mut filled = Vec::with_capacity(word.len() + 64);
    let mut letters = word.bytes();
    while let Some(letter) = letters.next() {
        if letter != b'%' {
            filled.push(letter);
            continue;
        }
        match letters.next() {
            Some(b'i') => filled.extend(path.as_os_str().as_bytes()),
            Some(b'u') => filled.extend(address_of(path).bytes()),
            Some(b'o') => filled.extend(out.as_os_str().as_bytes()),
            Some(b's') => filled.extend(side.to_string().bytes()),
            Some(b'%') | None => filled.push(b'%'),
            Some(other) => filled.extend([b'%', other]),
        }
    }
    OsString::from_vec(filled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::encode_png;
    use crate::testing::{Folder, plain};

    #[test]
    fn a_command_is_split_and_filled_in_once() {
        assert_eq!(
            split(r#"a  "b c" d"e f"g "" "\"h""#),
            ["a", "b c", "de fg", "", "\"h"]
        );
        let path = Path::new("/x/%u %o.mp4");
        let fill = |word: &str| fill_in(word, path, Path::new("/tmp/o.png"), 256);
        assert_eq!(fill("%i"), "/x/%u %o.mp4");
        assert_eq!(fill("--in=%u"), "--in=file:///x/%25u%20%25o.mp4");
        assert_eq!(fill("%s%%%x"), "256%%x");
        assert_eq!(fill("%o"), "/tmp/o.png");
    }

    #[test]
    fn the_first_description_with_a_program_makes_the_picture() {
        let folder = Folder::new();
        let png = encode_png(&plain(40, 20, [1, 2, 3, 255]), &[]).unwrap();
        folder.file("made.png", png);
        // It gets the file, the place and the size as words of their own.
        folder.script(
            "bin/pictures",
            &format!(
                "[ \"$1\" = \"{0}/a b.film\" ] && [ \"$3\" = 64 ] && cp {0}/made.png \"$2\"",
                folder.display()
            ),
        );
        let entry =
            |exec: &str| format!("[Thumbnailer Entry]\nExec={exec}\nMimeType=video/x;a/b;\n");
        folder.file(
            "one/thumbnailers/film.thumbnailer",
            entry("pictures %i %o %s"),
        );
        folder.file("two/thumbnailers/film.thumbnailer", entry("other %i"));
        folder.file("two/thumbnailers/gone.thumbnailer", entry("gone %i %o"));
        let film = folder.file("a b.film", "film");
        let tools = Tools::stand_ins(&folder.join("bin"));
        let folders = [folder.join("one"), folder.join("two")];
        let found = Thumbnailers::read(&folders, &tools);
        assert_eq!(found.commands.len(), 1);
        assert!(found.has("video/x") && found.has("a/b") && !found.has("video/y"));
        let scratch = Scratch::new(folder.join("scratch"));
        let with = Surroundings {
            tools: &tools,
            scratch: &scratch,
            cancel: &Cancel::new(),
        };
        let made = found.make("video/x", &film, 64, &with).unwrap();
        assert_eq!(made.size, [40, 20]);
        // Nothing is left behind, and a failure is one.
        assert_eq!(fs::read_dir(folder.join("scratch")).unwrap().count(), 0);
        assert!(found.make("video/x", &film, 65, &with).is_none());
    }
}
