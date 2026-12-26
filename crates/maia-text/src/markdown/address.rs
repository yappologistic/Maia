//! Where the links and pictures of a document lead.

use std::path::{Component, Path, PathBuf};

use maia_base::names;
use maia_base::uri::unescape;

/// Where a link leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    /// An address that another program opens.
    Web(String),
    /// A place in the same document. See [`Page::place_of`](super::Page::place_of).
    Anchor(String),
    /// A file or folder that is there.
    Path {
        /// Which.
        path: PathBuf,
        /// It is a folder.
        is_folder: bool,
    },
}

impl Destination {
    /// Where an address leads that is written in a document of this folder. `None` when there is
    /// nothing, or something that no link of a document may start. For a worker: it looks on the
    /// disk.
    pub fn of(address: &str, folder: &Path) -> Option<Self> {
        if let Some(name) = address.strip_prefix('#') {
            let name = String::from_utf8_lossy(&unescape(name)).to_lowercase();
            return Some(Self::Anchor(
                name.trim_start_matches("user-content-").to_owned(),
            ));
        }
        if let Some(scheme) = scheme(address) {
            let is_known = ["http", "https", "mailto"]
                .iter()
                .any(|it| it.eq_ignore_ascii_case(scheme));
            return is_known.then(|| Self::Web(address.to_owned()));
        }
        let path = local(address, folder)?;
        let is_folder = path.metadata().ok()?.is_dir();
        Some(Self::Path { path, is_folder })
    }
}

/// What stands before the colon of an address, if that is a scheme.
fn scheme(address: &str) -> Option<&str> {
    let (scheme, _) = address.split_once(':')?;
    let is_one = scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte));
    is_one.then_some(scheme)
}

/// The path that an address without a scheme names, whether something is there or not.
pub(super) fn local(address: &str, folder: &Path) -> Option<PathBuf> {
    if scheme(address).is_some() || address.starts_with("//") {
        return None;
    }
    let path = address
        .split(['#', '?'])
        .next()
        .filter(|path| !path.is_empty())?;
    let path = PathBuf::from(names::from_bytes(unescape(path)));
    // Only asking for a file of another computer tells that one who the person is, so a document
    // names no other computer and no other disk.
    let is_here = !matches!(path.components().next(), Some(Component::Prefix(_)));
    is_here.then(|| folder.join(path))
}

/// The name by which links lead to a heading.
pub(super) fn heading_name(text: &str) -> String {
    let kept = text.trim().chars().filter_map(|letter| match letter {
        ' ' => Some('-'),
        '-' | '_' => Some(letter),
        _ => letter.is_alphanumeric().then_some(letter),
    });
    kept.flat_map(char::to_lowercase).collect()
}
