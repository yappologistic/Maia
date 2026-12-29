//! A small text file that is changed in the preview and saved in place.
//!
//! The file keeps how it was written: its encoding and mark, its line breaks, its missing last
//! one, its owner, permissions and attributes, and the links that lead to it.

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::fmt;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use maia_base::files::open_plain;
use maia_base::{paths, say};

use crate::encoding::{Encoding, Written};
use crate::sys::replace::Replacement;

/// The largest file that is edited here, in bytes. In a longer one, typing would lag.
pub const LARGEST: u64 = 256 << 10;

/// Said of a file that nobody may write to.
const READ_ONLY: &str = "It is read-only";

/// How the lines of a file end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Breaks {
    /// As they are in the text. With some lines ending one way and some the other, every line
    /// keeps its own.
    AsWritten,
    /// Every one as Windows writes it. The text has plain ones while it is edited.
    Windows,
}

/// A file that was opened to be changed. The text itself is with the editor.
#[derive(Clone, Debug)]
pub struct Edit {
    path: PathBuf,
    /// What `path` led to when it was opened. This is what is written: putting a new file at
    /// `path` itself would turn a link into a copy, and leave the file it points to as it was.
    target: PathBuf,
    written: Written,
    breaks: Breaks,
    /// The text as it was read or last saved.
    saved: String,
    /// The file is what was saved last, so that there is nothing in it to keep.
    is_ours: bool,
}

/// Why a file cannot be edited here.
#[derive(Debug)]
pub enum Refused {
    /// It has more than [`LARGEST`] bytes.
    TooLarge,
    /// It may not be written to by anybody.
    ReadOnly,
    /// Some of it is not text, and would not come back as it is.
    NotText,
    /// It cannot be read, or is no file.
    Unreadable(io::Error),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => f.write_str("Too large to edit here"),
            Self::ReadOnly => f.write_str(READ_ONLY),
            Self::NotText => f.write_str("Not everything in it is text"),
            Self::Unreadable(error) => f.write_str(&say::error(error)),
        }
    }
}

/// What became of the file that a save took the place of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Before {
    /// There was none, or only what the save before had written.
    Nothing,
    /// It was put away.
    Kept,
    /// It is gone, as its disk can have no trash.
    Gone,
}

/// Why a file was not saved. It is as it was in every case.
#[derive(Debug)]
pub enum Unsaved {
    /// Saving would do something nobody may expect. It can be saved once the person has agreed to
    /// that.
    Ask(Doubt),
    /// The encoding of the file does not have this character.
    Character(char, Encoding),
    /// It may not be written to by anybody.
    ReadOnly,
    /// Its folder may not be written to, where the new file would have to be made.
    Folder,
    /// It did not work.
    Failed(io::Error),
}

/// What to ask before a file is saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// It was changed, replaced or deleted since it was opened, or a link leads elsewhere now.
    Changed,
    /// The new file would belong to someone else than the old one.
    Owner,
    /// It has other names, which would keep the old text.
    OtherNames,
}

impl fmt::Display for Unsaved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ask(Doubt::Changed) => f.write_str("The file changed since it was opened"),
            Self::Ask(Doubt::Owner) => f.write_str("The file would no longer have its owner"),
            Self::Ask(Doubt::OtherNames) => {
                f.write_str("The file has other names (hard links), which would keep the old text")
            }
            Self::Character(character, encoding) => {
                write!(f, "The file is in {encoding}, which has no “{character}”")
            }
            Self::ReadOnly => f.write_str(READ_ONLY),
            Self::Folder => f.write_str(
                "A text is saved as a new file that takes the place of the old one, and new files can't be made in this folder",
            ),
            Self::Failed(error) => f.write_str(&say::error(error)),
        }
    }
}

impl From<io::Error> for Unsaved {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

impl Doubt {
    /// Asks, unless this is among what the person `agreed` to.
    pub(crate) fn unless(self, agreed: &[Self]) -> Result<(), Unsaved> {
        if agreed.contains(&self) {
            Ok(())
        } else {
            Err(Unsaved::Ask(self))
        }
    }
}

impl Unsaved {
    /// Why no new file could be made beside the old one.
    pub(crate) fn beside(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::PermissionDenied => Self::Folder,
            _ => Self::Failed(error),
        }
    }
}

impl Edit {
    /// Opens a file, and gives its text with plain line breaks.
    pub fn open(path: &Path) -> Result<(Self, String), Refused> {
        // Neither may be a name that stands for another file: that one would be written over.
        let target = paths::whole(path)
            .and_then(|path| paths::real(&path))
            .and_then(|real| paths::whole(&real))
            .map_err(Refused::Unreadable)?;
        let missing = || Refused::Unreadable(io::ErrorKind::InvalidInput.into());
        let file = open_plain(&target).ok_or_else(missing)?;
        let about = file.metadata().map_err(Refused::Unreadable)?;
        if about.permissions().readonly() {
            return Err(Refused::ReadOnly);
        }
        let mut bytes = Vec::new();
        // One that grows while it is read is not read without end.
        file.take(LARGEST + 1)
            .read_to_end(&mut bytes)
            .map_err(Refused::Unreadable)?;
        if bytes.len() as u64 > LARGEST {
            return Err(Refused::TooLarge);
        }
        let written = Written::of(&bytes).ok_or(Refused::NotText)?;
        let text = written.read(&bytes).ok_or(Refused::NotText)?;
        let breaks = breaks_of(&text);
        let text = match breaks {
            Breaks::Windows => text.replace("\r\n", "\n"),
            Breaks::AsWritten => text.into_owned(),
        };
        let edit = Self {
            path: path.to_owned(),
            target,
            written,
            breaks,
            saved: text.clone(),
            is_ours: false,
        };
        Ok((edit, text))
    }

    /// The path it was opened by.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// How the file is encoded.
    pub fn written(&self) -> Written {
        self.written
    }

    /// Whether there is anything to save.
    pub fn is_changed(&self, text: &str) -> bool {
        self.saved != text
    }

    /// The text that was read or saved last, for going back to it.
    pub fn saved(&self) -> &str {
        &self.saved
    }

    /// What the file is to have for `text`. In UTF-8 when its encoding does not have all of it.
    pub fn draft(&self, text: &str) -> Vec<u8> {
        self.bytes(text).unwrap_or_else(|_| text.into())
    }

    /// Puts `text` in place of what the file has. The new file is written beside it and takes its
    /// place in one step, so that whoever reads it finds the old text or the new one, whole.
    /// `agreed` is what the person was asked about it and said yes to.
    ///
    /// What somebody else wrote is first given to `keep`, to put it in the trash: where it is now,
    /// and where it was. An error of the kind `Unsupported` means that there can be no trash, and
    /// the file is deleted. After any other error it goes back to its place, and nothing is saved.
    ///
    /// For a worker: it waits for the disk.
    pub fn save(
        &mut self,
        text: &str,
        agreed: &[Doubt],
        keep: impl FnOnce(&Path, &Path) -> io::Result<()>,
    ) -> Result<Before, Unsaved> {
        let bytes = self.bytes(text)?;
        if self.changed_since() {
            Doubt::Changed.unless(agreed)?;
        }
        let new = Replacement::write(&self.target, &bytes, agreed)?;
        let before = self.put_in_place(new, agreed, keep)?;
        text.clone_into(&mut self.saved);
        Ok(before)
    }

    fn put_in_place(
        &mut self,
        new: Replacement,
        agreed: &[Doubt],
        keep: impl FnOnce(&Path, &Path) -> io::Result<()>,
    ) -> Result<Before, Unsaved> {
        let mut before = Before::Nothing;
        if let Some(old) = new.put_in_place()? {
            let is_known = self.is_known(&old.path());
            // Someone may have written it in the last moment. Then theirs goes back.
            if !is_known && let Err(asks) = Doubt::Changed.unless(agreed) {
                old.put_back()?;
                return Err(asks);
            }
            if !self.is_ours || !is_known {
                before = match keep(&old.path(), &self.target) {
                    Ok(()) => Before::Kept,
                    Err(error) if error.kind() == io::ErrorKind::Unsupported => Before::Gone,
                    Err(error) => {
                        old.put_back()?;
                        return Err(error.into());
                    }
                };
            }
        }
        self.is_ours = true;
        Ok(before)
    }

    /// The text as the file has it.
    fn bytes(&self, text: &str) -> Result<Vec<u8>, Unsaved> {
        let text = match self.breaks {
            // What was pasted may have some of its own.
            Breaks::Windows => Cow::Owned(text.replace("\r\n", "\n").replace('\n', "\r\n")),
            Breaks::AsWritten => Cow::Borrowed(text),
        };
        let unknown = |character| Unsaved::Character(character, self.written.encoding);
        self.written.write(&text).map_err(unknown)
    }

    /// Whether the link leads to another file now, or to none, or the file has another text.
    fn changed_since(&self) -> bool {
        let leads_there = paths::real(&self.path).ok().as_ref() == Some(&self.target);
        !leads_there || !self.is_known(&self.target)
    }

    /// Whether the file has the text that is known. Its times would not say so for sure: two
    /// changes in one moment get the same ones, and some programs set them back.
    fn is_known(&self, path: &Path) -> bool {
        self.bytes(&self.saved).is_ok_and(|saved| {
            // One more than it should have, to see what somebody put behind it.
            let bytes = maia_base::files::read_start(path, saved.len() as u64 + 1);
            bytes.is_some_and(|bytes| bytes == saved)
        })
    }
}

/// Windows breaks are only taken out when there is no other kind: changing the rest would break a
/// script that had one such line pasted into it.
fn breaks_of(text: &str) -> Breaks {
    let mut breaks = memchr::memchr_iter(b'\n', text.as_bytes());
    let mut count = 0;
    let bytes = text.as_bytes();
    let are_windows = breaks.all(|at| {
        count += 1;
        at > 0 && bytes.get(at - 1) == Some(&b'\r')
    });
    if count > 0 && are_windows && memchr::memchr_iter(b'\r', bytes).count() == count {
        Breaks::Windows
    } else {
        Breaks::AsWritten
    }
}

/// What the Tab key puts in: a tab in a text that is indented with them, else four spaces.
pub fn indentation(text: &str) -> &'static str {
    if text.lines().any(|line| line.starts_with('\t')) {
        "\t"
    } else {
        "    "
    }
}
