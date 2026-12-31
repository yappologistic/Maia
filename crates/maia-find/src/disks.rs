//! How full each disk was: a reading a day, taken when Maia starts and when a disk's folders are
//! added up, never by a clock. Once it covers a week there is a chart to draw.
//!
//! The file has a line for each reading: the day, the bytes used, the bytes there are and the
//! folder the disk is mounted at, with tabs between. These functions read and write the disk.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use maia_base::folder::About;
use maia_base::work::lock;
use maia_base::{files, mounts, paths, say, time};

/// Readings kept of each disk: a little over a year.
const KEEP: usize = 400;
/// Readings kept in all. Sticks that were put in once are not forgotten, but they end.
const KEEP_ALL: usize = 20_000;
/// The file is read back this far; a line has some fifty bytes.
const LONGEST: u64 = 8 << 20;
/// A second reading on a day counts only when this much changed. Most starts write nothing.
const MOVED: u64 = 64 << 20;
/// A record is drawn once it goes back this many days.
const WEEK: i64 = 6;
/// Days in the chart, up to today.
pub const SPAN: i64 = 30;

/// One day of a disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    /// The day, as [`time::local_day`] counts them.
    pub day: i64,
    /// Bytes in use.
    pub used: u64,
    /// Bytes there are.
    pub total: u64,
}

/// Two looks at a disk that end together must not write over each other's.
static WRITING: Mutex<()> = Mutex::new(());

/// The top of the disk that `path` is on: the highest folder above it on the same one.
pub fn top(path: &Path) -> PathBuf {
    let device = |path: &Path| About::at(path).ok().map(|about| about.id.disk);
    let path = paths::real(path).unwrap_or_else(|_| path.to_path_buf());
    let own = device(&path);
    let top = path
        .ancestors()
        .take_while(|above| own.is_some() && device(above) == own)
        .last();
    top.unwrap_or(&path).to_path_buf()
}

/// The readings with their disks. A line that makes no sense is passed over.
fn read(book: &Path) -> Vec<(Day, Vec<u8>)> {
    let text = files::read_start(book, LONGEST).unwrap_or_default();
    let reading = |line: &[u8]| {
        let mut parts = line.splitn(4, |&byte| byte == b'\t');
        let mut number = || std::str::from_utf8(parts.next()?).ok();
        let day = Day {
            day: number()?.parse().ok()?,
            used: number()?.parse().ok()?,
            total: number()?.parse().ok()?,
        };
        Some((day, parts.next()?.to_vec()))
    };
    text.split(|&byte| byte == b'\n')
        .filter_map(reading)
        .collect()
}

/// Looks how full the disk that `path` is on is, keeps that in the file at `book` and says how
/// many bytes it has and how many are free. A dead share blocks.
pub fn look(book: &Path, path: &Path) -> Option<(u64, u64)> {
    let (total, free) = mounts::space(path)?;
    let day = Day {
        day: time::local_day(time::now()),
        used: total.saturating_sub(free),
        total,
    };
    // Losing a reading costs a bar in a chart.
    let _ = note(book, &top(path), day);
    Some((total, free))
}

/// Keeps a reading of the disk mounted at `top` in the file at `book`.
pub fn note(book: &Path, top: &Path, day: Day) -> io::Result<()> {
    let disk = top.as_os_str().as_encoded_bytes();
    if disk.contains(&b'\n') || day.total == 0 {
        return Ok(());
    }
    let _writing = lock(&WRITING);
    let mut all = read(book);
    match all.iter_mut().rev().find(|(_, other)| other == disk) {
        Some((last, _)) if last.day == day.day => {
            if last.used.abs_diff(day.used) < MOVED {
                return Ok(());
            }
            *last = day;
        }
        // The clock went back.
        Some((last, _)) if last.day > day.day => return Ok(()),
        _ => all.push((day, disk.to_vec())),
    }
    let mut older = all.iter().filter(|(_, other)| other == disk).count();
    all.retain(|(_, other)| {
        let goes = other == disk && older > KEEP;
        older -= usize::from(goes);
        !goes
    });
    let mut text = Vec::new();
    for (day, disk) in all.iter().skip(all.len().saturating_sub(KEEP_ALL)) {
        write!(text, "{}\t{}\t{}\t", day.day, day.used, day.total)?;
        text.extend_from_slice(disk);
        text.push(b'\n');
    }
    files::write_whole(book, &text)
}

/// The readings of the disk mounted at `top`, the oldest first.
pub fn days(book: &Path, top: &Path) -> Vec<Day> {
    let disk = top.as_os_str().as_encoded_bytes();
    let own = read(book).into_iter().filter(|(_, other)| other == disk);
    own.map(|(day, _)| day).collect()
}

/// A bar of a [`Chart`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// Its place among the [`SPAN`] days, 0 for the first.
    pub place: usize,
    /// How high it is, from 0 to 1.
    pub height: f32,
    /// What it stands for.
    pub day: Day,
}

/// The last thirty days of a disk, between a little below the lowest reading and a little above
/// the highest, so that a few gigabytes show.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    /// The first day there is room for.
    pub first: i64,
    /// Bytes at the bottom.
    pub floor: u64,
    /// Bytes at the top.
    pub ceiling: u64,
    /// The days there are readings of.
    pub bars: Vec<Bar>,
    /// Days, and by how many bytes the use changed over them: the last week, or as much of it
    /// as there are readings of.
    pub change: Option<(i64, i64)>,
}

/// The chart of a disk today; `None` until there are three readings and the first is a week old.
pub fn chart(days: &[Day], today: i64) -> Option<Chart> {
    if days.len() < 3 || today - days.first()?.day < WEEK {
        return None;
    }
    let first = today - (SPAN - 1);
    let shown = || days.iter().filter(|day| (first..=today).contains(&day.day));
    let low = shown().map(|day| day.used).min()?;
    let high = shown().map(|day| day.used).max()?;
    let size = shown().map(|day| day.total).max()?;
    // One that hardly changes gets a two-hundredth of the disk, not its own noise.
    let spread = (high - low).max(size / 200).max(1 << 20);
    let floor = low.saturating_sub(spread / 4);
    let ceiling = high + spread / 8;
    let height = |used: u64| (used - floor) as f32 / (ceiling - floor) as f32;
    let bars = shown().map(|day| Bar {
        place: (day.day - first) as usize,
        height: height(day.used),
        day: *day,
    });
    Some(Chart {
        first,
        floor,
        ceiling,
        bars: bars.collect(),
        change: change(days, today),
    })
}

/// The change since the reading of a week ago, or the first after it when that was missed.
fn change(days: &[Day], today: i64) -> Option<(i64, i64)> {
    let week = today - 7;
    let last = days.last()?;
    let from = days
        .iter()
        .rev()
        .find(|day| day.day <= week)
        .or_else(|| days.iter().find(|day| day.day > week))?;
    let change = i64::try_from(last.used).ok()? - i64::try_from(from.used).ok()?;
    (from.day < last.day).then_some((last.day - from.day, change))
}

/// A change in words: "+3.2 GB in 7 days".
pub fn change_text((days, bytes): (i64, i64)) -> String {
    let sign = if bytes < 0 { '−' } else { '+' };
    let size = say::size(bytes.unsigned_abs());
    let days = say::count(usize::try_from(days).unwrap_or(0), "day", "days");
    format!("{sign}{size} in {days}")
}

/// The day of a bar or an axis as it is written: "18 Oct".
pub fn day_text(day: i64) -> String {
    // The middle of it, which is that day in every time zone but the oddest.
    time::format(day * 86_400 + 43_200, "%-d %b")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Tree};

    const GB: u64 = 1 << 30;

    fn day(day: i64, used: u64) -> Day {
        Day {
            day,
            used: used * GB,
            total: 100 * GB,
        }
    }

    #[test]
    fn a_disk_keeps_a_reading_a_day() {
        let tree = Tree::new();
        let book = tree.path("maia/space-history");
        let (root, data) = (Path::new("/"), Path::new("/data"));
        let note = |disk: &Path, day: Day| note(&book, disk, day).unwrap();
        note(root, day(100, 10));
        let mut little = day(100, 10);
        little.used += 1 << 20;
        note(root, little);
        assert_eq!(days(&book, root), [day(100, 10)], "a megabyte is no change");
        note(root, day(100, 11));
        assert_eq!(days(&book, root), [day(100, 11)]);
        note(data, day(100, 1));
        note(root, day(101, 12));
        note(root, day(99, 5));
        assert_eq!(
            days(&book, root),
            [day(100, 11), day(101, 12)],
            "a clock gone back"
        );
        for n in 102..520 {
            note(root, day(n, n as u64 / 10));
        }
        let kept = days(&book, root);
        assert_eq!(
            (kept.len(), kept[0].day, kept[KEEP - 1].day),
            (KEEP, 120, 519)
        );
        assert_eq!(days(&book, data), [day(100, 1)]);
        tree.file("odd", "1\t2\n\n1\tx\t3\t/\n1\t2\t3\t/a\tb\n");
        assert_eq!(days(&tree.path("odd"), Path::new("/a\tb")).len(), 1);
    }

    #[test]
    fn a_disk_is_looked_at_and_its_top_found() {
        let tree = Tree::new();
        let book = tree.path("book");
        let folder = tree.folder("a/b");
        let (total, free) = look(&book, &folder).unwrap();
        assert!(total > 0 && free <= total);
        let top = top(&folder);
        assert!(folder.starts_with(&top));
        let used = days(&book, &top)[0].used;
        assert!(used <= total);
        let whole = testing::top();
        assert_eq!(super::top(Path::new(&whole)), Path::new(&whole));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_disk_begins_where_it_is_mounted() {
        assert_eq!(top(Path::new("/proc/self")), Path::new("/proc"));
    }

    #[test]
    fn it_is_drawn_from_a_week_on() {
        let of = |days: &[(i64, u64)]| {
            let days: Vec<Day> = days.iter().map(|&(n, used)| day(n, used)).collect();
            chart(&days, 200)
        };
        assert_eq!(of(&[(190, 10), (199, 11)]), None);
        assert_eq!(of(&[(195, 10), (197, 11), (200, 12)]), None);
        let drawn = of(&[(100, 90), (194, 10), (197, 14), (200, 12)]).unwrap();
        assert_eq!(
            (drawn.first, drawn.floor, drawn.ceiling),
            (171, 9 * GB, 14 * GB + GB / 2)
        );
        let bars: Vec<(usize, f32)> = drawn
            .bars
            .iter()
            .map(|bar| (bar.place, bar.height))
            .collect();
        assert_eq!(bars, [(23, 1.0 / 5.5), (26, 5.0 / 5.5), (29, 3.0 / 5.5)]);
        // Nothing moved: a flat line, not noise.
        let flat = of(&[(190, 10), (195, 10), (200, 10)]).unwrap();
        assert!(
            flat.bars
                .iter()
                .all(|bar| bar.height > 0.0 && bar.height < 1.0)
        );
        assert!(
            of(&[(1, 10), (2, 10), (3, 10)]).is_none(),
            "nothing in the last month"
        );
    }

    #[test]
    fn the_change_is_that_of_a_week() {
        let of = |days: &[(i64, u64)]| {
            let days: Vec<Day> = days.iter().map(|&(n, used)| day(n, used)).collect();
            change(&days, 200)
        };
        let gb = GB as i64;
        assert_eq!(of(&[(191, 10), (193, 12), (200, 15)]), Some((7, 3 * gb)));
        assert_eq!(of(&[(195, 20), (200, 18)]), Some((5, -2 * gb)));
        assert_eq!(of(&[(200, 18)]), None);
        assert_eq!(
            change_text((7, 3 * gb)),
            format!("+{} in 7 days", say::size(3 * GB))
        );
        assert_eq!(
            change_text((1, -gb)),
            format!("−{} in 1 day", say::size(GB))
        );
        // As in the lists, where the day comes first.
        assert!(day_text(0).starts_with("1 "), "{}", day_text(0));
    }
}
