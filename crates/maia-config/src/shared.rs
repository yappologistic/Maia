//! A file that several windows write. Each takes in what the others changed, so that none undoes
//! the work of another.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::files::{self, Loaded, Stamp, turn};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::{foreign, read};

/// What is written to a file of its own that every window reads and writes.
pub trait Shared: Clone + PartialEq + Serialize + DeserializeOwned {
    /// The name of the file.
    const FILE: &str;

    /// What a new person starts with.
    fn fresh() -> Self;

    /// The same with what does not add up put right: people edit the file too.
    #[must_use]
    fn sound(self) -> Self;

    /// The same without what cannot be written.
    #[must_use]
    fn writable(self) -> Self {
        self
    }

    /// The last word on what [`merged`] made value by value of what `mine` and `theirs` have, for
    /// values that belong together.
    #[must_use]
    fn of_both(self, _base: &Self, _mine: &Self, _theirs: &Self) -> Self {
        self
    }
}

/// What a window last knew the file to say.
#[derive(Clone, Debug, PartialEq)]
pub struct Known<T> {
    /// What it said.
    pub value: T,
    stamp: Stamp,
    /// The copy of what was in it, when that made no sense.
    pub aside: Option<PathBuf>,
}

impl<T: Shared> Known<T> {
    /// Reads the file in `folder` when a window opens.
    pub fn load(folder: &Path) -> Self {
        let fresh = Self {
            value: T::fresh().sound(),
            stamp: Stamp::default(),
            aside: None,
        };
        fresh.newer(folder).unwrap_or(fresh)
    }

    /// What it says now; `None` when nobody has written it since.
    pub fn newer(&self, folder: &Path) -> Option<Self> {
        let path = folder.join(T::FILE);
        // Taken first: what is written while it is read counts as new later.
        let stamp = Stamp::of(&path);
        if stamp == self.stamp {
            return None;
        }
        // One that is gone or makes no sense says nothing of what anybody wanted.
        let mut aside = None;
        let (value, stamp) = match read::whole(&path) {
            Loaded::Read(value) => (T::sound(value), stamp),
            Loaded::Damaged(copy, _) => {
                aside = copy.ok();
                (self.value.clone(), stamp)
            }
            // One that cannot be read now may be later, and is new then: it is not written over
            // with what somebody made who has not seen it.
            Loaded::Missing => (self.value.clone(), Stamp::default()),
        };
        Some(Self {
            value,
            stamp,
            aside,
        })
    }

    /// Writes what `mine` has that this has not, on top of what others wrote meanwhile. `last`
    /// has the last word on the whole. Returns what the file says then.
    pub fn write(&self, folder: &Path, mine: &T, last: impl FnOnce(T) -> T) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let _turn = turn(folder);
        let path = folder.join(T::FILE);
        let now = self.newer(folder);
        let there = now.as_ref().unwrap_or(self);
        let all = match &now {
            Some(now) => merged(&self.value, mine, &now.value),
            None => mine.clone(),
        };
        let value = last(all).writable();
        if value == there.value && there.stamp.is_some() {
            return Ok(there.clone());
        }
        let raw = files::read_start(&path, read::LARGEST);
        match raw.and_then(|raw| foreign::beside(&raw, &there.value, &value)) {
            Some(all) => files::save_json(&path, &all)?,
            None => files::save_json(&path, &value)?,
        }
        let stamp = Stamp::of(&path);
        Ok(Self {
            value,
            stamp,
            aside: None,
        })
    }
}

/// What two made of `base` each on their own, together. Where both changed the same thing it is
/// as in `mine`.
pub fn merged<T: Shared>(base: &T, mine: &T, theirs: &T) -> T {
    if mine == base {
        return theirs.clone();
    }
    if theirs == base {
        return mine.clone();
    }
    let fields = |of: &T| match serde_json::to_value(of.clone().writable()) {
        Ok(Value::Object(fields)) => Some(fields),
        _ => None,
    };
    let (Some(was), Some(ours), Some(others)) = (fields(base), fields(mine), fields(theirs)) else {
        return mine.clone();
    };
    let all = by_name(&was, &ours, &others, field);
    serde_json::from_value::<T>(Value::Object(all)).map_or_else(
        |_| mine.clone(),
        |all| all.sound().of_both(base, mine, theirs),
    )
}

/// Merges two of the same name that both differ from what was there.
type Both = fn(&Value, &Value, &Value) -> Value;

fn by_name(
    base: &Map<String, Value>,
    mine: &Map<String, Value>,
    theirs: &Map<String, Value>,
    both: Both,
) -> Map<String, Value> {
    let names = mine
        .keys()
        .chain(theirs.keys().filter(|name| !mine.contains_key(*name)));
    let mut all = Map::new();
    for name in names {
        let (was, own, other) = (base.get(name), mine.get(name), theirs.get(name));
        let value = if own == was {
            other.cloned()
        } else if other == was {
            own.cloned()
        } else if let (Some(own), Some(other)) = (own, other) {
            Some(both(was.unwrap_or(&Value::Null), own, other))
        } else {
            // Removed by one and changed by the other: the change is what somebody wants.
            own.or(other).cloned()
        };
        all.extend(value.map(|value| (name.clone(), value)));
    }
    all
}

fn field(base: &Value, mine: &Value, theirs: &Value) -> Value {
    match (base, mine, theirs) {
        (Value::Array(base), Value::Array(mine), Value::Array(theirs)) => {
            Value::Array(lists(base, mine, theirs))
        }
        // What an entry holds belongs together, a layout's panels to its tabs.
        (Value::Object(base), Value::Object(mine), Value::Object(theirs)) => {
            Value::Object(by_name(base, mine, theirs, |_, mine, _| mine.clone()))
        }
        _ => mine.clone(),
    }
}

/// `mine` without what they took out, and with what they put in, each after what it follows there.
fn lists(base: &[Value], mine: &[Value], theirs: &[Value]) -> Vec<Value> {
    let is_out = |one: &&Value| base.contains(one) && !theirs.contains(one);
    let mut all: Vec<Value> = mine.iter().filter(|one| !is_out(one)).cloned().collect();
    let mut after = 0;
    for one in theirs {
        if let Some(at) = all.iter().position(|known| known == one) {
            after = at + 1;
        } else if !base.contains(one) {
            all.insert(after, one.clone());
            after += 1;
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{NewTabShows, Startup};
    use crate::{Saved, Settings};
    use std::path::PathBuf;

    fn paths(of: &[&str]) -> Vec<PathBuf> {
        of.iter().map(PathBuf::from).collect()
    }

    /// A folder of its own for the test called `name`.
    fn empty(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("maia-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn marks(of: &[&str]) -> Saved {
        Saved {
            bookmarks: paths(of),
            ..Saved::fresh()
        }
    }

    #[test]
    fn two_lists_become_one_and_nothing_comes_back() {
        let both = |base: &[&str], mine: &[&str], theirs: &[&str]| {
            merged(&marks(base), &marks(mine), &marks(theirs)).bookmarks
        };
        let base = ["/a", "/b", "/c"];
        // One was added at each side, and each took one out.
        assert_eq!(
            both(&base, &["/a", "/c", "/m"], &["/a", "/t", "/b"]),
            paths(&["/a", "/t", "/m"])
        );
        assert_eq!(
            both(&base, &["/c", "/b", "/a"], &["/n", "/a", "/b", "/c"]),
            paths(&["/n", "/c", "/b", "/a"]),
            "the order that was changed is kept"
        );
        assert_eq!(both(&base, &base, &["/b"]), paths(&["/b"]));
        assert_eq!(both(&base, &[], &base), paths(&[]));
    }

    #[test]
    fn what_goes_by_a_name_is_taken_one_by_one() {
        let base = Saved {
            marks: [("a".into(), "/a".into()), ("b".into(), "/b".into())].into(),
            ..Saved::fresh()
        };
        let (mut mine, mut theirs) = (base.clone(), base.clone());
        mine.marks.insert("a".into(), "/mine".into());
        mine.marks.remove("b");
        theirs.marks.insert("a".into(), "/theirs".into());
        theirs.marks.insert("c".into(), "/c".into());
        theirs.seen_version = "9".into();
        let all = merged(&base, &mine, &theirs);
        assert_eq!(
            all.marks,
            [("a".into(), "/mine".into()), ("c".into(), "/c".into())].into()
        );
        assert_eq!(all.seen_version, "9");
    }

    #[test]
    fn windows_that_write_do_not_undo_each_other() {
        let folder = &empty("windows");
        let keep = |all: Saved| all;
        let first = Known::<Saved>::load(folder);
        let second = first.clone();
        assert_eq!(first.newer(folder), None);
        let first = first.write(folder, &marks(&["/a"]), keep).unwrap();
        let second = second.write(folder, &marks(&["/b"]), keep).unwrap();
        assert_eq!(second.value.bookmarks, paths(&["/a", "/b"]));
        let newer = first.newer(folder).unwrap();
        assert_eq!(newer, second);
        // Nothing new is not written: the file stays the one it is.
        let again = second.write(folder, &second.value.clone(), keep).unwrap();
        assert_eq!(again, second);
        assert_eq!(Known::<Saved>::load(folder), second);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_that_nobody_could_read_yet_stays_new() {
        let folder = &empty("unread");
        let file = folder.join(Settings::FILE);
        // Something is there, and what it says cannot be told.
        fs::create_dir(&file).unwrap();
        let known = Known::<Settings>::load(folder);
        assert!(
            !known.stamp.is_some(),
            "it counts as new once it can be read"
        );
        assert!(!known.value.show_hidden);
        fs::remove_dir(&file).unwrap();
        let mut theirs = Settings::default();
        theirs.show_hidden = true;
        files::save_json(&file, &theirs.writable()).unwrap();
        let mut mine = known.value.clone();
        mine.show_ext = !mine.show_ext;
        let written = known.write(folder, &mine, |all| all).unwrap().value;
        assert!(written.show_hidden, "what was there is still said");
        assert_eq!(written.show_ext, mine.show_ext);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_folder_that_is_no_text_does_not_keep_the_settings_from_being_written() {
        let folder = &empty("strange");
        let strange = maia_base::names::from_bytes(b"/\xed\xa0\x80".to_vec());
        let mut mine = Settings::default();
        mine.new_tab = NewTabShows::Custom(strange.clone().into());
        mine.startup = Startup::Custom(strange.into());
        mine.show_hidden = true;
        let known = Known::<Settings>::load(folder);
        known.write(folder, &mine, |all| all).unwrap();
        assert!(Settings::load(folder).show_hidden);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_that_makes_no_sense_changes_nothing() {
        let folder = &empty("nonsense");
        let mut mine = Settings::default();
        mine.show_hidden = true;
        let known = Known::<Settings>::load(folder);
        let known = known.write(folder, &mine, |all| all).unwrap();
        let file = folder.join(Settings::FILE);
        fs::write(&file, "{ half").unwrap();
        assert!(known.newer(folder).unwrap().value.show_hidden);
        fs::remove_file(&file).unwrap();
        let gone = known.newer(folder).unwrap();
        assert!(gone.value.show_hidden);
        // Written again though nothing changed: it has to be there.
        gone.write(folder, &gone.value, |all| all).unwrap();
        assert!(file.exists());
        // One that is edited by hand is taken as it is meant.
        fs::write(&file, r#"{"version":2,"font_size":999,"show_ext":"what"}"#).unwrap();
        let edited = known.newer(folder).unwrap().value;
        assert!(!edited.show_hidden && edited.font_size < 100.0);
        fs::remove_dir_all(folder).unwrap();
    }
}
