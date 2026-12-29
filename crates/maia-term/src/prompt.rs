//! Whether a shell waits for a new command. That none of its programs runs is not enough: it may
//! also wait for the rest of a command, as after `for name in *; do` or an open quote, or for an
//! answer that `read` asks for. What is typed there becomes part of it.
//!
//! Shells that mark their prompts say it. Of the others only what stands before the cursor tells:
//! a prompt ends like the first one did, and does not look like what shells write before the rest
//! of a command. In doubt it is none.

/// What zsh calls the parts of a command that are open, before the `>` of its second prompt.
const OPEN: [&str; 26] = [
    "always",
    "braceparam",
    "bquote",
    "case",
    "cmdand",
    "cmdor",
    "cmdsubst",
    "cond",
    "cursh",
    "dquote",
    "else",
    "elif",
    "errpipe",
    "for",
    "foreach",
    "function",
    "heredoc",
    "heredocd",
    "if",
    "math",
    "pipe",
    "quote",
    "repeat",
    "select",
    "subsh",
    "while",
];

/// What was sent to the shell since it asked for a new command for sure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Since {
    /// Nothing yet, since it started.
    #[default]
    Start,
    /// Something, but never Return.
    Typed,
    /// A whole command of ours.
    Ours,
    /// The person pressed Return. As many prompts were marked before.
    Entered(u64),
}

/// What is known of the prompts of a shell.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Prompts {
    since: Since,
    /// The last letter of its prompt, such as `$`.
    sign: Option<char>,
}

impl Prompts {
    /// Something is about to be typed, with `before` in front of the cursor. The first time, that
    /// is the prompt, when there is one already.
    pub(crate) fn typed(&mut self, before: impl FnOnce() -> Option<String>) {
        if self.since == Since::Start {
            self.sign = before().and_then(|before| sign(&before));
            self.since = Since::Typed;
        }
    }

    /// The person sent what is typed. `marked` prompts came until now.
    pub(crate) fn entered(&mut self, marked: u64) {
        self.since = Since::Entered(marked);
    }

    /// Whether the shell asks for a new command, with `before` in front of the cursor and
    /// `marked` prompts so far, if it marks them. It goes by this for the command that is sent to it
    /// then.
    pub(crate) fn take(&mut self, marked: Option<u64>, before: &str) -> bool {
        let Since::Entered(then) = self.since else {
            self.typed(|| Some(before.to_owned()));
            self.since = Since::Ours;
            return true;
        };
        let last = sign(before);
        let is_new = if let Some(marked) = marked {
            marked > then && last.is_some()
        } else {
            last.is_some() && !goes_on(before) && self.sign.is_none_or(|sign| last == Some(sign))
        };
        if is_new {
            *self = Self {
                since: Since::Ours,
                sign: last,
            };
        }
        is_new
    }
}

/// The last letter that shows.
fn sign(before: &str) -> Option<char> {
    before.trim_end().chars().next_back()
}

/// Whether a line begins as those do in which bash or zsh want the rest of a command.
fn goes_on(before: &str) -> bool {
    let Some(open) = before.trim().strip_suffix('>') else {
        return false;
    };
    open.split_whitespace().all(|word| OPEN.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `after` is taken for a new prompt once Return was pressed at the prompt `first`.
    fn is_new(first: &str, after: &str) -> bool {
        let mut prompts = Prompts::default();
        prompts.typed(|| Some(first.to_owned()));
        prompts.entered(0);
        prompts.take(None, after)
    }

    #[test]
    fn a_prompt_is_told_from_one_for_the_rest_of_a_command() {
        for (first, next, rest) in [
            ("user@host:~$ ", "user@host:~/docs$ ", "> "),
            ("# ", "# ", "> "),
            ("host% ", "host% ", "for> "),
            ("~ > ", "~/docs > ", "while dquote> "),
            ("~ > ", "~/docs > ", "> "),
            // fish goes on in the next row, below what is typed.
            ("user@host ~> ", "user@host ~/docs> ", "      "),
            ("❯ ", "❯ ", "∙ "),
            ("$ ", "$ ", "Your name: "),
        ] {
            assert!(is_new(first, next), "{next:?} after {first:?}");
            assert!(!is_new(first, rest), "{rest:?} after {first:?}");
        }
        assert!(!is_new("> ", "> "), "nothing tells them apart");
        assert!(is_new("", "$ "), "typed before the prompt was there");
    }

    #[test]
    fn a_shell_that_marks_its_prompts_is_believed() {
        let mut prompts = Prompts::default();
        assert!(prompts.take(Some(1), "> "), "nothing was entered yet");
        prompts.entered(1);
        assert!(!prompts.take(Some(1), "> "), "no new one came");
        assert!(prompts.take(Some(2), "> "));
        assert!(prompts.take(Some(2), ""), "our own command is a whole one");
        prompts.entered(2);
        assert!(
            !prompts.take(Some(3), "   "),
            "one that was only drawn again"
        );
        // Another shell may take its place, which marks none.
        let mut prompts = Prompts::default();
        assert!(prompts.take(Some(1), "$ "));
        prompts.entered(1);
        assert!(prompts.take(None, "$ "));
    }
}
