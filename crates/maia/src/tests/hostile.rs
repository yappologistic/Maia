//! Files of Maia's own that came to harm: cut short, half written over, edited by hand. Whatever
//! is in them, the window opens, and what a person had is not lost.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use maia_config::shared::{self, Shared};
use maia_config::{Keymap, Known, Saved, Session, Settings};
use maia_testkit::{Dice, TempFolder, cases};
use serde_json::{Map, Value};

use super::Stage;

const SETTINGS: &str = r#"{"version":3,"thumbnails":"LocalDisks","show_hidden":true,"font_size":13.5,
"source_views":{"markdown":true,"data":false},"date_format":"%d.%m.%Y","new_tab":{"Custom":"/tmp"},
"asset_cache_mb":512,"spacing":1.25,"hotkeys":{"new_folder":["ctrl+shift+n"],"trash":["ctrl+k t"]},
"custom_actions":[{"name":"Say","command":"echo %f","extensions":"txt"}],"later":{"a":[1,2]}}"#;

const SAVED: &str = r#"{"bookmarks":["/tmp","/usr"],"recents":["/etc/hosts"],"tags":["red","new"],
"marks":{"a":"/tmp","b":"/usr/lib"},"visits":{"/tmp":{"n":3,"at":1700000000}},"later":7,
"views":{"/tmp":{"scope":"Folder","view":{}}},"aliases":{"new_folder":"nf"},"pinned_ctx":["cut"],
"smart":[{"id":1,"name":"Big","root":"/tmp","query":"size>1m"},{"id":2,"name":"b","root":"/"}],
"layouts":{"two":{"tree":{"Leaf":0},"active":0,"panels":[{"active":0,"tabs":[{"path":"/tmp"}]}]}}}"#;

const SESSION: &str = r#"{"layout":{"tree":{"Split":{"vertical":true,"ratio":0.5,"a":{"Leaf":0},
"b":{"Leaf":1}}},"active":1,"window_size":[1000.0,700.0],"window_position":[0.0,1.0],
"window_scale":1.5,"panels":[{"active":0,"tabs":[{"path":"/tmp"}]},
{"active":1,"tabs":[{"path":"/tmp","flatten":true},{"path":"/","smart":1,"pinned":true}]}]},
"sidebar_width":200.0,"terminal_height":100.0,"page_share":0.5,"page_fills":true}"#;

/// What stands in the place of a value of the file.
const VALUES: [&str; 16] = [
    "null",
    "true",
    "-1",
    "0",
    "1e308",
    "-1e-300",
    "18446744073709551615",
    "9223372036854775807",
    "\"\"",
    "\"\\u0000\"",
    "[]",
    "{}",
    "[[],[]]",
    "{\"\":{}}",
    "\"List\"",
    "[null]",
];

/// Puts something else where one of the values is.
fn mixed_up(dice: &mut Dice, value: &mut Value) {
    let count = match value {
        Value::Object(fields) => fields.len(),
        Value::Array(entries) => entries.len(),
        _ => 0,
    };
    if count == 0 || dice.once_in(5) {
        *value = serde_json::from_str(dice.one_of(&VALUES)).unwrap();
        return;
    }
    let at = dice.below(count);
    let inner = match value {
        Value::Object(fields) => fields.values_mut().nth(at),
        Value::Array(entries) => entries.get_mut(at),
        _ => None,
    };
    mixed_up(dice, inner.unwrap());
}

/// `sample`, or what some of the values `usual` has are, with one or two of them wrong or some of
/// the bytes.
fn harmed(dice: &mut Dice, sample: &str, usual: &Value) -> Vec<u8> {
    let mut all: Value = serde_json::from_str(sample).unwrap();
    if let (Value::Object(all), Value::Object(usual)) = (&mut all, usual) {
        for (name, value) in usual {
            if !all.contains_key(name) && dice.once_in(2) {
                all.insert(name.clone(), value.clone());
            }
        }
    }
    if dice.once_in(3) {
        return dice.damaged(&serde_json::to_vec(&all).unwrap());
    }
    for _ in 0..=dice.below(3) {
        mixed_up(dice, &mut all);
    }
    serde_json::to_vec(&all).unwrap()
}

/// Whether `file` or its copy still says all that `raw` did, when it is written to with one value
/// changed.
fn keeps_what_was_there<T: Shared + std::fmt::Debug>(
    folder: &Path,
    raw: &[u8],
    changed: impl Fn(&mut T),
) {
    let file = folder.join(T::FILE);
    let copy = folder.join(format!("{}.bak", T::FILE));
    _ = fs::remove_file(&copy);
    fs::write(&file, raw).unwrap();
    let known = Known::<T>::load(folder);
    // What was made sound is sound: the next window makes the same of it.
    assert_eq!(known.value.clone().sound(), known.value);
    let mut mine = known.value.clone();
    changed(&mut mine);
    let there = known.write(folder, &mine, |all| all).unwrap();
    assert_eq!(there.value, mine.writable());
    if fs::read(&copy).is_ok_and(|copy| copy == raw) {
        return;
    }
    // It was read, so it is JSON: a list says nothing, and the names of anything else are there
    // still.
    let Ok(before) = serde_json::from_slice::<Map<String, Value>>(raw) else {
        return;
    };
    let after: Map<String, Value> = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    for name in before.keys() {
        assert!(after.contains_key(name), "{name} is gone");
    }
}

#[test]
fn what_a_person_had_outlives_a_file_that_came_to_harm() {
    let folder = TempFolder::new();
    let usual = serde_json::to_value(Settings::default()).unwrap();
    let fresh = serde_json::to_value(Saved::fresh()).unwrap();
    cases(150, |dice| {
        let raw = harmed(dice, SETTINGS, &usual);
        keeps_what_was_there::<Settings>(folder.path(), &raw, |mine| {
            mine.show_hidden = !mine.show_hidden;
        });
        let raw = harmed(dice, SAVED, &fresh);
        keeps_what_was_there::<Saved>(folder.path(), &raw, |mine| {
            mine.bookmarks.push(folder.path().to_owned());
        });
        let raw = harmed(dice, SESSION, &Value::Null);
        fs::write(folder.path().join(Session::FILE), raw).unwrap();
        let session = Session::load(folder.path());
        assert!(session.layout.is_none_or(|layout| layout.is_whole()));
    });
}

#[test]
fn a_window_opens_whatever_its_files_say() {
    let usual = serde_json::to_value(Settings::default()).unwrap();
    let fresh = serde_json::to_value(Saved::fresh()).unwrap();
    cases(12, |dice| {
        let files = [
            ("config", Settings::FILE, harmed(dice, SETTINGS, &usual)),
            ("data", Saved::FILE, harmed(dice, SAVED, &fresh)),
            ("state", Session::FILE, harmed(dice, SESSION, &Value::Null)),
        ];
        let mut stage = Stage::prepared((900.0, 600.0), &["a.txt", "b/"], |around| {
            for (folder, name, raw) in &files {
                fs::write(around.join(folder).join(name), raw).unwrap();
            }
        });
        for command in [
            maia_config::Command::Options,
            maia_config::Command::Palette,
            maia_config::Command::SplitRight,
        ] {
            stage.run(command);
        }
    });
}

#[test]
fn keys_that_are_written_are_the_ones_that_are_read() {
    const PARTS: [&str; 14] = [
        "ctrl", "shift", "alt", "super", "cmd", "+", " ", "a", "f1", "enter", "é", "", "plus",
        "f99",
    ];
    cases(400, |dice| {
        let text: String = (0..dice.below(8)).map(|_| *dice.one_of(&PARTS)).collect();
        if let Some(binding) = maia_config::keys::parse(&text) {
            let written = maia_config::keys::write(&binding);
            assert_eq!(
                maia_config::keys::parse(&written),
                Some(binding),
                "{text:?}"
            );
        }
        let chosen = [("NewFolder".to_owned(), vec![text, dice.text(6)])];
        Keymap::new(&chosen.into_iter().collect());
    });
}

#[test]
fn what_one_window_changed_no_other_undoes() {
    let folder = TempFolder::new();
    cases(120, |dice| {
        _ = fs::remove_file(folder.path().join(Saved::FILE));
        let first = Known::<Saved>::load(folder.path());
        let mut windows = vec![(first.value.clone(), first); 3];
        // What the person wants to be there.
        let mut wanted = BTreeSet::new();
        let mut count = 0;
        for _ in 0..30 {
            let at = dice.below(windows.len());
            let (mine, known) = &mut windows[at];
            match dice.below(4) {
                0 => {
                    count += 1;
                    let path = PathBuf::from(format!("/{count}"));
                    let to = dice.below(mine.bookmarks.len() + 1);
                    mine.bookmarks.insert(to, path.clone());
                    mine.tags.push(count.to_string());
                    wanted.insert(path);
                }
                1 if !mine.bookmarks.is_empty() => {
                    let from = dice.below(mine.bookmarks.len());
                    wanted.remove(&mine.bookmarks.remove(from));
                }
                2 => {
                    *known = known.write(folder.path(), mine, |all| all).unwrap();
                    mine.clone_from(&known.value);
                }
                _ => {
                    if let Some(newer) = known.newer(folder.path()) {
                        *mine = shared::merged(&known.value, mine, &newer.value);
                        *known = newer;
                    }
                }
            }
        }
        for (mine, known) in &mut windows {
            *known = known.write(folder.path(), mine, |all| all).unwrap();
        }
        let left = Saved::load(folder.path());
        let start = Saved::fresh().bookmarks;
        let marks = left.bookmarks.iter().filter(|path| !start.contains(path));
        assert_eq!(marks.cloned().collect::<BTreeSet<_>>(), wanted);
        assert_eq!(left.tags.len(), count, "every tag is there once");
    });
}
