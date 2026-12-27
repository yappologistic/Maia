//! Being told what is done in folders, by the system.

use std::ffi::OsStr;

pub use crate::sys::watch::Watcher;

/// What the system tells of the folders that are watched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told<'a> {
    /// Something was done in the folder of this number: to the item of that name, if it says
    /// which, or to the folder itself.
    In(i32, Option<&'a OsStr>),
    /// The folder of this number went from where it was, and nothing more is told of it. Not
    /// where the system watches paths and not folders: there one that takes its place is told of.
    Gone(i32),
    /// It could not keep up, and nobody knows what was done in any of them.
    Lost,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    fn room(name: &str) -> PathBuf {
        let room = std::env::temp_dir().join(format!("maia-told-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&room);
        fs::create_dir_all(&room).unwrap();
        room
    }

    /// Waits until something is told that `is` what is waited for.
    fn until(watcher: &Watcher, is: impl Fn(i32, Option<&OsStr>) -> bool) -> bool {
        let begun = Instant::now();
        let mut found = false;
        while !found && begun.elapsed() < Duration::from_secs(5) {
            let longest = Some(Duration::from_millis(50));
            watcher
                .wait(longest, &mut |told| {
                    if let Told::In(number, name) = told {
                        found |= is(number, name);
                    }
                })
                .unwrap();
        }
        found
    }

    #[test]
    fn it_tells_which_item_of_which_folder() {
        let room = room("which");
        for name in ["a", "b", "a/below"] {
            fs::create_dir(room.join(name)).unwrap();
        }
        let watcher = Watcher::new().unwrap();
        let [a, b] = ["a", "b"].map(|name| watcher.add(&room.join(name)).unwrap());
        assert_ne!(a, b);
        let is = |of: i32, name: &str| {
            let name = OsString::from(name);
            until(&watcher, move |number, told| {
                number == of && told == Some(&name)
            })
        };
        fs::write(room.join("a/n\u{e9}w"), "x").unwrap();
        assert!(is(a, "n\u{e9}w"));
        fs::write(room.join("a/n\u{e9}w"), "more").unwrap();
        assert!(is(a, "n\u{e9}w"), "it is written to");
        fs::rename(room.join("a/n\u{e9}w"), room.join("b/moved")).unwrap();
        assert!(is(b, "moved"));
        fs::remove_file(room.join("b/moved")).unwrap();
        assert!(is(b, "moved"), "it is gone");
        fs::remove_dir_all(room).unwrap();
    }

    #[test]
    fn a_folder_let_go_of_is_not_heard_of_and_can_go() {
        let room = room("go");
        for name in ["a", "b"] {
            fs::create_dir(room.join(name)).unwrap();
        }
        let watcher = Watcher::new().unwrap();
        let [a, b] = ["a", "b"].map(|name| watcher.add(&room.join(name)).unwrap());
        watcher.remove(a);
        fs::write(room.join("a/x"), "x").unwrap();
        fs::write(room.join("b/y"), "x").unwrap();
        // The system may tell something of the folder that it lets go of, but no name in it.
        assert!(until(&watcher, |number, name| {
            assert!(number != a || name.is_none());
            number == b
        }));
        fs::remove_dir_all(room.join("a")).unwrap();
        fs::remove_dir_all(room.join("b")).unwrap();
        assert!(!room.join("b").exists(), "being watched keeps nothing");
        assert!(watcher.add(&room.join("none")).is_err());
        fs::remove_dir_all(room).unwrap();
    }

    #[test]
    fn a_folder_that_is_watched_keeps_nobody_from_renaming_the_one_it_is_in() {
        let room = room("above");
        fs::create_dir_all(room.join("a/b")).unwrap();
        let watcher = Watcher::new().unwrap();
        watcher.add(&room.join("a/b")).unwrap();
        crate::files::rename_new(&room.join("a"), &room.join("c")).unwrap();
        assert!(room.join("c/b").exists());
        fs::remove_dir_all(room).unwrap();
    }

    #[test]
    fn whoever_waits_can_be_sent_home() {
        let watcher = Watcher::new().unwrap();
        std::thread::scope(|scope| {
            let waits = scope.spawn(|| {
                let begun = Instant::now();
                watcher
                    .wait(Some(Duration::from_secs(20)), &mut |_| ())
                    .unwrap();
                begun.elapsed()
            });
            std::thread::sleep(Duration::from_millis(20));
            watcher.end();
            assert!(waits.join().unwrap() < Duration::from_secs(5));
        });
    }

    /// As a tree does in which everything is opened at once. Some systems keep files open for what
    /// they watch, of which a program may have only so many.
    #[test]
    fn thousands_below_one_folder_are_each_told_of() {
        let room = room("thousands");
        let watcher = Watcher::new().unwrap();
        let above = watcher.add(&room).unwrap();
        let below: Vec<i32> = (0..3_000)
            .map(|number| {
                let folder = room.join(number.to_string());
                fs::create_dir(&folder).unwrap();
                watcher.add(&folder).unwrap()
            })
            .collect();
        let name = Some(OsStr::new("file"));
        for at in [0, 1_500, 2_999] {
            fs::write(room.join(format!("{at}/file")), "x").unwrap();
            assert!(until(&watcher, |number, told| number == below[at] && told == name));
        }
        // They are told of without the one above them too.
        watcher.remove(above);
        watcher.remove(below[0]);
        fs::write(room.join("0/other"), "x").unwrap();
        fs::write(room.join("7/other"), "x").unwrap();
        let name = Some(OsStr::new("other"));
        assert!(until(&watcher, |number, told| {
            assert_ne!(number, below[0]);
            number == below[7] && told == name
        }));
        drop(watcher);
        fs::remove_dir_all(room).unwrap();
    }

    /// The folder above shows the name, and whoever looks into the folder has to go elsewhere.
    #[test]
    fn a_new_name_is_told_to_the_folder_and_to_the_one_above() {
        let room = room("renamed");
        fs::create_dir(room.join("old")).unwrap();
        let watcher = Watcher::new().unwrap();
        let above = watcher.add(&room).unwrap();
        let itself = watcher.add(&room.join("old")).unwrap();
        crate::files::rename_new(&room.join("old"), &room.join("new")).unwrap();
        let (mut above_is_told, mut is_told) = (false, false);
        let begun = Instant::now();
        while !(above_is_told && is_told) && begun.elapsed() < Duration::from_secs(5) {
            let mut tell = |told: Told<'_>| match told {
                Told::In(number, name) if number == above => {
                    above_is_told |= name == Some(OsStr::new("old"));
                }
                Told::In(number, _) | Told::Gone(number) => is_told |= number == itself,
                Told::Lost => {}
            };
            watcher
                .wait(Some(Duration::from_millis(50)), &mut tell)
                .unwrap();
        }
        assert!(above_is_told && is_told, "{above_is_told} {is_told}");
        drop(watcher);
        fs::remove_dir_all(room).unwrap();
    }

    /// Each lets go while there is still something to tell. What others have open meanwhile stays
    /// theirs: a system that closes too much would close it.
    #[test]
    fn many_come_and_go_while_things_happen() {
        let room = room("many");
        std::thread::scope(|threads| {
            for number in 0..4 {
                let room = room.join(format!("watched {number}"));
                threads.spawn(move || {
                    for round in 0..60 {
                        let folders = ["a", "b"].map(|name| room.join(format!("{round} {name}")));
                        let watcher = Watcher::new().unwrap();
                        for folder in &folders {
                            fs::create_dir_all(folder).unwrap();
                            watcher.add(folder).unwrap();
                            fs::write(folder.join("file"), "x").unwrap();
                        }
                        let elsewhere = room.join(format!("{round} elsewhere"));
                        // Windows has nobody move a folder that is watched.
                        let _ = fs::rename(&folders[0], elsewhere);
                    }
                });
            }
            for number in 0..2 {
                let path = room.join(format!("own {number}"));
                threads.spawn(move || {
                    for round in 0..3_000 {
                        let mine = format!("{number} {round}");
                        fs::write(&path, &mine).unwrap();
                        assert_eq!(fs::read_to_string(&path).unwrap(), mine);
                    }
                });
            }
        });
        fs::remove_dir_all(room).unwrap();
    }
}
