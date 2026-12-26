//! One name being typed.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use maia_base::names::number_at;

use crate::rename::text::Text;

/// A name being typed. Places in it are counted in characters.
#[derive(Clone, Debug)]
pub struct Field {
    path: PathBuf,
    folder: bool,
    original: Text,
    text: Vec<char>,
    /// Where the selection began; the caret is its other end.
    anchor: usize,
    caret: usize,
}

impl Field {
    pub(super) fn new(path: PathBuf, folder: bool) -> Self {
        let original = Text::of(path.file_name().unwrap_or_default());
        let mut field = Self {
            path,
            folder,
            text: original.text.chars().collect(),
            original,
            anchor: 0,
            caret: 0,
        };
        field.caret = field.stem_end();
        field
    }

    /// What is renamed.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What is typed.
    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    /// Where the caret is.
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// What is selected; empty at the caret when nothing is.
    pub fn selection(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub(super) fn original(&self) -> &str {
        &self.original.text
    }

    /// The name that is typed, without spaces at its ends.
    pub(super) fn name(&self) -> OsString {
        self.original.name(self.text().trim())
    }

    /// Where the extension begins, before its dot. A folder has none.
    pub(super) fn stem_end(&self) -> usize {
        if self.folder {
            return self.text.len();
        }
        let text = self.text();
        let (stem, _) = text.split_at(number_at(text.as_bytes()));
        stem.chars().count()
    }

    pub(super) fn selected_or_all(&self) -> String {
        let selection = self.selection();
        let some = self.text.get(selection).filter(|some| !some.is_empty());
        some.unwrap_or(&self.text).iter().collect()
    }

    pub(super) fn select(&mut self, from: usize, to: usize) {
        self.anchor = from.min(self.text.len());
        self.caret = to.min(self.text.len());
    }

    /// Selects as much before the caret.
    pub(super) fn select_before(&mut self, length: usize) {
        self.anchor = self.caret.saturating_sub(length);
    }

    pub(super) fn go(&mut self, to: usize, select: bool) {
        self.caret = to.min(self.text.len());
        if !select {
            self.anchor = self.caret;
        }
    }

    pub(super) fn left(&mut self, word: bool, select: bool) {
        let selection = self.selection();
        let to = if word {
            self.word_before()
        } else if !select && !selection.is_empty() {
            selection.start
        } else {
            self.caret.saturating_sub(1)
        };
        self.go(to, select);
    }

    pub(super) fn right(&mut self, word: bool, select: bool) {
        let selection = self.selection();
        let to = if word {
            self.word_after()
        } else if !select && !selection.is_empty() {
            selection.end
        } else {
            self.caret + 1
        };
        self.go(to, select);
    }

    pub(super) fn backspace(&mut self, word: bool) {
        if !self.delete_selection() {
            self.left(word, true);
            self.delete_selection();
        }
    }

    pub(super) fn delete(&mut self, word: bool) {
        if !self.delete_selection() {
            self.right(word, true);
            self.delete_selection();
        }
    }

    /// Whether anything was selected.
    pub(super) fn delete_selection(&mut self) -> bool {
        let selection = self.selection();
        let some = !selection.is_empty();
        self.go(selection.start, false);
        self.text.drain(selection);
        some
    }

    /// Types `text` over what is selected, and says how many characters of it a name can have.
    pub(super) fn insert(&mut self, text: &str) -> usize {
        self.delete_selection();
        let before = self.text.len();
        let fits = |char: &char| !matches!(char, '\n' | '\r' | '/' | '\0');
        let at = self.caret;
        self.text.splice(at..at, text.chars().filter(fits));
        let length = self.text.len() - before;
        self.go(at + length, false);
        length
    }

    /// Changes what is selected, else the name up to its extension, and selects it.
    pub(super) fn change(&mut self, change: impl Fn(&str) -> String) {
        let mut part = self.selection();
        if part.is_empty() {
            part = 0..self.stem_end();
        }
        let old: String = self
            .text
            .get(part.clone())
            .unwrap_or_default()
            .iter()
            .collect();
        let new: Vec<char> = change(&old).chars().collect();
        let (from, length) = (part.start, new.len());
        self.text.splice(part, new);
        self.select(from, from + length);
    }

    pub(super) fn replace(&mut self, find: &str, with: &str) {
        self.text = self.text().replace(find, with).chars().collect();
        self.go(self.stem_end(), false);
    }

    fn word_before(&self) -> usize {
        let before = self.text.get(..self.caret).unwrap_or_default();
        let mut before = before.iter().rev().peekable();
        let mut to = self.caret;
        while before.next_if(|char| !char.is_alphanumeric()).is_some() {
            to -= 1;
        }
        while before.next_if(|char| char.is_alphanumeric()).is_some() {
            to -= 1;
        }
        to
    }

    fn word_after(&self) -> usize {
        let after = self.text.get(self.caret..).unwrap_or_default();
        let mut after = after.iter().peekable();
        let mut to = self.caret;
        while after.next_if(|char| !char.is_alphanumeric()).is_some() {
            to += 1;
        }
        while after.next_if(|char| char.is_alphanumeric()).is_some() {
            to += 1;
        }
        to
    }
}
