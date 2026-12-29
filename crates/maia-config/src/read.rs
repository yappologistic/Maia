//! Reading the person's files without losing what is in them.

use std::path::Path;

use maia_base::files::{self, Loaded};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::shared::Shared;

/// The longest file that is read.
pub(crate) const LARGEST: u64 = 64 << 20;

/// What is in the JSON file at `path`, `start` where there is none. A value that cannot be
/// understood, such as one a later version wrote, is left at its usual one; the others count.
pub(crate) fn load<T>(path: &Path, start: impl Fn() -> T) -> T
where
    T: Serialize + DeserializeOwned,
{
    // Whatever is not understood here has been copied aside by this.
    match files::load_json::<T>(path) {
        Loaded::Read(value) => value,
        Loaded::Missing => start(),
        Loaded::Damaged(..) => {
            fields(path).map_or_else(&start, |fields| field_by_field(fields, &start))
        }
    }
}

/// The same for a file that several write: [`Loaded::Damaged`] only for one that is no JSON at all,
/// as while a person edits it.
pub(crate) fn whole<T: Shared>(path: &Path) -> Loaded<T> {
    match files::load_json::<T>(path) {
        Loaded::Damaged(aside, why) => match fields(path) {
            Some(fields) => Loaded::Read(field_by_field(fields, &T::fresh)),
            None => Loaded::Damaged(aside, why),
        },
        loaded => loaded,
    }
}

/// What a file with these `fields` says when it is read.
pub(crate) fn said<T: Shared>(fields: &Map<String, Value>) -> T {
    T::deserialize(fields).unwrap_or_else(|_| field_by_field(fields.clone(), &T::fresh))
}

fn fields(path: &Path) -> Option<Map<String, Value>> {
    serde_json::from_slice(&files::read_start(path, LARGEST)?).ok()
}

fn field_by_field<T>(fields: Map<String, Value>, start: &impl Fn() -> T) -> T
where
    T: Serialize + DeserializeOwned,
{
    let Ok(Value::Object(mut whole)) = serde_json::to_value(start()) else {
        return start();
    };
    for (name, value) in fields {
        let Some(before) = whole.insert(name.clone(), value) else {
            whole.remove(&name);
            continue;
        };
        let understood = |whole: &Map<_, _>| T::deserialize(&Value::Object(whole.clone())).is_ok();
        if understood(&whole) {
            continue;
        }
        let parts = whole.insert(name.clone(), before.clone());
        let Some(Value::Object(parts)) = parts else {
            continue;
        };
        // Of several values under one name each that is not understood costs only itself, too.
        let mut known = before.as_object().cloned().unwrap_or_default();
        for (part, value) in parts {
            let had = known.insert(part.clone(), value);
            whole.insert(name.clone(), Value::Object(known.clone()));
            if !understood(&whole) {
                match had {
                    Some(had) => known.insert(part, had),
                    None => known.remove(&part),
                };
            }
        }
        whole.insert(name.clone(), Value::Object(known));
        if !understood(&whole) {
            whole.insert(name, before);
        }
    }
    T::deserialize(Value::Object(whole)).unwrap_or_else(|_| start())
}

/// Entries of a list that are understood; the others are dropped. For lists whose entries mean
/// something by themselves.
pub(crate) fn each<'de, D, T>(from: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: DeserializeOwned,
{
    let all = Vec::<Value>::deserialize(from)?;
    Ok(all
        .into_iter()
        .filter_map(|one| serde_json::from_value(one).ok())
        .collect())
}

/// The same for what goes by a name.
pub(crate) fn each_named<'de, D, K, V, M>(from: D) -> Result<M, D::Error>
where
    D: serde::Deserializer<'de>,
    K: DeserializeOwned,
    V: DeserializeOwned,
    M: FromIterator<(K, V)>,
{
    let understood = |(name, one)| {
        let name = serde_json::from_value(Value::String(name)).ok()?;
        Some((name, serde_json::from_value(one).ok()?))
    };
    let all = Map::<String, Value>::deserialize(from)?;
    Ok(all.into_iter().filter_map(understood).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Settings, ThumbMode};
    use std::fs;

    #[test]
    fn one_strange_value_does_not_cost_the_others() {
        let folder = std::env::temp_dir().join(format!("maia-read-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("config.json");
        fs::write(
            &file,
            r#"{"thumbnails":"Holograms","show_hidden":true,"font_size":"big","unknown":1,
            "source_views":{"markdown":true,"data":"maybe"}}"#,
        )
        .unwrap();
        let read: Settings = load(&file, Settings::default);
        assert!(read.show_hidden);
        assert_eq!(
            (read.thumbnails, read.font_size),
            (ThumbMode::LocalDisks, 12.0)
        );
        // Of several values under one name, too.
        assert!(read.source_views.markdown && !read.source_views.data);
        fs::write(&file, "{").unwrap();
        assert_eq!(load(&file, Settings::default), Settings::default());
        fs::remove_file(&file).unwrap();
        assert_eq!(load(&file, Settings::default), Settings::default());
        fs::remove_dir_all(folder).unwrap();
    }
}
