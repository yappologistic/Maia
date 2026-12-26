//! What a job says once it is over, where its card is not enough.

use super::name_of;
use super::outcome::{Note, Outcome};
use super::task::Task;
use super::words::{Verb, arrived, counted, named};
use maia_base::words::THE_BIN;

use crate::picture::Edit;

impl Task {
    /// The line for a job of this kind that ended with `outcome`, to go with an offer of Undo:
    /// "Moved 3 items to Backup", with what [`Outcome::remarks`] come down to. `None` when there is
    /// nothing to add to what is seen anyway; what went wrong is in [`Outcome::problems`].
    pub fn said(&self, outcome: &Outcome) -> Option<String> {
        outcome.with_remarks(self.deed(outcome))
    }

    fn deed(&self, outcome: &Outcome) -> Option<String> {
        if matches!(self, Self::Undo(_)) {
            return outcome.is_ok().then(|| self.label().done());
        }
        if outcome.cancelled && outcome.record.is_none() {
            return None;
        }
        let made = || counted(&outcome.made, "files");
        match self {
            Self::Copy(transfer) if !outcome.made.is_empty() => {
                let (sources, into) = (&transfer.sources, &transfer.into);
                Some(arrived(Verb::Copy, sources, outcome.made.len(), into))
            }
            Self::Move(transfer) if !outcome.made.is_empty() => {
                let (sources, into) = (&transfer.sources, &transfer.into);
                Some(arrived(Verb::Move, sources, outcome.made.len(), into))
            }
            Self::Trash(paths) => {
                let gone = outcome.changed.gone.len();
                Some(match paths.len() {
                    _ if gone == 0 => return None,
                    all if gone < all => format!("Moved {gone} of {all} to Trash"),
                    _ => format!("{} moved to Trash", named(paths)),
                })
            }
            Self::Picture(Edit::Resize { pictures, size }) => match &*outcome.made {
                [] if outcome.is_ok() => Some(size.already(pictures.len())),
                [] => None,
                [_] => Some(format!("Saved {}", made())),
                many => Some(format!("Saved {} resized copies", many.len())),
            },
            Self::Picture(Edit::Crop { .. }) if !outcome.made.is_empty() => {
                Some(format!("Saved {}", made()))
            }
            Self::MusicTags { files, .. } if outcome.is_ok() => {
                Some(format!("Saved the tags of {}", counted(files, "files")))
            }
            _ => None,
        }
    }
}

impl Outcome {
    /// `line` and what the remarks come down to, a short sentence for each kind of them.
    pub fn with_remarks(&self, line: Option<String>) -> Option<String> {
        let notes = Note::ALL.into_iter().filter_map(|note| self.remarked(note));
        let all: Vec<String> = line.into_iter().chain(notes).collect();
        (!all.is_empty()).then(|| all.join(". "))
    }

    fn remarked(&self, note: Note) -> Option<String> {
        let mut these = self.remarks.iter().filter(|remark| remark.what == note);
        let name = name_of(&these.next()?.path);
        let more = these.count();
        if more == 0 {
            return Some(match note {
                Note::NotKept => {
                    format!(
                        "The old “{name}” was not kept, as {THE_BIN} takes nothing from its disk"
                    )
                }
                Note::Arrived => format!("“{name}” was kept, as it is what was just copied"),
                Note::Stayed => {
                    format!("“{name}” was kept, as not everything could be copied")
                }
                Note::Renamed => {
                    format!("“{name}” got another name, as this one had just been taken")
                }
                Note::LeftOut => {
                    format!("“{name}” was left out, as it is a pipe, a socket or a device")
                }
            });
        }
        let mut all = maia_base::say::number(more as u64 + 1);
        if self.more_remarks > 0 {
            all.push_str(" and more");
        }
        Some(match note {
            Note::NotKept => {
                format!(
                    "The {all} that were replaced were not kept, as {THE_BIN} takes nothing from their disk"
                )
            }
            Note::Arrived => format!("{all} were kept, as they are what was just copied"),
            Note::Stayed => format!("{all} were kept, as not everything could be copied"),
            Note::Renamed => {
                format!("{all} got other names, as theirs had just been taken")
            }
            Note::LeftOut => format!("{all} pipes, sockets or devices were left out"),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::Transfer;
    use crate::fixture::Fixture;

    #[test]
    fn a_finished_job_says_how_much_of_it_was_done() {
        let f = Fixture::new("said");
        for name in ["Beach.jpg", "b", "c"] {
            f.write(name, name);
        }
        let into = f.folder("Invoices");
        let paths =
            |names: &[&str]| -> Vec<PathBuf> { names.iter().map(|name| f.path(name)).collect() };
        let say = |task: Task| {
            let outcome = f.run(task.clone());
            task.said(&outcome)
        };
        let transfer = |names: &[&str]| Transfer::new(paths(names), into.clone());
        let copied = say(Task::Copy(transfer(&["b", "c", "gone"])));
        assert_eq!(copied.unwrap(), "Copied 2 of 3 to Invoices");
        let moved = say(Task::Move(transfer(&["Beach.jpg"])));
        assert_eq!(moved.unwrap(), "Moved Beach.jpg to Invoices");
        assert_eq!(say(Task::Move(transfer(&["gone"]))), None);
        let trashed = say(Task::Trash(paths(&["b", "gone"])));
        assert_eq!(trashed.unwrap(), "Moved 1 of 2 to Trash");
        let trashed = say(Task::Trash(paths(&["c"])));
        assert_eq!(trashed.unwrap(), "c moved to Trash");
        assert_eq!(say(Task::Trash(paths(&["gone"]))), None);
        assert_eq!(say(Task::NewFile(f.root().into(), "x".into())), None);
    }
}
