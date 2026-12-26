use std::fmt;

use serde::Deserialize;
use serde::de::{Deserializer, MapAccess, Visitor};
use serde_json::Value;

use super::List;

/// An object with its keys in the order they are written.
#[derive(Default)]
struct Object(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for Object {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Reader;
        impl<'de> Visitor<'de> for Reader {
            type Value = Object;

            fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
                out.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Object, A::Error> {
                let mut object = Object::default();
                while let Some(entry) = map.next_entry()? {
                    object.0.push(entry);
                }
                Ok(object)
            }
        }
        from.deserialize_map(Reader)
    }
}

/// The value of `key` in the manifest, still as text.
fn member(manifest: &str, key: &str) -> Option<Box<serde_json::value::RawValue>> {
    let manifest = manifest.trim_start_matches('\u{feff}');
    let mut members: std::collections::HashMap<String, Box<serde_json::value::RawValue>> =
        serde_json::from_str(manifest).ok()?;
    members.remove(key)
}

/// The text under `key` of a manifest.
pub(super) fn text(manifest: &str, key: &str) -> Option<String> {
    serde_json::from_str(member(manifest, key)?.get()).ok()
}

/// The entries of the object under `key`, each run as `words` and its name.
pub(super) fn scripts(manifest: &str, key: &str, words: &[&str]) -> List {
    let mut list = List::default();
    let object = member(manifest, key).and_then(|text| serde_json::from_str(text.get()).ok());
    let object: Object = object.unwrap_or_default();
    for (name, value) in object.0 {
        let detail = match &value {
            Value::String(command) => command.clone(),
            Value::Array(steps) => {
                let steps: Vec<&str> = steps.iter().filter_map(Value::as_str).collect();
                steps.join(" && ")
            }
            Value::Object(task) => task
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            _ => String::new(),
        };
        list.add(&name, words, &detail);
    }
    list
}

/// JSON without the comments that some manifests allow.
pub(super) fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['"', '/']) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let end = if from.starts_with("//") {
            from.find('\n').unwrap_or(from.len())
        } else if from.starts_with("/*") {
            // What stood on both sides stays apart.
            out.push(' ');
            from.find("*/").map_or(from.len(), |end| end + 2)
        } else {
            let end = if from.starts_with('"') {
                string_end(from)
            } else {
                1
            };
            out.push_str(from.get(..end).unwrap_or_default());
            end
        };
        rest = from.get(end..).unwrap_or_default();
    }
    out + rest
}

/// Where the string that `text` begins with ends, its quotes included.
fn string_end(text: &str) -> usize {
    let mut escaped = false;
    for (at, byte) in text.bytes().enumerate().skip(1) {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'"' => return at + 1,
            _ => {}
        }
    }
    text.len()
}
