//! The commit message while it is typed.

use crate::act::{Op, Refused};

/// The message of the next commit, and whether that is to replace the last one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    /// The first line.
    pub summary: String,
    /// The rest.
    pub body: String,
    is_amending: bool,
    /// What was typed before the last commit's message took its place.
    typed: Option<(String, String)>,
}

impl Draft {
    /// Whether the last commit is to be made anew.
    pub fn is_amending(&self) -> bool {
        self.is_amending
    }

    fn is_blank(&self) -> bool {
        self.summary.trim().is_empty() && self.body.trim().is_empty()
    }

    /// Begins to amend, or stops, which brings back what was typed before. True when the last
    /// commit's message is wanted to start from.
    pub(super) fn amend(&mut self, on: bool) -> bool {
        self.is_amending = on;
        if on {
            return self.is_blank() && self.typed.is_none();
        }
        if let Some((summary, body)) = self.typed.take() {
            (self.summary, self.body) = (summary, body);
        }
        false
    }

    /// The last commit's message has come. What was typed in the meantime is kept instead.
    pub(super) fn start_from(&mut self, summary: String, body: String) {
        if self.is_amending && self.is_blank() {
            let typed = (
                std::mem::replace(&mut self.summary, summary),
                std::mem::replace(&mut self.body, body),
            );
            self.typed = Some(typed);
        }
    }

    /// The commit as it would be made now.
    pub fn commit(&self) -> Op {
        Op::Commit {
            summary: self.summary.clone(),
            body: self.body.clone(),
            amend: self.is_amending,
        }
    }

    /// Empties it once its commit is made, unless something else was typed by then.
    pub(super) fn finished(&mut self, op: &Op, result: &Result<String, Refused>) {
        if result.is_ok() && *op == self.commit() {
            *self = Self::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amending_starts_from_the_last_message_and_gives_back_what_was_there() {
        let mut draft = Draft {
            body: " ".into(),
            ..Draft::default()
        };
        assert!(draft.amend(true));
        draft.start_from("Last".into(), "Why".into());
        assert_eq!((&*draft.summary, &*draft.body), ("Last", "Why"));
        draft.summary.push_str(" one");
        assert!(!draft.amend(false));
        assert_eq!((&*draft.summary, &*draft.body), ("", " "));
        // Something typed is not written over.
        draft.summary = "Mine".into();
        assert!(!draft.amend(true));
        draft.start_from("Last".into(), String::new());
        assert_eq!(draft.summary, "Mine");
    }

    #[test]
    fn a_commit_empties_what_it_was_made_from() {
        let mut draft = Draft {
            summary: "One".into(),
            ..Draft::default()
        };
        let op = draft.commit();
        draft.finished(&op, &Err(Refused::Conflicts));
        assert_eq!(draft.summary, "One");
        draft.summary = "One and the next".into();
        draft.finished(&op, &Ok(String::new()));
        assert_eq!(draft.summary, "One and the next", "typed while it was made");
        let op = draft.commit();
        draft.finished(&op, &Ok(String::new()));
        assert_eq!(draft, Draft::default());
    }
}
