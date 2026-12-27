//! What an application asks for and what it gets.

use std::ffi::OsString;
use std::path::PathBuf;

/// What the dialog is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// To open files or a folder.
    #[default]
    Open,
    /// To save one file.
    Save,
    /// To save several files, under names the application gives, in one folder.
    SaveFiles,
}

/// One rule of a filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// A pattern for names, which tells upper from lower case.
    Glob(String),
    /// A MIME type, or a family of them (`image/*`).
    Type(String),
    /// A kind that Maia does not know. It is given back as it came.
    Other(u32, String),
}

impl Rule {
    pub(crate) fn new(kind: u32, text: String) -> Self {
        match kind {
            0 => Self::Glob(text),
            1 => Self::Type(text),
            _ => Self::Other(kind, text),
        }
    }

    pub(crate) fn parts(&self) -> (u32, &str) {
        match self {
            Self::Glob(text) => (0, text),
            Self::Type(text) => (1, text),
            Self::Other(kind, text) => (*kind, text),
        }
    }
}

/// A filter the application offers. A file that fits one of the rules fits the filter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[expect(missing_docs, reason = "they say it themselves")]
pub struct Filter {
    pub name: String,
    pub rules: Vec<Rule>,
}

/// One of the application's own questions, such as an encoding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// What the application calls it.
    pub id: String,
    /// What the person reads.
    pub label: String,
    /// Id and label of each option. None for a yes or no, `true` or `false`.
    pub options: Vec<(String, String)>,
    /// The id of the option to begin with; may be empty.
    pub chosen: String,
}

/// What an application asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    /// What the dialog is for.
    pub mode: Mode,
    /// The title it should have; may be empty.
    pub title: String,
    /// The application, as the portal knows it; may be empty.
    pub application: String,
    /// The window it belongs to: `x11:<hexadecimal id>`, `wayland:<handle>` or empty.
    pub parent: String,
    /// What the accept button should say; may be empty.
    pub accept_label: String,
    /// Several may be picked.
    pub multiple: bool,
    /// Folders are picked, not files.
    pub directory: bool,
    /// What the list can be narrowed to.
    pub filters: Vec<Filter>,
    /// The place in `filters` of the one to begin with.
    pub current_filter: Option<usize>,
    /// The application's own questions.
    pub choices: Vec<Choice>,
    /// The name to suggest for saving.
    pub current_name: String,
    /// The folder to begin in.
    pub current_folder: Option<PathBuf>,
    /// The file that is saved again.
    pub current_file: Option<PathBuf>,
    /// The names to save under with [`Mode::SaveFiles`].
    pub files: Vec<OsString>,
}

/// How a dialog ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Something was picked.
    Picked,
    /// The person said no.
    Cancelled,
    /// Some other way: it was closed from outside, or crashed.
    Ended,
}

/// What the application gets back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// How it ended.
    pub ending: Ending,
    /// The files or folders, as `file://` addresses.
    pub addresses: Vec<String>,
    /// The id of each question and of the option chosen.
    pub choices: Vec<(String, String)>,
    /// The place of the filter in use at the end.
    pub filter: Option<usize>,
}

impl Answer {
    /// Nothing picked, the ending being `ending`.
    pub fn nothing(ending: Ending) -> Self {
        Self {
            ending,
            addresses: Vec::new(),
            choices: Vec::new(),
            filter: None,
        }
    }
}
