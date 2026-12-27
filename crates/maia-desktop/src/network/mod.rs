//! Shares of other computers, and phones and cameras on a cable, as folders.

pub(crate) mod address;

use std::path::PathBuf;

use crate::secret::Secret;
pub use crate::sys::network::Network;
pub use address::{is_address, label, typed};

/// What a [`Place`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A folder of another computer.
    Share,
    /// A phone, a tablet or a player.
    Phone,
    /// A camera, or a phone that gives only its pictures.
    Camera,
}

/// Something that opens as a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// What it calls itself, "Pixel 7".
    pub name: String,
    /// Its address, by which it is opened and closed. It stays the same while it is there.
    pub address: String,
    /// What it is.
    pub kind: Kind,
    /// Whether it is open.
    pub is_mounted: bool,
    /// The folder it is, once it is open. An open place without one cannot be shown.
    pub folder: Option<PathBuf>,
}

/// Who asks for a share.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Login {
    /// The name there; empty for the usual one.
    pub user: String,
    /// The password; empty when none was typed.
    pub password: Secret,
    /// Without a name.
    pub is_anonymous: bool,
}

/// Something only the person can decide while a share is opened, such as whether a server that
/// was never seen before is the right one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// What it is about, several lines at times.
    pub text: String,
    /// What can be answered.
    pub choices: Vec<String>,
}

/// Asks a [`Question`] and waits for the place of the answer; `None` gives up. It is called on
/// the thread that opens the share.
pub type Ask<'a> = &'a dyn Fn(&Question) -> Option<usize>;

/// A place that was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    /// The folder it is.
    pub folder: PathBuf,
    /// What to do when the folder is empty, though nothing failed: a locked phone says nothing
    /// else.
    pub advice: Option<&'static str>,
}

/// Why a place was not opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The name or the password is wrong or missing. Asking for them may help.
    Login,
    /// The person gave up at a question.
    Cancelled,
    /// Anything else, in words. A program that is missing is named in them.
    Other(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(match self {
            Self::Login => "Wrong user name or password",
            Self::Cancelled => "Cancelled",
            Self::Other(words) => words,
        })
    }
}

impl From<String> for Failure {
    fn from(words: String) -> Self {
        Self::Other(words)
    }
}

impl From<&str> for Failure {
    fn from(words: &str) -> Self {
        Self::Other(words.into())
    }
}
