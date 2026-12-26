//! Snapper keeps them in `.snapshots/<number>/snapshot` of a subvolume. Timeshift keeps them in
//! `timeshift-btrfs/snapshots/<date>/@…` at the top of a btrfs file system or, when it copies
//! files, in `timeshift/snapshots/<date>/localhost` on the disk it copies to. The table of mounts
//! says which subvolume a file is in and where the top of its file system is.

use std::io;
use std::path::{Path, PathBuf};

use maia_base::mounts::{Mount, holding};
use maia_base::{files, time};
use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags, ResolveFlags, openat2, statat};

use crate::versions::{Found, Keeper, Version};

/// What a snapshot tells about itself is a few lines.
const LONGEST: u64 = 64 << 10;
/// Snapshots looked at in one place. Some hundred are many.
const MOST: usize = 10_000;

/// Every copy of `file` in the snapshots, in no order.
pub(crate) fn copies(file: &Path, mounts: &[Mount], found: &mut Found) -> Vec<Version> {
    // Without links in it: the snapshots have the folders where they really are.
    let real = file.parent().and_then(|folder| folder.canonicalize().ok());
    let Some((folder, name)) = real.zip(file.file_name()) else {
        return Vec::new();
    };
    let file = folder.join(name);
    let mut copies = Vec::new();
    if let Some(mount) = holding(mounts, &file) {
        snapper(&file, mount, &mut copies, found);
        timeshift_btrfs(&file, mount, mounts, &mut copies, found);
        timeshift_files(&file, mounts, &mut copies, found);
    }
    copies
}

/// The copy at `below` in the snapshot at `root`, when that has a plain file there. No link is
/// followed, for one in a snapshot leads out of it, back to what there is now.
fn copy(
    root: &Path,
    below: &Path,
    taken: Option<i64>,
    label: String,
    keeper: Keeper,
) -> Option<Version> {
    let folder = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let root_open = rustix::fs::openat(CWD, root, folder, Mode::empty()).ok()?;
    let within = ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS;
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let open = openat2(&root_open, below, flags, Mode::empty(), within).ok()?;
    let about = statat(&open, c"", AtFlags::EMPTY_PATH).ok()?;
    let plain = FileType::from_raw_mode(about.st_mode) == FileType::RegularFile;
    plain.then(|| Version {
        path: root.join(below),
        size: about.st_size as u64,
        modified: about.st_mtime,
        taken,
        label,
        keeper,
    })
}

fn is_denied(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied
}

/// What is in a folder of snapshots; `None` when there is no such folder. One that can't be read
/// is noted.
fn list(folder: &Path, keeper: Keeper, found: &mut Found) -> Option<Vec<PathBuf>> {
    match std::fs::read_dir(folder) {
        Ok(entries) => Some(
            entries
                .flatten()
                .take(MOST)
                .map(|entry| entry.path())
                .collect(),
        ),
        Err(error) => {
            if is_denied(&error) {
                found.lock(keeper);
            }
            None
        }
    }
}

fn name_of(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
}

/// Snapper: `.snapshots` at the top of the subvolume, which is where it is mounted or a folder
/// between that and the file.
fn snapper(file: &Path, mount: &Mount, copies: &mut Vec<Version>, found: &mut Found) {
    let above = file.ancestors().skip(1);
    for top in above.take_while(|top| top.starts_with(&mount.path)) {
        let locked = found.locked.len();
        let Some(snapshots) = list(&top.join(".snapshots"), Keeper::Snapper, found) else {
            if found.locked.len() > locked {
                return;
            }
            continue;
        };
        for one in snapshots {
            // Number 0 is what there is now.
            if name_of(&one).parse::<u64>().unwrap_or_default() == 0 {
                continue;
            }
            let root = one.join("snapshot");
            match std::fs::symlink_metadata(&root) {
                Ok(about) if about.is_dir() => found.snapshots += 1,
                Err(error) if is_denied(&error) => {
                    found.lock(Keeper::Snapper);
                    continue;
                }
                _ => continue,
            }
            let (taken, label) = snapper_says(&one);
            let below = file.strip_prefix(top).unwrap_or(file);
            copies.extend(copy(&root, below, taken, label, Keeper::Snapper));
        }
        return;
    }
}

/// When a snapshot of Snapper was taken and what it is, from its `info.xml`.
fn snapper_says(folder: &Path) -> (Option<i64>, String) {
    let text = files::read_start(&folder.join("info.xml"), LONGEST).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let field = |name: &str| {
        let (_, rest) = text.split_once(&format!("<{name}>"))?;
        let (inside, _) = rest.split_once(&format!("</{name}>"))?;
        let mut inside = inside.to_owned();
        for (code, letter) in [
            ("lt", "<"),
            ("gt", ">"),
            ("quot", "\""),
            ("apos", "'"),
            ("amp", "&"),
        ] {
            inside = inside.replace(&format!("&{code};"), letter);
        }
        Some(line(&inside)).filter(|inside| !inside.is_empty())
    };
    let taken = field("date").and_then(|date| utc(&date)).or_else(|| {
        let written = std::fs::metadata(folder).ok()?.modified().ok()?;
        Some(time::seconds(written))
    });
    let label = field("description").or_else(|| field("cleanup"));
    (taken, label.unwrap_or_default())
}

fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The six numbers of a date and a time, whatever is between them.
fn numbers(text: &str) -> Option<[i32; 6]> {
    let digits = text.split(|c: char| !c.is_ascii_digit());
    let numbers: Vec<i32> = digits
        .filter(|digits| !digits.is_empty())
        .map_while(|digits| digits.parse().ok())
        .collect();
    let numbers: [i32; 6] = numbers.get(..6)?.try_into().ok()?;
    let [year, month, day, hour, minute, second] = numbers;
    let real = (1970..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second <= 60;
    real.then_some(numbers)
}

/// "2026-10-12 08:00:01", said in UTC.
fn utc(text: &str) -> Option<i64> {
    let [year, month, day, hour, minute, second] = numbers(text)?.map(i64::from);
    // A year that begins in March has its odd day at the end.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let leap_days = year / 4 - year / 100 + year / 400;
    let days = year * 365 + leap_days + (153 * month + 2) / 5 + day - 1;
    // From the 1st of March of the year 0 to 1970.
    let days = days - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

/// A snapshot of Timeshift.
struct Dated {
    folder: PathBuf,
    taken: Option<i64>,
    label: String,
}

/// The snapshots of Timeshift in a folder. Each is called by when it was taken, in local time:
/// `2026-10-12_08-00-01`.
fn timeshift(folder: &Path, found: &mut Found) -> Vec<Dated> {
    let dated = |folder: PathBuf| {
        let [year, month, day, hour, minute, second] = numbers(name_of(&folder))?;
        let named = time::from_local(year, month, day, hour, minute, second);
        let says = files::read_start(&folder.join("info.json"), LONGEST).unwrap_or_default();
        let says: serde_json::Value = serde_json::from_slice(&says).unwrap_or_default();
        let field = |name: &str| match says.get(name) {
            Some(serde_json::Value::String(text)) => line(text),
            Some(serde_json::Value::Number(number)) => number.to_string(),
            _ => String::new(),
        };
        let comment = field("comments");
        Some(Dated {
            folder,
            taken: field("created").parse().ok().or(named),
            label: if comment.is_empty() {
                reasons(&field("tags"))
            } else {
                comment
            },
        })
    };
    let snapshots = list(folder, Keeper::Timeshift, found).unwrap_or_default();
    let snapshots: Vec<Dated> = snapshots.into_iter().filter_map(dated).collect();
    found.snapshots += snapshots.len();
    snapshots
}

/// Timeshift's letters for why a snapshot was taken, in words.
fn reasons(tags: &str) -> String {
    let word = |tag: &str| match tag {
        "O" => Some("on demand"),
        "B" => Some("boot"),
        "H" => Some("hourly"),
        "D" => Some("daily"),
        "W" => Some("weekly"),
        "M" => Some("monthly"),
        _ => None,
    };
    let words: Vec<&str> = tags.split(' ').filter_map(word).collect();
    words.join(", ")
}

/// Timeshift on btrfs keeps copies of the subvolumes at the top of the file system. They can be
/// reached only where that top is mounted.
fn timeshift_btrfs(
    file: &Path,
    mount: &Mount,
    mounts: &[Mount],
    copies: &mut Vec<Version>,
    found: &mut Found,
) {
    let (Ok(subvolume), Ok(below)) = (mount.root.strip_prefix("/"), file.strip_prefix(&mount.path))
    else {
        return;
    };
    if mount.kind != "btrfs" || subvolume.as_os_str().is_empty() {
        return;
    }
    let is_top = |other: &&Mount| other.number == mount.number && other.root == Path::new("/");
    for top in mounts.iter().filter(is_top) {
        let snapshots = timeshift(&top.path.join("timeshift-btrfs/snapshots"), found);
        let any = !snapshots.is_empty();
        for one in snapshots {
            let root = one.folder.join(subvolume);
            copies.extend(copy(&root, below, one.taken, one.label, Keeper::Timeshift));
        }
        // Mounted twice, it has the same snapshots in both places.
        if any {
            return;
        }
    }
}

/// Timeshift that copies files keeps the whole system in each snapshot, on any disk.
fn timeshift_files(file: &Path, mounts: &[Mount], copies: &mut Vec<Version>, found: &mut Found) {
    let below = file.strip_prefix("/").unwrap_or(file);
    let mut seen: Vec<&Path> = Vec::new();
    // A share may be dead, and would hold up the search.
    for mount in mounts.iter().filter(|mount| mount.is_disk) {
        if seen.contains(&&*mount.path) {
            continue;
        }
        seen.push(&mount.path);
        for one in timeshift(&mount.path.join("timeshift/snapshots"), found) {
            let root = one.folder.join("localhost");
            copies.extend(copy(&root, below, one.taken, one.label, Keeper::Timeshift));
        }
    }
}

#[cfg(test)]
mod tests;
