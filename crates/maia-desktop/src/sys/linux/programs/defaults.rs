use std::fs;
use std::io;
use std::path::Path;

use maia_base::files::{read_start, write_whole};

use crate::place::{Folders, Session};
use crate::sys::linux::keyfile;

const DEFAULTS: &str = "Default Applications";
const REMOVED: &str = "Removed Associations";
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
    let own = session
        .desktops
        .iter()
        .map(|desktop| format!("{}-mimeapps.list", desktop.to_lowercase()));
    own.chain(["mimeapps.list".to_owned()]).find_map(|name| {
        let text = read(&folders.config.join(name))?;
        let ids = keyfile::list(keyfile::get(&text, DEFAULTS, mime)?);
        ids.into_iter().next()
    })
}
