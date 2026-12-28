//! Taking the first place in a person's lists of default programs, and giving it back.
//!
//! Nobody tells Maia that its package was removed. So what was there before stays in the lists, in
//! the second place: programs take the first one that is installed.

use std::fs;
use std::io;
use std::path::PathBuf;

use maia_base::files::write_whole;
use serde::{Deserialize, Serialize};

use super::defaults::{DEFAULTS, change, changing, read, value};
use crate::place::{Folders, Session};
use crate::sys::linux::keyfile;

/// The list that is read after all others of the person. `xdg-mime` before 1.2 looks at no more
/// than the first program of a list, and goes on to the next list when that is not installed.
const SPARE: &str = "applications/mimeapps.list";

/// What a list said of a type before a program was put first in it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Said {
    /// The name of the list.
    list: String,
    /// It was not there at all.
    missing: bool,
    /// The programs, as they were written; `None` when it did not name the type.
    value: Option<String>,
    /// The program that was put first in it.
    first: String,
}

impl Said {
    /// Whether the list still has first what was put there. If not, somebody chose since. In the
    /// spare one that is all there is, so what is behind it is somebody's too.
    fn holds(&self, folders: &Folders, mime: &str) -> bool {
        let now = value(&place(folders, &self.list), mime).unwrap_or_default();
        let now = keyfile::list(&now);
        now.first() == Some(&self.first) && (self.list != SPARE || now.len() == 1)
    }

    /// Takes over what the person made of the programs behind `id` since. A list that names only
    /// `id` says nothing about them.
    fn follow(&mut self, folders: &Folders, (id, mime): (&str, &str)) {
        let now = value(&place(folders, &self.list), mime);
        if self.first == id
            && let Some(rest) = now.and_then(|now| without(&now, id))
        {
            self.value = Some(rest);
        }
    }
}

/// When a program is put first in the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum When {
    /// The person wants it now.
    Chosen,
    /// It was chosen earlier. A list where another one is first by now is the person's.
    Since,
}

/// Which lists have the program `id` first for `mime` from now on, and what each says besides.
/// `opened` is the program that opened such files before, and `earlier` what this said when it was
/// put first the last time.
pub(crate) fn plan(
    folders: &Folders,
    session: &Session,
    (id, mime): (&str, &str),
    opened: Option<&str>,
    earlier: Vec<Said>,
    when: When,
) -> Vec<Said> {
    let is_new = when == When::Chosen || earlier.is_empty();
    let mut plan = earlier;
    plan.retain(|said| said.holds(folders, mime));
    for said in &mut plan {
        said.follow(folders, (id, mime));
    }
    let mut add = |list: String, value: Option<String>, first: &str| {
        if !plan.iter().any(|said| said.list == list) {
            plan.push(Said {
                missing: fs::symlink_metadata(place(folders, &list)).is_err(),
                list,
                value,
                first: first.to_owned(),
            });
        }
    };
    for (list, now) in changing(folders, session, mime) {
        if when == When::Since && first(folders, &list, mime).as_deref() != Some(id) {
            continue;
        }
        // Maia 0.8.0 and older left no other program in it.
        let now = now.and_then(|now| {
            let old = || opened.map(|opened| format!("{opened};"));
            without(&now, id).or_else(old)
        });
        add(list, now, id);
    }
    if let Some(opened) = opened
        && is_new
        && value(&place(folders, SPARE), mime).is_none()
        && !is_spare_read_earlier(folders)
    {
        add(SPARE.to_owned(), None, opened);
    }
    plan
}

/// Puts the program `id` first for `mime`, as `plan` has it.
pub(crate) fn put_first(
    folders: &Folders,
    (id, mime): (&str, &str),
    plan: &[Said],
) -> io::Result<()> {
    // The spare one first: from there on something is said wherever this ends.
    for said in plan.iter().rev() {
        let mut new = format!("{};", said.first);
        if said.first == id {
            new.extend(said.value.as_deref());
        }
        change(&place(folders, &said.list), &said.first, &new, mime)?;
    }
    Ok(())
}

/// Takes the program `id` from where it was put first for `mime`. Each list says again what it did
/// `before`, with what the person changed behind `id` since, or names `other` where that is not known
/// or `is_there` knows none of it. One that names something else by now was changed since, and is
/// left alone.
pub(crate) fn give_back(
    folders: &Folders,
    session: &Session,
    (id, mime): (&str, &str),
    mut before: Vec<Said>,
    other: Option<&str>,
    is_there: impl Fn(&str) -> bool,
) -> io::Result<()> {
    for (list, now) in changing(folders, session, mime) {
        if !before.iter().any(|said| said.list == list) {
            before.push(Said {
                list,
                missing: false,
                value: Some(now.and_then(|now| without(&now, id)).unwrap_or_default()),
                first: id.to_owned(),
            });
        }
    }
    for mut said in before {
        if !said.holds(folders, mime) {
            continue;
        }
        said.follow(folders, (id, mime));
        let back = said.value.and_then(|value| {
            let known = keyfile::list(&value).iter().any(|id| is_there(id));
            let other = || other.map(|other| format!("{other};"));
            known.then_some(value).or_else(other)
        });
        let path = fs::canonicalize(place(folders, &said.list))?;
        let now = read(&path).ok_or(io::ErrorKind::InvalidData)?;
        let new = keyfile::set(&now, DEFAULTS, mime, back.as_deref());
        if said.missing && new.trim() == format!("[{DEFAULTS}]") {
            fs::remove_file(&path)?;
        } else {
            write_whole(&path, new.as_bytes())?;
        }
    }
    Ok(())
}

/// Whether another list of the person, of whichever desktop, is a link to the spare one: what is
/// written there would then come before `id`. A link that leads nowhere may lead to it, once it is
/// there.
fn is_spare_read_earlier(folders: &Folders) -> bool {
    let spare = fs::canonicalize(place(folders, SPARE)).ok();
    let lists = fs::read_dir(&folders.config).into_iter().flatten();
    let mut lists = lists.flatten().filter(|list| {
        let name = list.file_name();
        name.as_encoded_bytes().ends_with(b"mimeapps.list")
    });
    lists.any(|list| fs::canonicalize(list.path()).map_or(true, |list| Some(list) == spare))
}

fn place(folders: &Folders, list: &str) -> PathBuf {
    if list == SPARE {
        folders.data.join(list)
    } else {
        folders.config.join(list)
    }
}

fn first(folders: &Folders, list: &str, mime: &str) -> Option<String> {
    let value = value(&place(folders, list), mime)?;
    keyfile::list(&value).into_iter().next()
}

/// `value` without the program `id` when that comes first. `None` when nothing is left.
fn without(value: &str, id: &str) -> Option<String> {
    let (first, rest) = value.split_once(';').unwrap_or((value, ""));
    let rest = if first.trim() == id { rest } else { value };
    (!keyfile::list(rest).is_empty()).then(|| rest.to_owned())
}
