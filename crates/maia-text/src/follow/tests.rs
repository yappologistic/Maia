use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use super::*;
use crate::testing::{Folder, wait_for};

fn follow(path: &Path, known: Option<Known>) -> Follower {
    Follower::start(path, Encoding::Utf8, known, Wake::none()).unwrap()
}

/// What was read of a file up to now.
fn known(path: &Path) -> Known {
    let stamp = Stamp::at(path).unwrap();
    let end = stamp.size();
    Known { stamp, end }
}

fn append(path: &Path, text: &str) {
    OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
}

/// Waits until this came, in however many parts.
fn expect(follower: &Follower, is_new: bool, text: &str) {
    let mut news = News::default();
    wait_for(text, || {
        if let Some(more) = follower.take() {
            if more.is_new_start {
                news = more;
            } else {
                news.bytes.extend(more.bytes);
            }
        }
        (news.bytes == text.as_bytes() && news.is_new_start == is_new).then_some(())
    });
}

#[test]
fn what_is_written_comes_in() {
    let folder = Folder::new("follow");
    let path = folder.file("app.log", "one\ntwo\n");
    let follower = follow(&path, Some(known(&path)));
    append(&path, "three\nfou");
    expect(&follower, false, "three\nfou");
    append(&path, "r\n");
    expect(&follower, false, "r\n");
    folder.file("other.log", "nobody asked\n");
    // Cut, and written anew.
    fs::write(&path, "fresh\n").unwrap();
    expect(&follower, true, "fresh\n");
    // Another file by its name.
    fs::rename(&path, folder.path().join("app.log.1")).unwrap();
    fs::write(&path, "another, and longer than before\n").unwrap();
    expect(&follower, true, "another, and longer than before\n");
    append(&path, "more\n");
    expect(&follower, false, "more\n");
    fs::remove_file(&path).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(follower.take(), None, "gone, its last lines stay");
    fs::write(&path, "back\n").unwrap();
    expect(&follower, true, "back\n");
}

/// It was replaced between the first look and the start: by a longer one, which only its inode
/// tells.
#[test]
fn a_file_replaced_before_it_was_followed_is_read_anew() {
    let folder = Folder::new("follow-replaced");
    let path = folder.file("app.log", "one\n");
    let before = known(&path);
    fs::rename(&path, folder.path().join("old")).unwrap();
    fs::write(&path, "one\nand more\n").unwrap();
    expect(&follow(&path, Some(before)), true, "one\nand more\n");
}

/// Logs are often reached by a link to the one of today, in another folder.
#[test]
fn links_are_followed_to_where_they_lead() {
    let folder = Folder::new("follow-link");
    let monday = folder.file("days/monday", "a\n");
    let tuesday = folder.file("days/tuesday", "tuesday\n");
    let link = folder.at("today");
    std::os::unix::fs::symlink(&monday, &link).unwrap();
    let follower = follow(&link, Some(known(&link)));
    append(&monday, "b\n");
    expect(&follower, false, "b\n");
    // The file is replaced where it is, which says nothing in the folder of the link.
    fs::rename(&monday, folder.path().join("days/old")).unwrap();
    fs::write(&monday, "c\n").unwrap();
    expect(&follower, true, "c\n");
    append(&monday, "d\n");
    expect(&follower, false, "d\n");
    let next = folder.path().join("next");
    std::os::unix::fs::symlink(&tuesday, &next).unwrap();
    fs::rename(&next, &link).unwrap();
    expect(&follower, true, "tuesday\n");
    append(&tuesday, "e\n");
    expect(&follower, false, "e\n");
}

#[test]
fn a_long_file_is_read_from_near_its_end() {
    let folder = Folder::new("follow-long");
    let line = "0123456789abcde\n";
    let path = folder.file("long.log", line.repeat(200_000));
    let follower = follow(&path, None);
    let news = wait_for("its end", || follower.take());
    assert!(news.is_new_start && news.bytes.len() == TAIL as usize - line.len());
    // More at once than anybody reads.
    append(&path, &line.repeat(MOST_WAITING / line.len() + 1));
    let news = wait_for("the end of what was written", || follower.take());
    assert!(news.is_new_start && news.bytes.starts_with(line.as_bytes()));
    assert!(news.bytes.len() < MOST_WAITING);
}

#[test]
fn what_nobody_takes_does_not_pile_up() {
    let news = Arc::new(Mutex::new(None));
    let worker = Worker {
        encoding: Encoding::Utf8,
        known: None,
        news: Arc::clone(&news),
        wake: Wake::none(),
    };
    let part = "0123456789\n".repeat(100_000);
    for _ in 0..20 {
        worker.give(News {
            is_new_start: false,
            bytes: part.clone().into_bytes(),
        });
    }
    let waiting = lock(&news).take().unwrap();
    assert!(waiting.is_new_start && waiting.bytes.starts_with(b"0123456789\n"));
    assert!((MOST_WAITING - 20..=MOST_WAITING).contains(&waiting.bytes.len()));
}

#[test]
fn nothing_goes_on_after_the_end() {
    let folder = Folder::new("follow-end");
    let path = folder.file("app.log", "");
    let pipe: PathBuf = folder.path().join("pipe");
    rustix::fs::mkfifoat(rustix::fs::CWD, &pipe, rustix::fs::Mode::RWXU).unwrap();
    for path in [&path, &pipe, &folder.path().join("none/such")] {
        let follower = follow(path, None);
        let news = Arc::clone(&follower.news);
        drop(follower);
        wait_for("the thread to end", || {
            (Arc::strong_count(&news) == 1).then_some(())
        });
    }
}

#[test]
fn a_log_keeps_its_newest_lines() {
    let mut log = Log::new(Lines::new("one\ntw"), Encoding::Utf8);
    let news = |is_new_start, text: &str| News {
        is_new_start,
        bytes: text.as_bytes().to_vec(),
    };
    assert_eq!(
        log.add(&news(false, "o\nthree\n")),
        Change::Added { dropped: 0 }
    );
    assert_eq!(log.lines().text(), "one\ntwo\nthree\n");
    let dropped = MOST_LINES + 3 - MOST_LINES * 3 / 4;
    assert_eq!(
        log.add(&news(false, &"x\n".repeat(MOST_LINES))),
        Change::Added { dropped }
    );
    assert_eq!(log.lines().len(), MOST_LINES * 3 / 4);
    assert_eq!(log.add(&news(true, "\u{feff}new\n")), Change::Started);
    assert_eq!(log.lines().text(), "new\n");
    let long = "y".repeat(999) + "\n";
    let before = log.lines().len() + MOST_BYTES / 1000 + 1;
    let Change::Added { dropped } = log.add(&news(false, &long.repeat(MOST_BYTES / 1000 + 1)))
    else {
        panic!("it goes on");
    };
    assert_eq!(log.lines().len(), before - dropped);
    assert!((MOST_BYTES * 3 / 4 - 1000..=MOST_BYTES * 3 / 4).contains(&log.lines().text().len()));
}

#[test]
fn a_filter_keeps_up_with_its_log() {
    let news = |text: &str| News {
        is_new_start: false,
        bytes: text.into(),
    };
    let mut log = Log::new(Lines::new("Error a\nfine\nan err"), Encoding::Utf8);
    let mut filter = Filter::default();
    let shown = |filter: &Filter| {
        let places = filter.len().unwrap_or_default();
        (0..places)
            .filter_map(|place| filter.line(place))
            .collect::<Vec<_>>()
    };
    filter.update(Change::Started, log.lines());
    assert!(filter.is_empty() && filter.len().is_none());
    filter.set_query(" error ", log.lines());
    assert_eq!((filter.query(), shown(&filter)), ("error", vec![0]));
    // A line that was not whole has it now, and is not there twice.
    for text in ["or", "s\n", "ERROR\nfine\n"] {
        let change = log.add(&news(text));
        filter.update(change, log.lines());
    }
    assert_eq!(shown(&filter), [0, 2, 3]);
    // Lines that are gone take their numbers with them.
    let before = log.lines().clone();
    let mut later = before.clone();
    later.drop_first(1);
    later.append("no\nerror");
    filter.update(Change::Added { dropped: 1 }, &later);
    assert_eq!(shown(&filter), [1, 2, 5]);
    filter.update(Change::Started, &Lines::new("x\nerror\n"));
    assert_eq!(shown(&filter), [1]);
    filter.set_query("", &before);
    assert!(filter.is_empty());
}
