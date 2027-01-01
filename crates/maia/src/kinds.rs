//! What the system calls the kinds of files, for the style of macOS. It is asked on a thread of its
//! own and once for each ending; until it has answered, the words are Maia's.

use std::path::Path;

use maia_base::Wake;
use maia_base::names::extension_at;
use maia_desktop::mime::{Shape, Types, words_of_system};
use maia_fs::learn::Learned;

/// What macOS calls a program without an ending.
const PROGRAM: &str = "Unix Executable File";
/// The ending of an application, which is a folder.
const APPLICATION: &str = "app";

/// The kinds that a list of Finder has several words for, the longest first. It takes the first ones
/// that have room, and where none have the last. They are the same in macOS 15 and 26.
const IN_LISTS: [&[&str]; 26] = [
    &["Plain Text Document", "Plain Text", "Text"],
    &["PDF Document", "PDF"],
    &["Rich Text Document", "RTF Document", "RTF"],
    &["HTML document", "HTML"],
    &["GIF Image", "GIF"],
    &["JPEG image", "JPEG"],
    &["PNG image", "PNG"],
    &["TIFF image", "TIFF"],
    &["HEIF Image", "HEIF"],
    &["ZIP archive", "ZIP"],
    &["QuickTime movie", "QT movie", "Movie"],
    &["MPEG-4 movie", "Movie"],
    &["Electronic Publication (EPUB)", "EPUB"],
    &[
        "Office Open XML spreadsheet",
        "Office spreadsheet",
        "Spreadsheet",
    ],
    &[
        "Office Open XML word processing document",
        "Office word processing document",
    ],
    &[
        "Microsoft Word Open XML word processing document",
        "Microsoft word processing document",
        "Word document",
        "Word",
    ],
    &[
        "Rich Text Document with Attachments",
        "RTF Document with Attachments",
        "RTF with Attachments",
        "RTFD",
    ],
    &["Keynote Document", "Keynote"],
    &["Numbers Spreadsheet", "Numbers"],
    &["Numbers Document", "Numbers"],
    &["Pages Document", "Pages"],
    &["Pages Publication", "Pages"],
    &["Objective-C Source", "Objective-C", "ObjC"],
    &["Objective-C++ Source", "Objective-C++", "ObjC++"],
    &["Application", "App"],
    &["Document", "Doc"],
];
/// About the width of a letter in a list.
pub const LETTER: f32 = 7.0;
/// The room for a kind in a list that nobody changed.
const USUAL: f32 = 101.5;

/// What a list of Finder says in `room` points where the system says `words`.
pub fn in_list(words: String, room: f32) -> String {
    let is_it = |known: &&&[&str]| known.iter().any(|one| one.eq_ignore_ascii_case(&words));
    let Some(known) = IN_LISTS.iter().find(is_it) else {
        return words;
    };
    let fits = |one: &&&str| one.chars().count() as f32 * LETTER <= room;
    let one = known.iter().find(fits).or(known.last());
    one.map_or_else(String::new, |one| (*one).to_owned())
}

/// The same in the usual room, which lists are grouped and ordered by.
pub fn in_usual_list(words: String) -> String {
    in_list(words, USUAL)
}

/// The words of the system, by endings in small letters. Those of a file that it knows nothing of
/// are at no ending at all.
#[derive(Debug)]
pub struct Kinds(Learned<String>);

impl Kinds {
    /// Calls `wake` when the system has answered.
    pub fn new(wake: Wake) -> Self {
        Self(Learned::new(
            "kinds",
            |ending| words_of_system(ending.to_str()?),
            wake,
        ))
    }

    /// What the system calls a file called `name`. Where it has only its word for any file and Maia's
    /// `types` have a better one, that one is left to be shown, as it is until the system has
    /// answered: both are `None`.
    pub fn of(&self, types: &Types, name: &str, shape: Shape) -> Option<String> {
        let (is_folder, at) = (shape == Shape::Folder, extension_at(name.as_bytes()));
        let ending = name.get(at..).unwrap_or_default().to_lowercase();
        if is_folder && ending != APPLICATION {
            return None;
        }
        if !ending.is_empty()
            && let Some(words) = self.0.ask(Path::new(&ending))?
        {
            return Some(words.to_string());
        }
        if is_folder || types.has_words(name) {
            None
        } else if shape == Shape::Executable {
            Some(PROGRAM.to_owned())
        } else {
            let any = self.0.ask(Path::new(""))?;
            any.map(|words| words.to_string())
        }
    }

    /// Changes whenever the system has answered.
    pub fn generation(&self) -> u64 {
        self.0.generation()
    }

    /// Has the system call files with this `ending` so.
    #[cfg(test)]
    pub fn learn(&self, ending: &str, words: &str) {
        self.0.learn(Path::new(ending), Some(words.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_said_in_as_many_words_as_have_room() {
        // As seen in Finder of macOS 15 and 26, where the system says what is on the left.
        for (words, seen) in [
            ("Plain Text Document", "Plain Text"),
            ("PDF document", "PDF Document"),
            ("Rich Text Document", "RTF Document"),
            ("GIF image", "GIF Image"),
            ("JPEG image", "JPEG image"),
            ("QuickTime movie", "QT movie"),
            ("MPEG-4 movie", "MPEG-4 movie"),
            ("Electronic Publication (EPUB)", "EPUB"),
            ("Office Open XML spreadsheet", "Spreadsheet"),
            ("Keynote Document", "Keynote"),
            ("HTML document", "HTML document"),
            ("Application", "Application"),
            ("Markdown Document", "Markdown Document"),
        ] {
            assert_eq!(in_usual_list(words.into()), seen);
        }
        let text = |room| in_list("Plain Text Document".into(), room);
        assert_eq!(text(200.0), "Plain Text Document");
        assert_eq!([text(40.0), text(5.0)], ["Text", "Text"]);
    }
}
