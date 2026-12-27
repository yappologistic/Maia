//! What git says, said plainly.

use crate::locks::OldLock;

/// Lines of a complaint that are worth showing. A hook may go on for pages.
const MOST_LINES: usize = 12;

/// git's words without their "error:" and "fatal:" and without the hints for a terminal.
pub(crate) fn plain(complaint: &str) -> String {
    if complaint.contains(".lock': File exists") {
        let old = OldLock::named_in(complaint).map(|lock| lock.words());
        return old.unwrap_or_else(|| {
            "Another git is at work in this repository. Try again when it is done.".into()
        });
    }
    let bare = |line: &str| {
        let line = line.strip_prefix("error: ").unwrap_or(line);
        let line = line.strip_prefix("fatal: ").unwrap_or(line);
        line.trim_end().to_owned()
    };
    let mut lines: Vec<String> = complaint
        .lines()
        .filter(|line| !line.starts_with("hint:"))
        .map(bare)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return "git couldn't do it".into();
    }
    if lines.len() > MOST_LINES {
        lines.truncate(MOST_LINES);
        lines.push("\u{2026}".into());
    }
    lines.join("\n")
}

/// The usual troubles in words that say what to do; anything else as [`plain`] has it.
pub(crate) fn explain(complaint: &str) -> String {
    let lower = complaint.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    let known = if has(&[
        "terminal prompts disabled",
        "could not read username",
        "could not read password",
        "authentication failed",
    ]) {
        "The remote wants you to sign in. Set up an SSH key or a credential helper for it, then \
         try again."
    } else if has(&["permission denied (publickey"]) {
        "The remote turned down your SSH key."
    } else if has(&["host key verification failed"]) {
        "This computer doesn't know the remote's SSH host key yet. Connect to it once from a \
         terminal to accept it."
    } else if has(&[
        "could not resolve host",
        "network is unreachable",
        "connection timed out",
        "failed to connect",
    ]) {
        "Can't reach the remote. Check the connection."
    } else if has(&[
        "repository not found",
        "does not appear to be a git repository",
    ]) {
        "The remote isn't there, or you can't see it."
    } else if has(&["dubious ownership"]) {
        return somebody_elses(complaint);
    } else if has(&[
        "lazy fetching disabled",
        "could not fetch",
        "promisor remote",
    ]) {
        "Part of this repository is still on its remote and couldn't be fetched."
    } else {
        return plain(complaint);
    };
    known.into()
}

/// Why git reads nothing in a repository that is not the person's, and the command with which it
/// does, as git gives it.
fn somebody_elses(complaint: &str) -> String {
    // Memory cards and sticks have files without an owner.
    let why = if complaint.contains("does not record ownership") {
        "The disk doesn't say whose this repository is"
    } else {
        "This repository belongs to another user"
    };
    let is_way_out = |line: &&str| line.starts_with("git config --global --add safe.directory");
    let way_out = complaint.lines().map(str::trim).find(is_way_out);
    let way_out = way_out.map_or_else(String::new, |command| {
        format!(" If you trust what is in it, run this in a terminal: {command}")
    });
    format!("{why}, so git doesn't read it.{way_out}")
}

/// Why git would not merge `what` into `into`: what is in the way, and what to do about it.
pub(crate) fn merge_refusal(complaint: &str, what: &str, into: &str) -> String {
    let lower = complaint.to_lowercase();
    let files = named_files(complaint);
    if lower.contains("your local changes to the following files would be overwritten") {
        format!(
            "Your uncommitted changes to {files} would be overwritten by the merge. Commit or \
             stash them first."
        )
    } else if lower.contains("untracked working tree files would be overwritten") {
        format!(
            "The merge would overwrite {files}, which git doesn't track. Move them away or \
             commit them first."
        )
    } else if lower.contains("unrelated histories") {
        format!("{what} and {into} have no history in common, so git won't merge them.")
    } else if lower.contains("not something we can merge") {
        format!("git doesn't know {what}.")
    } else if lower.contains("you have not concluded your merge")
        || lower.contains("merge_head exists")
    {
        "A merge is still in progress: continue or abort it on the Changes page first.".into()
    } else {
        explain(complaint)
    }
}

/// The files git names in the lines after "would be overwritten": "a.txt, b.txt and 3 more".
fn named_files(complaint: &str) -> String {
    let files: Vec<&str> = complaint
        .lines()
        .skip_while(|line| !line.contains("would be overwritten"))
        .skip(1)
        .take_while(|line| line.starts_with(['\t', ' ']))
        .map(str::trim)
        .collect();
    name_some(&files)
}

/// "a.txt, b.txt and 3 more"
pub(crate) fn name_some(files: &[&str]) -> String {
    match files {
        [] => "some files".into(),
        [one] => (*one).into(),
        [one, two] => format!("{one} and {two}"),
        [one, two, rest @ ..] => format!("{one}, {two} and {} more", rest.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complaints_lose_what_is_for_a_terminal() {
        let said = "hint: use --force\nerror: pathspec 'x' did not match\n\nfatal: no\n";
        assert_eq!(plain(said), "pathspec 'x' did not match\nno");
        assert_eq!(plain("hint: nothing else\n"), "git couldn't do it");
        let long = "line\n".repeat(40);
        assert_eq!(plain(&long).lines().count(), MOST_LINES + 1);
        assert!(plain(&long).ends_with('\u{2026}'));
    }

    #[test]
    fn a_refused_merge_names_what_is_in_the_way() {
        let said = "error: Your local changes to the following files would be overwritten by \
                    merge:\n\ta.txt\n\tb.txt\n\tc.txt\nPlease commit your changes.\nAborting";
        assert_eq!(
            merge_refusal(said, "topic", "main"),
            "Your uncommitted changes to a.txt, b.txt and 1 more would be overwritten by the \
             merge. Commit or stash them first."
        );
        let apart = "fatal: refusing to merge unrelated histories";
        assert!(merge_refusal(apart, "topic", "main").starts_with("topic and main have no"));
        assert_eq!(merge_refusal("fatal: other", "topic", "main"), "other");
    }

    #[test]
    fn usual_troubles_say_what_to_do() {
        let ssh = explain("git@example.com: Permission denied (publickey).\nfatal: no");
        assert_eq!(ssh, "The remote turned down your SSH key.");
        assert!(explain("fatal: could not read Username for 'x'").contains("sign in"));
        assert_eq!(explain("fatal: bad object x"), "bad object x");
        let whose = "fatal: detected dubious ownership in repository at 'E:/x'\n'E:/x' is on a \
                     file system that does not record ownership\nTo add an exception for this \
                     directory, call:\n\n\tgit config --global --add safe.directory E:/x\n";
        assert_eq!(
            explain(whose),
            "The disk doesn't say whose this repository is, so git doesn't read it. If you trust \
             what is in it, run this in a terminal: git config --global --add safe.directory E:/x"
        );
        let other = "fatal: detected dubious ownership in repository at '/x'";
        assert_eq!(
            explain(other),
            "This repository belongs to another user, so git doesn't read it."
        );
    }
}
