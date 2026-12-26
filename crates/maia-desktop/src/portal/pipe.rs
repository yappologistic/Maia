//! What goes between the backend and a picker: records of `kind\0field\0…`, each kind with a
//! fixed number of fields. No name, path or text of the bus holds a nul, so any passes as it
//! is. A backend runs for days while an update may replace the picker, so a kind one side does
//! not know is passed over.

use std::path::Path;

use maia_base::names::from_bytes;

use super::request::{Answer, Choice, Ending, Filter, Mode, Pick, Rule};

fn record(out: &mut Vec<u8>, kind: &str, fields: &[&[u8]]) {
    for part in std::iter::once(&kind.as_bytes()).chain(fields) {
        out.extend_from_slice(part);
        out.push(0);
    }
}

/// How many fields a record of this kind has.
fn fields(kind: &[u8]) -> usize {
    match kind {
        b"choice" => 4,
        b"option" | b"rule" | b"answer-choice" => 2,
        _ => 1,
    }
}

/// The records of a message with their fields, four of them, those it does not have empty.
/// One cut short ends it.
fn records(message: &[u8]) -> impl Iterator<Item = (&[u8], [&[u8]; 4])> {
    let mut parts = message.split(|&byte| byte == 0);
    std::iter::from_fn(move || {
        let kind = parts.find(|kind| !kind.is_empty())?;
        let mut found: [&[u8]; 4] = [b""; 4];
        for place in found.iter_mut().take(fields(kind)) {
            *place = parts.next()?;
        }
        Some((kind, found))
    })
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn number(bytes: &[u8]) -> Option<usize> {
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

impl Pick {
    /// The request as a picker reads it.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mode: &[u8] = match self.mode {
            Mode::Open => b"open",
            Mode::Save => b"save",
            Mode::SaveFiles => b"save-files",
        };
        record(&mut out, "mode", &[mode]);
        for (kind, value) in [
            ("title", &self.title),
            ("app", &self.application),
            ("parent", &self.parent),
            ("accept", &self.accept_label),
            ("name", &self.current_name),
        ] {
            if !value.is_empty() {
                record(&mut out, kind, &[value.as_bytes()]);
            }
        }
        for (kind, yes) in [("multiple", self.multiple), ("directory", self.directory)] {
            if yes {
                record(&mut out, kind, &[b"1"]);
            }
        }
        let path = |path: &Path| path.as_os_str().as_encoded_bytes().to_vec();
        for (kind, value) in [
            ("folder", &self.current_folder),
            ("file", &self.current_file),
        ] {
            if let Some(value) = value.as_deref().map(path) {
                record(&mut out, kind, &[&value]);
            }
        }
        for filter in &self.filters {
            record(&mut out, "filter", &[filter.name.as_bytes()]);
            for (kind, rule) in filter.rules.iter().map(Rule::parts) {
                record(
                    &mut out,
                    "rule",
                    &[kind.to_string().as_bytes(), rule.as_bytes()],
                );
            }
        }
        if let Some(current) = self.current_filter {
            record(&mut out, "current", &[current.to_string().as_bytes()]);
        }
        for choice in &self.choices {
            let count = choice.options.len().to_string();
            let parts = [&choice.id, &choice.label, &choice.chosen, &count];
            record(&mut out, "choice", &parts.map(String::as_bytes));
            for (id, label) in &choice.options {
                record(&mut out, "option", &[id.as_bytes(), label.as_bytes()]);
            }
        }
        for file in &self.files {
            record(&mut out, "save", &[file.as_encoded_bytes()]);
        }
        out
    }

    /// The request a picker was given.
    pub fn decode(message: &[u8]) -> Self {
        let mut pick = Self::default();
        for (kind, [first, second, third, _]) in records(message) {
            match kind {
                b"mode" => {
                    pick.mode = match first {
                        b"save" => Mode::Save,
                        b"save-files" => Mode::SaveFiles,
                        _ => Mode::Open,
                    }
                }
                b"title" => pick.title = text(first),
                b"app" => pick.application = text(first),
                b"parent" => pick.parent = text(first),
                b"accept" => pick.accept_label = text(first),
                b"name" => pick.current_name = text(first),
                b"multiple" => pick.multiple = first == b"1",
                b"directory" => pick.directory = first == b"1",
                b"folder" => pick.current_folder = Some(from_bytes(first.to_vec()).into()),
                b"file" => pick.current_file = Some(from_bytes(first.to_vec()).into()),
                b"filter" => pick.filters.push(Filter {
                    name: text(first),
                    rules: Vec::new(),
                }),
                b"rule" => {
                    let kind = number(first).and_then(|kind| u32::try_from(kind).ok());
                    if let (Some(filter), Some(kind)) = (pick.filters.last_mut(), kind) {
                        filter.rules.push(Rule::new(kind, text(second)));
                    }
                }
                b"current" => {
                    pick.current_filter = number(first).filter(|at| *at < pick.filters.len());
                }
                b"choice" => pick.choices.push(Choice {
                    id: text(first),
                    label: text(second),
                    chosen: text(third),
                    options: Vec::new(),
                }),
                b"option" => {
                    if let Some(choice) = pick.choices.last_mut() {
                        choice.options.push((text(first), text(second)));
                    }
                }
                b"save" => pick.files.push(from_bytes(first.to_vec())),
                _ => {}
            }
        }
        pick
    }
}

impl Answer {
    /// The answer as the backend reads it.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let response: &[u8] = match self.ending {
            Ending::Picked => b"0",
            Ending::Cancelled => b"1",
            Ending::Ended => b"2",
        };
        record(&mut out, "response", &[response]);
        for address in &self.addresses {
            record(&mut out, "uri", &[address.as_bytes()]);
        }
        for (id, chosen) in &self.choices {
            record(
                &mut out,
                "answer-choice",
                &[id.as_bytes(), chosen.as_bytes()],
            );
        }
        if let Some(filter) = self.filter {
            record(&mut out, "filter", &[filter.to_string().as_bytes()]);
        }
        out
    }

    /// What a picker said. One that said nothing crashed or was stopped.
    pub fn decode(message: &[u8]) -> Self {
        let mut answer = Self::nothing(Ending::Ended);
        for (kind, [first, second, ..]) in records(message) {
            match kind {
                b"response" => {
                    answer.ending = match first {
                        b"0" => Ending::Picked,
                        b"1" => Ending::Cancelled,
                        _ => Ending::Ended,
                    }
                }
                b"uri" => answer.addresses.push(text(first)),
                b"answer-choice" => answer.choices.push((text(first), text(second))),
                b"filter" => answer.filter = number(first),
                _ => {}
            }
        }
        if answer.ending == Ending::Picked {
            answer
        } else {
            Self::nothing(answer.ending)
        }
    }
}
