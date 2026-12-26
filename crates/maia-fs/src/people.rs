//! The users and groups of this system, by the numbers files carry.

use std::path::Path;
use std::sync::LazyLock;

/// The most read of a list; one of a big network might be long, and is not read whole then.
const MOST: u64 = 4 << 20;

/// Names and their numbers, from a file as `/etc/passwd` is.
pub fn read(file: &Path) -> Vec<(u32, String)> {
    let bytes = maia_base::files::read_start(file, MOST).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let one = |line: &str| {
        let mut parts = line.split(':');
        let name = parts.next().filter(|name| !name.is_empty())?;
        Some((parts.nth(1)?.parse().ok()?, name.to_owned()))
    };
    text.lines().filter_map(one).collect()
}

/// The system's users, read once.
pub fn users() -> &'static [(u32, String)] {
    static USERS: LazyLock<Vec<(u32, String)>> = LazyLock::new(|| read(Path::new("/etc/passwd")));
    &USERS
}

/// The system's groups, read once.
pub fn groups() -> &'static [(u32, String)] {
    static GROUPS: LazyLock<Vec<(u32, String)>> = LazyLock::new(|| read(Path::new("/etc/group")));
    &GROUPS
}

/// The numbers of the users called `name`, in any case.
pub fn numbers(name: &str) -> Vec<u32> {
    let called = users()
        .iter()
        .filter(|user| user.1.eq_ignore_ascii_case(name));
    called.map(|user| user.0).collect()
}

/// What `number` is called in `list`; the number itself when nobody knows.
pub fn name(list: &[(u32, String)], number: u32) -> String {
    let known = list.iter().find(|one| one.0 == number);
    known.map_or_else(|| number.to_string(), |one| one.1.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_that_make_no_sense_are_passed_over() {
        let file = std::env::temp_dir().join(format!("maia-people-{}", std::process::id()));
        std::fs::write(
            &file,
            "root:x:0:0::/root:/bin/sh\n\n:x:4\nbad\nann:x:1000:1000\nx:y:z\n",
        )
        .unwrap();
        let list = read(&file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(list, [(0, "root".into()), (1000, "ann".into())]);
        assert_eq!(
            (name(&list, 1000), name(&list, 7)),
            ("ann".into(), "7".into())
        );
    }
}
