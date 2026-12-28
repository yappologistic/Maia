use std::fs;
use std::io;
use std::path::Path;

use maia_base::files::{read_start, write_whole};

use crate::place::{Folders, Session};
use crate::sys::linux::keyfile;

pub(super) const DEFAULTS: &str = "Default Applications";
const REMOVED: &str = "Removed Associations";
/// The list that every desktop reads.
const COMMON: &str = "mimeapps.list";
const LONGEST: u64 = 8 << 20;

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
    for (list, _) in changing(folders, session, mime) {
        change(&folders.config.join(list), id, &format!("{id};"), mime)?;
    }
    Ok(())
}

/// The names of the lists that have to change for another default, most important first, and what
/// they say now.
pub(super) fn changing(
    folders: &Folders,
    session: &Session,
    mime: &str,
) -> Vec<(String, Option<String>)> {
    // A desktop's own list counts for more than the common one. It is only touched when it
    // says something about the type, which would hide what is written here.
    let all = lists(session).map(|list| {
        let now = value(&folders.config.join(&list), mime);
        (list, now)
    });
    all.filter(|(list, now)| list == COMMON || now.is_some())
        .collect()
}

/// The names of the person's own lists, most important first.
fn lists(session: &Session) -> impl Iterator<Item = String> {
    let own = session.desktops.iter();
    own.map(|desktop| format!("{}-mimeapps.list", desktop.to_lowercase()))
        .chain([COMMON.to_owned()])
}

/// What `list` names as the defaults for `mime`, as it is written.
pub(super) fn value(list: &Path, mime: &str) -> Option<String> {
    keyfile::get(&read(list)?, DEFAULTS, mime).map(str::to_owned)
}

/// Has `list` name the programs `new` for `mime`, and the first of them, `id`, no longer as one
/// that is not to open it.
pub(super) fn change(list: &Path, id: &str, new: &str, mime: &str) -> io::Result<()> {
    // People keep their settings elsewhere and link to them: the link stays one.
    let list = fs::canonicalize(list).unwrap_or_else(|_| list.to_owned());
    let old = match read(&list) {
        Some(text) => text,
        None if list.exists() => return Err(io::ErrorKind::InvalidData.into()),
        None => String::new(),
    };
    let mut new = keyfile::set(&old, DEFAULTS, mime, Some(new));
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

pub(super) fn read(list: &Path) -> Option<String> {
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
