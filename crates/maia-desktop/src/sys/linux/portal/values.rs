//! A request and its answer as the portal has them on the bus.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use crate::portal::{Answer, Choice, Ending, Filter, Mode, Pick, Rule};
use crate::sys::linux::dbus::{Message, Value};

impl Answer {
    /// The values of the reply, the filter named again as `pick` has it.
    pub(super) fn values(&self, pick: &Pick) -> Vec<Value> {
        let response = match self.ending {
            Ending::Picked => 0,
            Ending::Cancelled => 1,
            Ending::Ended => 2,
        };
        let mut results = Vec::new();
        if self.ending == Ending::Picked {
            results.push(("uris", Value::texts(self.addresses.iter().cloned())));
            if pick.mode == Mode::Open {
                // Without it a sandboxed application can only read what was picked.
                results.push(("writable", Value::Bool(true)));
            }
            if !self.choices.is_empty() {
                let pair = |(id, chosen): &(String, String)| {
                    Value::Struct(vec![Value::text(id), Value::text(chosen)])
                };
                let pairs = self.choices.iter().map(pair).collect();
                results.push(("choices", Value::Array("(ss)".into(), pairs)));
            }
            if let Some(filter) = self.filter.and_then(|filter| pick.filters.get(filter)) {
                results.push(("current_filter", filter_value(filter)));
            }
        }
        vec![Value::Uint32(response), Value::options(results)]
    }
}

fn filter_value(filter: &Filter) -> Value {
    let rule = |rule: &Rule| {
        let (kind, text) = rule.parts();
        Value::Struct(vec![Value::Uint32(kind), Value::text(text)])
    };
    let rules = filter.rules.iter().map(rule).collect();
    Value::Struct(vec![
        Value::text(&filter.name),
        Value::Array("(us)".into(), rules),
    ])
}

fn filter_from(value: &Value) -> Option<Filter> {
    let [Value::Text(name), rules] = value.items() else {
        return None;
    };
    let rule = |rule: &Value| match rule.items() {
        [Value::Uint32(kind), Value::Text(text)] => Some(Rule::new(*kind, text.clone())),
        _ => None,
    };
    Some(Filter {
        name: name.clone(),
        rules: rules.items().iter().filter_map(rule).collect(),
    })
}

fn choice_from(value: &Value) -> Option<Choice> {
    let [
        Value::Text(id),
        Value::Text(label),
        options,
        Value::Text(chosen),
    ] = value.items()
    else {
        return None;
    };
    let option = |option: &Value| match option.items() {
        [Value::Text(id), Value::Text(label)] => Some((id.clone(), label.clone())),
        _ => None,
    };
    Some(Choice {
        id: id.clone(),
        label: label.clone(),
        options: options.items().iter().filter_map(option).collect(),
        chosen: chosen.clone(),
    })
}

/// A path or name as the portal hands it over: bytes that end in a nul.
fn bytes_from(value: &Value) -> Option<OsString> {
    let Value::Bytes(bytes) = value else {
        return None;
    };
    let bytes = bytes.split(|&byte| byte == 0).next().unwrap_or_default();
    (!bytes.is_empty()).then(|| OsStr::from_bytes(bytes).to_owned())
}

fn folder_from(value: &Value) -> Option<PathBuf> {
    bytes_from(value)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// A label as it is shown: the underscore before the letter of a shortcut ("_Open") means
/// nothing here, and two of them are one.
fn plain_label(label: &str) -> String {
    let mut out = String::new();
    let mut letters = label.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '_' => out.extend(letters.next()),
            other => out.push(other),
        }
    }
    out
}

impl Pick {
    /// The request in a call to the backend, and the handle by which it can be closed.
    pub(super) fn from_call(call: &Message) -> Option<(String, Self)> {
        let mode = match call.member.as_str() {
            "OpenFile" => Mode::Open,
            "SaveFile" => Mode::Save,
            "SaveFiles" => Mode::SaveFiles,
            _ => return None,
        };
        if call.signature != "osssa{sv}" {
            return None;
        }
        let values = call.values()?;
        let [handle, application, parent, title, options] = values.as_slice() else {
            return None;
        };
        let mut pick = Self {
            mode,
            application: application.as_text()?.to_owned(),
            parent: parent.as_text()?.to_owned(),
            title: title.as_text()?.to_owned(),
            ..Self::default()
        };
        let mut current = None;
        for (name, value) in options.named() {
            if name == "current_filter" {
                current = filter_from(value);
            } else {
                pick.set(name, value);
            }
        }
        // One of the list, or applied by itself when it is not.
        if let Some(current) = current {
            let place = pick.filters.iter().position(|filter| *filter == current);
            pick.current_filter = Some(place.unwrap_or_else(|| {
                pick.filters.push(current);
                pick.filters.len() - 1
            }));
        }
        Some((handle.as_text()?.to_owned(), pick))
    }

    fn set(&mut self, name: &str, value: &Value) {
        let items = value.items().iter();
        match (name, value) {
            ("accept_label", Value::Text(label)) => self.accept_label = plain_label(label),
            ("multiple", Value::Bool(yes)) => self.multiple = *yes,
            ("directory", Value::Bool(yes)) => self.directory = *yes,
            ("current_name", Value::Text(name)) => self.current_name.clone_from(name),
            ("current_folder", _) => self.current_folder = folder_from(value),
            ("current_file", _) => self.current_file = folder_from(value),
            ("filters", _) => self.filters = items.filter_map(filter_from).collect(),
            ("choices", _) => self.choices = items.filter_map(choice_from).collect(),
            ("files", _) => self.files = items.filter_map(bytes_from).collect(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_loses_the_mark_of_its_shortcut() {
        assert_eq!(plain_label("_Open"), "Open");
        assert_eq!(plain_label("Save __as"), "Save _as");
        assert_eq!(plain_label("Odd_"), "Odd");
    }
}
