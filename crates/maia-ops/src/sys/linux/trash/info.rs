//! The `.trashinfo` file beside each thing in the trash: where it was and when it went.

use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use maia_base::time;

/// The largest one read. A path has 4 KB at most, three times that when every byte is escaped.
pub(super) const LARGEST: u64 = 64 << 10;

/// What the end of its name is.
pub(super) const SUFFIX: &str = ".trashinfo";

/// Its name beside something called `name`.
pub(super) fn of(name: &OsStr) -> OsString {
    let mut info = name.to_owned();
    info.push(SUFFIX);
    info
}

/// Its text for something that was at `original` until `now`. The path is written as a URL has
/// it, so that any name at all fits on its line.
pub(super) fn write(original: &Path, now: i64) -> String {
    let mut out = String::from("[Trash Info]\nPath=");
    for &byte in original.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out.push_str("\nDeletionDate=");
    out.push_str(&time::format(now, "%Y-%m-%dT%H:%M:%S"));
    out.push('\n');
    out
}

/// The path and the date in the text of one. Only the first of each counts, as the
/// specification has it.
pub(super) fn read(text: &[u8]) -> Option<(PathBuf, Option<i64>)> {
    let mut path = None;
    let mut date = None;
    for line in text.split(|&byte| byte == b'\n') {
        if let Some(value) = line.strip_prefix(b"Path=") {
            path.get_or_insert_with(|| unescape(value));
        } else if let Some(value) = line.strip_prefix(b"DeletionDate=") {
            date.get_or_insert_with(|| moment(value));
        }
    }
    let path = path.filter(|path| !path.as_os_str().is_empty())?;
    Some((path, date.flatten()))
}

fn unescape(text: &[u8]) -> PathBuf {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        let digit = |at: usize| {
            let digit = char::from(*after.get(at)?).to_digit(16)?;
            u8::try_from(digit).ok()
        };
        if byte == b'%'
            && let (Some(high), Some(low)) = (digit(0), digit(1))
        {
            out.push(high << 4 | low);
            rest = after.get(2..).unwrap_or_default();
        } else {
            out.push(byte);
        }
    }
    PathBuf::from(OsString::from_vec(out))
}

/// The moment of a local "2024-06-01T09:30:00".
fn moment(text: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(text).ok()?.trim();
    let (day, clock) = text.split_once('T')?;
    let mut day = day.splitn(3, '-');
    // A fraction of a second, or a zone, is more than the specification has; it is let be.
    let clock = clock.get(..8)?;
    let mut clock = clock.splitn(3, ':');
    let next = |of: &mut std::str::SplitN<'_, _>| -> Option<i32> {
        let part: &str = of.next()?;
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let (year, month, date) = (next(&mut day)?, next(&mut day)?, next(&mut day)?);
    let (hour, minute, second) = (next(&mut clock)?, next(&mut clock)?, next(&mut clock)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&date) || hour > 24 || minute > 59 {
        return None;
    }
    time::from_local(year, month, date, hour, minute, second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_path_comes_back_as_it_was() {
        let path = Path::new("/home/me/50% off\nnew – é").join(OsStr::from_bytes(b"\xff\xfe"));
        let text = write(&path, 1_717_227_000);
        assert_eq!(text.lines().count(), 3, "{text}");
        assert_eq!(read(text.as_bytes()), Some((path, Some(1_717_227_000))));
    }

    #[test]
    fn strange_files_are_read_as_far_as_they_go() {
        assert_eq!(
            read(b"[Trash Info]\nDeletionDate=2024-06-01T09:30:00\n"),
            None
        );
        let (path, date) = read(b"Path=/a%2\nPath=/b\nDeletionDate=yesterday").unwrap();
        assert_eq!((path.to_str(), date), (Some("/a%2"), None));
        for date in [
            "2024-13-01T00:00:00",
            "2024-01-01T0:0",
            "-1-1-1T",
            "2024-06-01T09:30:é",
        ] {
            let text = format!("Path=/a\nDeletionDate={date}");
            assert_eq!(read(text.as_bytes()).unwrap().1, None, "{date}");
        }
    }
}
