//! What a file holds that this version does not know, as after going back from a later one. It
//! stays in the file, whatever else is written there.

use serde::Serialize;
use serde_json::{Map, Value};

use crate::read;
use crate::shared::Shared;

/// `chosen` as it is written over a file that says `raw`, of which `was` is what is understood here.
/// What is not understood stays, unless `chosen` has a value of its own in its place. `None` when
/// there is nothing of the kind.
pub(crate) fn beside<T: Shared>(raw: &[u8], was: &T, chosen: &T) -> Option<Value> {
    let raw: Map<String, Value> = serde_json::from_slice(raw).ok()?;
    let (Value::Object(was), Value::Object(now)) = (said(was)?, said(chosen)?) else {
        return None;
    };
    let mut all = fields(raw, &was, now.clone());
    for (name, own) in &now {
        // What was chosen here has to be read again, also when what it lies among cannot be.
        if was.get(name) != Some(own)
            && let Some(value) = all.get_mut(name)
            && !is_read::<T>(name, value, own)
        {
            value.clone_from(own);
        }
    }
    // What an earlier version left there can give a value another meaning.
    if read::said::<T>(&all).sound() != *chosen {
        all.extend(now.clone());
    }
    (all != now).then_some(Value::Object(all))
}

/// `value` as the text of it says, in which numbers are as short as they are written.
fn said<T: Serialize>(value: &T) -> Option<Value> {
    serde_json::from_slice(&serde_json::to_vec(value).ok()?).ok()
}

/// Whether `value` can be read under this name, or at least says `own` with what is not understood
/// in it passed over.
fn is_read<T: Shared>(name: &str, value: &Value, own: &Value) -> bool {
    let alone = Map::from_iter([(name.to_owned(), value.clone())]);
    T::deserialize(&alone).is_ok()
        || said(&read::said::<T>(&alone)).is_some_and(|all| all.get(name) == Some(own))
}

fn over(raw: Value, was: &Value, now: Value) -> Value {
    if now == *was {
        return raw;
    }
    match (raw, was, now) {
        (Value::Object(raw), Value::Object(was), Value::Object(now)) => {
            Value::Object(fields(raw, was, now))
        }
        (Value::Array(raw), Value::Array(was), Value::Array(now)) => {
            Value::Array(entries(raw, was, now))
        }
        (_, _, now) => now,
    }
}

fn fields(
    raw: Map<String, Value>,
    was: &Map<String, Value>,
    mut now: Map<String, Value>,
) -> Map<String, Value> {
    for (name, raw) in raw {
        match (was.get(&name), now.remove(&name)) {
            (Some(was), Some(own)) => now.insert(name, over(raw, was, own)),
            (None, Some(own)) => now.insert(name, own),
            (None, None) => now.insert(name, raw),
            // Taken out here.
            (Some(_), None) => None,
        };
    }
    now
}

/// The entries of `now`, each as it was in the file when nobody changed it, and those after them
/// that were passed over when the file was read.
fn entries(raw: Vec<Value>, was: &[Value], mut now: Vec<Value>) -> Vec<Value> {
    let (mut known, mut unknown) = (was.iter().peekable(), Vec::new());
    for raw in raw {
        if let Some(was) = known.next_if(|was| fits(&raw, was)) {
            if let Some(own) = now.iter_mut().find(|own| *own == was) {
                *own = raw;
            }
        } else if raw.is_object() {
            unknown.push(raw);
        }
    }
    // When not each was found again, nobody can tell which of the others were passed over.
    if known.next().is_none() {
        now.append(&mut unknown);
    }
    now
}

/// Whether `raw` in the file can be what was read as `was`.
fn fits(raw: &Value, was: &Value) -> bool {
    match (raw, was) {
        (Value::Object(raw), Value::Object(was)) => {
            let both = |(name, raw)| was.get(name).is_none_or(|was| fits(raw, was));
            raw.iter().all(both) && raw.keys().any(|name| was.contains_key(name))
        }
        (Value::Array(raw), Value::Array(was)) => {
            raw.len() == was.len() && raw.iter().zip(was).all(|(raw, was)| fits(raw, was))
        }
        _ => raw == was,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saved::SavedView;
    use crate::settings::NewTabShows;
    use crate::{Known, Saved, Settings};
    use maia_base::files;
    use maia_fs::look::{SaveScope, ViewSettings};
    use std::fmt::Debug;
    use std::path::PathBuf;

    /// What is in the file of a `T` that said `text` after `change` was made here.
    fn after<T: Shared + Debug>(name: &str, text: &str, change: impl FnOnce(&mut T)) -> (T, Value) {
        let folder = std::env::temp_dir().join(format!("maia-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(T::FILE);
        std::fs::write(&file, text).unwrap();
        let known = Known::<T>::load(&folder);
        let mut mine = known.value.clone();
        change(&mut mine);
        known.write(&folder, &mine, |all| all).unwrap();
        let written = files::read_start(&file, u64::MAX).unwrap();
        let again = Known::<T>::load(&folder).value;
        assert_eq!(again, mine, "it says what was chosen here");
        std::fs::remove_dir_all(&folder).unwrap();
        (again, serde_json::from_slice(&written).unwrap())
    }

    #[test]
    fn what_a_later_version_wrote_stays_in_the_file() {
        let text = r#"{"version":2,"theme":"Nord","glow":{"by":3},"show_ext":"often","font_size":13.4,
            "custom_actions":[{"name":"Count","command":"wc","shade":1},{"name":[],"command":7}]}"#;
        let (_, all) = after::<Settings>("later", text, |mine| {
            mine.theme = "Dracula".into();
            mine.show_hidden = true;
        });
        assert_eq!(all["theme"], "Dracula");
        assert_eq!(all["glow"]["by"], 3);
        assert_eq!(all["show_ext"], "often");
        assert_eq!(all["show_hidden"], true);
        assert_eq!(all["font_size"], 13.4);
        assert_eq!(all["custom_actions"][0]["shade"], 1);
        assert_eq!(all["custom_actions"][1]["command"], 7);
    }

    #[test]
    fn what_was_changed_here_is_read_again() {
        let text = r#"{"version":2,"show_ext":"often","new_tab":{"Later":1}}"#;
        let (mine, all) = after::<Settings>("here", text, |mine| {
            mine.show_ext = !mine.show_ext;
            mine.new_tab = NewTabShows::Custom("/a".into());
        });
        assert_eq!(all["show_ext"], mine.show_ext);
        // One value that nobody understands stays beside what is chosen under the same name.
        let text = r#"{"version":2,"show_ext":"often","source_views":{"markdown":"half"}}"#;
        let (_, all) = after::<Settings>("neighbours", text, |mine| mine.source_views.data = true);
        assert_eq!(all["source_views"]["data"], true);
        assert_eq!(all["show_ext"], "often", "nobody chose another");
        assert_eq!(all["source_views"]["markdown"], "half", "nor here");
        let text = r#"{"views":{"/a":{"view":"Sphere"}},"bookmarks":["/a","/b"]}"#;
        let (_, all) = after::<Saved>("views", text, |mine| {
            let view = SavedView {
                scope: SaveScope::ThisFolder,
                view: ViewSettings::default(),
            };
            mine.views.insert("/b".into(), view);
        });
        assert_eq!(all["views"]["/a"]["view"], "Sphere", "it is not in the way");
        assert!(all["views"].get("/b").is_some());
    }

    #[test]
    fn one_that_goes_by_a_name_and_is_not_understood_does_not_cost_the_others() {
        let text = r#"{"version":2,"hotkeys":{"copy":"Ctrl+C","cut":["F9"]}}"#;
        let (mine, all) = after::<Settings>("named", text, |mine| {
            mine.hotkeys.insert("paste".into(), vec!["F8".into()]);
        });
        assert_eq!(mine.hotkeys["cut"], ["F9"]);
        let written = serde_json::json!({"copy": "Ctrl+C", "cut": ["F9"], "paste": ["F8"]});
        assert_eq!(all["hotkeys"], written);
        let text = r#"{"facts":{"Hologram":true,"Audio":false}}"#;
        let (mine, all) = after::<Saved>("kinds", text, |mine| mine.tags.push("new".into()));
        assert!(!mine.shows_facts(maia_fs::kind::Kind::Audio));
        assert_eq!(all["facts"]["Hologram"], true);
    }

    #[test]
    fn a_pattern_chosen_in_a_file_of_an_early_version_is_kept() {
        // There it stands for no choice at all.
        let pattern = "%x %H:%M";
        let text = r#"{"version":1,"date_format":"%x %H:%M","glow":1}"#;
        let (_, all) = after::<Settings>("early", text, |mine| mine.show_hidden = true);
        assert_eq!(all["date_format"], pattern, "nobody touched it");
        let (_, all) = after::<Settings>("chosen", text, |mine| {
            mine.date_format = pattern.into();
        });
        assert_eq!(
            (&all["date_format"], &all["glow"]),
            (&pattern.into(), &1.into())
        );
    }

    #[test]
    fn what_was_taken_out_here_does_not_come_back() {
        let text = r#"{"marks":{"a":"/a","b":"/b"},"bookmarks":["/a","/b"],"more":[1],
            "smart":[{"id":1,"name":"One","root":"/a","hue":2},{"id":2,"name":"Two","root":"/b","hue":3}]}"#;
        let (_, all) = after::<Saved>("out", text, |mine| {
            mine.marks.remove("a");
            mine.bookmarks = vec![PathBuf::from("/b")];
            mine.smart.remove(0);
        });
        assert_eq!(all["marks"], serde_json::json!({"b": "/b"}));
        assert_eq!(all["bookmarks"], serde_json::json!(["/b"]));
        assert_eq!(all["more"][0], 1);
        assert_eq!(all["smart"].as_array().unwrap().len(), 1);
        assert_eq!(all["smart"][0]["hue"], 3);
    }
}
