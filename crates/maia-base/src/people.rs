//! The users and groups of this system, by the numbers files carry. There are none where files
//! have no permissions of that sort.

use std::sync::LazyLock;

use crate::sys::people as system;

/// The system's users, read once.
pub fn users() -> &'static [(u32, String)] {
    static USERS: LazyLock<Vec<(u32, String)>> = LazyLock::new(system::users);
    &USERS
}

/// The system's groups, read once.
pub fn groups() -> &'static [(u32, String)] {
    static GROUPS: LazyLock<Vec<(u32, String)>> = LazyLock::new(system::groups);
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
    fn a_number_that_nobody_has_stands_for_itself() {
        let list = [(0, "root".to_owned()), (1000, "ann".into())];
        assert_eq!(
            (name(&list, 1000), name(&list, 7)),
            ("ann".into(), "7".into())
        );
        assert_eq!(numbers("Nobody is called this"), Vec::<u32>::new());
        if crate::can::PERMISSIONS {
            assert_eq!(numbers("ROOT"), [0]);
            assert_ne!(groups(), []);
        }
    }
}
