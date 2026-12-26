use std::sync::mpsc;

use super::*;
use crate::testing::{Folder, wait_for};

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

#[test]
fn a_project_is_counted_by_language() {
    let folder = Folder::new("count");
    folder.file("src/main.rs", "fn main() {\n    // hi\n    run();\n}\n");
    folder.file("src/lib.RS", "fn a() {}\n");
    folder.file("tool.py", "x = 1\n");
    folder.file("sound.c", b"\0\x01\n\x02");
    folder.file("made.js", "x\n".repeat(LARGEST as usize / 2 + 1));
    folder.file("Cargo.lock", "a = 1\n".repeat(50));
    folder.file("notes.txt", "a\nb\n");
    let pipe = folder.path().join("src/pipe.rs");
    rustix::fs::mkfifoat(rustix::fs::CWD, &pipe, rustix::fs::Mode::RWXU).unwrap();
    let names = [
        "src/main.rs",
        "src/lib.RS",
        "tool.py",
        "sound.c",
        "made.js",
        "Cargo.lock",
        "notes.txt",
        "src/pipe.rs",
        "gone.rs",
    ];
    let count = count(folder.path(), &paths(&names), &Cancel::new()).unwrap();
    let languages: Vec<_> = count
        .languages
        .iter()
        .map(|l| (l.name, l.lines, l.files))
        .collect();
    assert_eq!(languages, [("Rust", 4, 2), ("Python", 1, 1)]);
    assert!(count.lines == 5 && !count.is_part);
    assert_eq!(
        super::count(folder.path(), &paths(&["notes.txt"]), &Cancel::new()),
        None
    );
}

#[test]
fn a_huge_project_is_counted_in_part() {
    let folder = Folder::new("count-huge");
    folder.file("a.rs", "a\n");
    let count = |files| {
        count(
            folder.path(),
            &vec![PathBuf::from("a.rs"); files],
            &Cancel::new(),
        )
    };
    let whole = count(1000).unwrap();
    assert!(whole.lines == 1000 && !whole.is_part);
    let part = count(MOST_FILES + 1).unwrap();
    assert!(part.lines == MOST_FILES as u64 && part.is_part);
}

/// Going down a list of folders asks for one after another: only the last is worth counting.
#[test]
fn the_folder_shown_last_is_counted_next() {
    let folder = Folder::new("count-next");
    for name in ["a", "b", "c"] {
        folder.file(&format!("{name}/x.rs"), "x\n");
    }
    let (asked, listed) = mpsc::channel();
    let (go, wait) = mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let counter = LineCounter::new(
        move |folder, cancel| {
            asked.send(folder.to_owned()).unwrap();
            while !cancel.is_cancelled() && lock(&wait).try_recv().is_err() {
                std::thread::yield_now();
            }
            Some(vec!["x.rs".into()])
        },
        Wake::none(),
    );
    let [a, b, c] = ["a", "b", "c"].map(|name| folder.path().join(name));
    let ten = Duration::from_secs(10);
    counter.show(&a);
    assert_eq!(listed.recv_timeout(ten).unwrap(), a);
    counter.show(&b);
    counter.show(&c);
    // It may have got to b before c was asked for.
    let mut next = listed.recv_timeout(ten).unwrap();
    if next == b {
        next = listed.recv_timeout(ten).unwrap();
    }
    assert_eq!(next, c);
    go.send(()).unwrap();
    let count = wait_for("the count", || counter.count(&c));
    assert_eq!(count.lines, 1);
    assert_eq!((counter.count(&a), counter.count(&b)), (None, None));
    // It is still fresh.
    counter.show(&c);
    assert!(listed.recv_timeout(Duration::from_millis(50)).is_err());
}
