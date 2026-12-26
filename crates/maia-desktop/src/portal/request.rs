use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

use crate::dbus::{Message, Value};

/// What the dialog is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// To open files or a folder.
    #[default]
    Open,
    /// To save one file.
    Save,
    /// To save several files, under names the application gives, in one folder.
    SaveFiles,
}

/// One rule of a filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// A pattern for names, which tells upper from lower case.
    Glob(String),
    /// A MIME type, or a family of them (`image/*`).
    Type(String),
    /// A kind that Maia does not know. It is given back as it came.
    Other(u32, String),
}

impl Rule {
    pub(super) fn new(kind: u32, text: String) -> Self {
        match kind {
            0 => Self::Glob(text),
            1 => Self::Type(text),
            _ => Self::Other(kind, text),
        }
    }

    pub(super) fn parts(&self) -> (u32, &str) {
        match self {
            Self::Glob(text) => (0, text),
            Self::Type(text) => (1, text),
            Self::Other(kind, text) => (*kind, text),
        }
    }
}

/// A filter the application offers. A file that fits one of the rules fits the filter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[expect(missing_docs, reason = "they say it themselves")]
pub struct Filter {
    pub name: String,
    pub rules: Vec<Rule>,
}

/// One of the application's own questions, such as an encoding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// What the application calls it.
    pub id: String,
    /// What the person reads.
    pub label: String,
    /// Id and label of each option. None for a yes or no, `true` or `false`.
    pub options: Vec<(String, String)>,
    /// The id of the option to begin with; may be empty.
    pub chosen: String,
}

/// What an application asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    /// What the dialog is for.
    pub mode: Mode,
    /// The title it should have; may be empty.
    pub title: String,
    /// The application, as the portal knows it; may be empty.
    pub application: String,
    /// The window it belongs to: `x11:<hexadecimal id>`, `wayland:<handle>` or empty.
    pub parent: String,
    /// What the accept button should say; may be empty.
    pub accept_label: String,
    /// Several may be picked.
    pub multiple: bool,
    /// Folders are picked, not files.
    pub directory: bool,
    /// What the list can be narrowed to.
    pub filters: Vec<Filter>,
    /// The place in `filters` of the one to begin with.
    pub current_filter: Option<usize>,
    /// The application's own questions.
    pub choices: Vec<Choice>,
    /// The name to suggest for saving.
    pub current_name: String,
    /// The folder to begin in.
    pub current_folder: Option<PathBuf>,
    /// The file that is saved again.
    pub current_file: Option<PathBuf>,
    /// The names to save under with [`Mode::SaveFiles`].
    pub files: Vec<OsString>,
}

/// How a dialog ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Something was picked.
    Picked,
    /// The person said no.
    Cancelled,
    /// Some other way: it was closed from outside, or crashed.
    Ended,
}

/// What the application gets back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// How it ended.
    pub ending: Ending,
    /// The files or folders, as `file://` addresses.
    pub addresses: Vec<String>,
    /// The id of each question and of the option chosen.
    pub choices: Vec<(String, String)>,
    /// The place of the filter in use at the end.
    pub filter: Option<usize>,
}

impl Answer {
    /// Nothing picked, the ending being `ending`.
    pub fn nothing(ending: Ending) -> Self {
        Self {
            ending,
            addresses: Vec::new(),
            choices: Vec::new(),
            filter: None,
        }
    }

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

/// A path or name out of the bytes it was sent as.
pub(super) fn os(bytes: &[u8]) -> OsString {
    OsString::from_vec(bytes.to_vec())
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
