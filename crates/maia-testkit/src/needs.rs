//! What a test needs that not every computer has: a program, a right, a kind of file.
//!
//! A test that goes without it leaves at its first line and counts as one that went well. So it
//! leaves only through here, where that is said. The machines that check every change have to have
//! everything, or the test fails there: what they cannot have is written down below.

use maia_base::tool::Tools;

/// What those machines cannot have: the system, what it is, and why.
const ABSENT: [(&str, &str, &str); 13] = [
    (
        "linux",
        MOUNTING,
        "the tests do not run as the administrator",
    ),
    ("linux", ADMINISTRATOR, "the tests do not run as one"),
    ("linux", JUNCTIONS, "only Windows has them"),
    ("linux", MARKS, "it asks about no program"),
    (
        "macos",
        MOUNTING,
        "only what Linux has is put there by a test",
    ),
    ("macos", ADMINISTRATOR, "the tests do not run as one"),
    ("macos", JUNCTIONS, "only Windows has them"),
    (
        "macos",
        "LibreOffice",
        "it is too large to fetch for one test",
    ),
    ("macos", NO_TEXT, "its disks take none"),
    (
        "windows",
        MOUNTING,
        "only what Linux has is put there by a test",
    ),
    (
        "windows",
        "LibreOffice",
        "it is too large to fetch for one test",
    ),
    ("windows", PIPES, "they are not among its files"),
    ("windows", SIGNALS, "it tells the window instead"),
];

/// A disk that a test makes and mounts: a full one, one that does not answer.
pub const MOUNTING: &str = "a disk of the test's own";
/// The person who may do everything.
pub const ADMINISTRATOR: &str = "the rights of the administrator";
/// Folders that lead elsewhere and are no links.
pub const JUNCTIONS: &str = "junctions";
/// Pipes that have a name in a folder.
pub const PIPES: &str = "pipes with a name";
/// What the system sends to a program that is to end.
pub const SIGNALS: &str = "signals";
/// What came from the internet is marked, so that the system asks before it is started.
pub const MARKS: &str = "marks of what came from the internet";
/// Words that files are marked with. Not every disk keeps them.
pub const TAGS: &str = "a disk that keeps tags";
/// Names of files that are no text.
pub const NO_TEXT: &str = "names that are no text";

/// Whether a test can go on that needs `what`, which `is_there` or not. When it is not, the test
/// says so and leaves.
///
/// # Panics
///
/// On the machines that check every change, when they should have it.
#[must_use]
#[track_caller]
#[expect(clippy::print_stderr, reason = "whoever runs a test reads it there")]
pub fn has(what: &str, is_there: bool) -> bool {
    if !is_there {
        let is_checked = std::env::var_os("GITHUB_ACTIONS").is_some();
        let system = std::env::consts::OS;
        assert!(
            !is_checked || is_absent(system, what),
            "{what}: missing on this {system}, so nothing was tested"
        );
        eprintln!("{what}: missing, so nothing was tested");
    }
    is_there
}

fn is_absent(system: &str, what: &str) -> bool {
    ABSENT.iter().any(|it| (it.0, it.1) == (system, what))
}

/// The same for what is there to be used, or not.
#[must_use]
#[track_caller]
pub fn found<T>(what: &str, it: Option<T>) -> Option<T> {
    has(what, it.is_some()).then_some(it).flatten()
}

/// The first of `programs` that is there, where each does what is needed.
#[must_use]
#[track_caller]
pub fn needs_one<'a>(programs: &[&'a str]) -> Option<&'a str> {
    let tools = Tools::system();
    let first = programs.iter().copied().find(|name| tools.have(name));
    found(&programs.join(" or "), first)
}

/// The same for `programs` of the system: all of them are needed.
#[must_use]
#[track_caller]
pub fn needs(programs: &[&str]) -> bool {
    let tools = Tools::system();
    programs.iter().all(|name| has(name, tools.have(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_missing_is_known_or_has_to_be_there() {
        assert!(has("anything", true));
        assert_eq!(found("a number", Some(5)), Some(5));
        assert!(is_absent("windows", PIPES) && !is_absent("linux", PIPES));
        assert!(!is_absent("windows", "bsdtar"));
    }

    #[test]
    fn each_is_written_down_once_and_with_a_reason() {
        for (at, (system, what, why)) in ABSENT.iter().enumerate() {
            assert_ne!(*why, "");
            let same = ABSENT.iter().skip(at + 1);
            assert!(!same.into_iter().any(|it| (it.0, it.1) == (*system, *what)));
        }
    }
}
