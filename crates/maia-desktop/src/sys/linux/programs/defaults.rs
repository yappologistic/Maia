use std::fs;
use std::io;
use std::path::Path;

use maia_base::files::{read_start, write_whole};
use serde::{Deserialize, Serialize};

use crate::place::{Folders, Session};
use crate::sys::linux::keyfile;

const DEFAULTS: &str = "Default Applications";
const REMOVED: &str = "Removed Associations";
const LONGEST: u64 = 8 << 20;

/// What one of the person's lists said of a type before another application was made its default.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Said {
    /// The name of the list.
    list: String,
    /// It was not there at all.
    missing: bool,
    /// The applications as they were written; `None` when it did not name the type.
    pub(crate) value: Option<String>,
}

/// What the lists that [`set_default`] writes to say of `mime` now.
pub(crate) fn said(folders: &Folders, session: &Session, mime: &str) -> Vec<Said> {
    let said = |list: String| {
        let path = folders.config.join(&list);
        Said {
            missing: fs::symlink_metadata(&path).is_err(),
            value: value(&path, mime),
            list,
        }
    };
    lists(session).map(said).collect()
}

/// Takes the application `id` from where it was made the default for `mime`. Each list says again
/// what it did `before`, or names `other` where that is not known. One that names another
/// application by now was changed since, and is left alone.
pub(crate) fn give_back(
    folders: &Folders,
    session: &Session,
    (id, mime): (&str, &str),
    before: &[Said],
    other: Option<&str>,
) -> io::Result<()> {
    // Another desktop may have been running when it was made the default.
    let mut all: Vec<String> = lists(session).collect();
    all.extend(before.iter().map(|said| said.list.clone()));
    for list in all {
        let path = folders.config.join(&list);
        let first = |value: String| keyfile::list(&value).into_iter().next();
        if value(&path, mime).and_then(first).as_deref() != Some(id) {
            continue;
        }
        let known = before.iter().find(|said| said.list == list);
        let back = match known {
            Some(said) => said.value.clone(),
            None => other.map(|other| format!("{other};")),
        };
        let path = fs::canonicalize(&path)?;
        let now = read(&path).ok_or(io::ErrorKind::InvalidData)?;
        let new = keyfile::set(&now, DEFAULTS, mime, back.as_deref());
        let is_empty = new.trim() == format!("[{DEFAULTS}]");
        if is_empty && known.is_some_and(|said| said.missing) {
            fs::remove_file(&path)?;
        } else {
            write_whole(&path, new.as_bytes())?;
        }
    }
    Ok(())
}

/// The names of the person's own lists, most important first: a desktop's before the common one.
fn lists(session: &Session) -> impl Iterator<Item = String> {
    let own = session
        .desktops
        .iter()
        .map(|desktop| format!("{}-mimeapps.list", desktop.to_lowercase()));
    own.chain(["mimeapps.list".to_owned()])
}

/// What `list` names as the defaults for `mime`, as it is written.
fn value(list: &Path, mime: &str) -> Option<String> {
    keyfile::get(&read(list)?, DEFAULTS, mime).map(str::to_owned)
}

/// Makes the application with this id the one that opens files of type `mime`, for this person.
/// Writes the list that every desktop reads, so no tool of a desktop is needed for it.
pub(crate) fn set_default(
    folders: &Folders,
    session: &Session,
    id: &str,
    mime: &str,
) -> io::Result<()> {
    let odd = |c: char| c.is_control() || matches!(c, ';' | '=' | '[' | ']');
    if id.is_empty() || !mime.contains('/') || id.contains(odd) || mime.contains(odd) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // A desktop's own list counts for more than the common one. It is only touched when it
    // says something about the type, which would hide what is written here.
    for desktop in &session.desktops {
        let name = format!("{}-mimeapps.list", desktop.to_lowercase());
        let own = folders.config.join(name);
        let says = read(&own).is_some_and(|text| keyfile::get(&text, DEFAULTS, mime).is_some());
        if says {
            change(&own, id, mime)?;
        }
    }
    change(&folders.config.join("mimeapps.list"), id, mime)
}

fn change(list: &Path, id: &str, mime: &str) -> io::Result<()> {
    // People keep their settings elsewhere and link to them: the link stays one.
    let list = fs::canonicalize(list).unwrap_or_else(|_| list.to_owned());
    let old = match read(&list) {
        Some(text) => text,
        None if list.exists() => return Err(io::ErrorKind::InvalidData.into()),
        None => String::new(),
    };
    let mut new = keyfile::set(&old, DEFAULTS, mime, Some(&format!("{id};")));
    if let Some(removed) = keyfile::get(&old, REMOVED, mime) {
        let mut rest = keyfile::list(removed);
        rest.retain(|other| other != id);
        let rest = (!rest.is_empty()).then(|| rest.join(";") + ";");
        new = keyfile::set(&new, REMOVED, mime, rest.as_deref());
    }
    if new == old {
        return Ok(());
    }
    write_whole(&list, new.as_bytes())
}

fn read(list: &Path) -> Option<String> {
    let bytes = read_start(list, LONGEST)?;
    // One read only in part would lose the rest when it is written back.
    let whole = (bytes.len() as u64) < LONGEST;
    String::from_utf8(bytes).ok().filter(|_| whole)
}

/// The application this person made the default for `mime`, whatever is installed. Reads two
/// small files.
pub(crate) fn current_default(folders: &Folders, session: &Session, mime: &str) -> Option<String> {
    lists(session).find_map(|list| {
        let ids = keyfile::list(&value(&folders.config.join(list), mime)?);
        ids.into_iter().next()
    })
}
