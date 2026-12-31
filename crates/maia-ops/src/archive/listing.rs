//! What is in an archive, as its programs print it, made into something that can be walked like a
//! folder. The programs' words are as little to be trusted as the archive.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use maia_base::names::from_bytes;
use maia_base::time;
use memchr::memmem;

use crate::sys::archives::printed;

/// The letters of all the folders that are listed though they are there only as part of a longer
/// path.
const MOST_IMPLIED: usize = 64 << 20;

/// Something in an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Where, from the archive's top.
    pub path: PathBuf,
    /// Whether it is a folder.
    pub folder: bool,
    /// Whether it is a symbolic link.
    pub link: bool,
    /// Its length once unpacked, when that is known.
    pub size: Option<u64>,
    /// When it was last changed, when that is known.
    pub modified: Option<SystemTime>,
    /// Its bytes are stored with this one, which has another name.
    pub(super) same_as: Option<PathBuf>,
    /// Stored as "./name": its programs know it only by that.
    pub(super) dot: bool,
}

/// Everything in an archive, each path once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// Sorted by the folder they are in, then by name, so that each folder is one run.
    items: Vec<Item>,
}

fn folder_and_name(path: &Path) -> (&[u8], &[u8]) {
    let folder = path.parent().unwrap_or(Path::new(""));
    let name = path.file_name().unwrap_or_default();
    (
        folder.as_os_str().as_encoded_bytes(),
        name.as_encoded_bytes(),
    )
}

/// `path` with the same between its names as those of the items have.
fn as_items_have_it(path: &Path) -> PathBuf {
    path.components().collect()
}

impl Listing {
    /// The items, with the folders that are there only as part of a longer path: many zips have
    /// no entry for them. Of two with one path the later counts, as when it is unpacked.
    pub(super) fn new(mut items: Vec<Item>) -> Self {
        // A name of a few thousand folders costs the archive little and us every one of them.
        let mut room = MOST_IMPLIED;
        let mut have: HashSet<PathBuf> = items.iter().map(|item| item.path.clone()).collect();
        let dot = items.iter().any(|item| item.dot);
        let mut implied = Vec::new();
        for item in &items {
            let mut above = item.path.parent();
            while let Some(folder) = above.filter(|above| !above.as_os_str().is_empty()) {
                let length = folder.as_os_str().len();
                if length > room || !have.insert(folder.to_path_buf()) {
                    break;
                }
                room -= length;
                implied.push(folder.to_path_buf());
                above = folder.parent();
            }
        }
        items.extend(implied.into_iter().map(|path| Item {
            path,
            folder: true,
            link: false,
            size: None,
            modified: None,
            same_as: None,
            dot,
        }));
        items.reverse();
        items.sort_by(|a, b| folder_and_name(&a.path).cmp(&folder_and_name(&b.path)));
        items.dedup_by(|later, kept| later.path == kept.path);
        Self { items }
    }

    /// Everything, folder by folder.
    pub fn all(&self) -> &[Item] {
        &self.items
    }

    /// What is at `path`.
    pub fn get(&self, path: &Path) -> Option<&Item> {
        let path = as_items_have_it(path);
        let wanted = folder_and_name(&path);
        let at = self
            .items
            .binary_search_by(|item| folder_and_name(&item.path).cmp(&wanted));
        self.items.get(at.ok()?)
    }

    /// What is directly in the folder `path`, sorted by the bytes of its names; the empty path is
    /// the top.
    pub fn folder(&self, path: &Path) -> &[Item] {
        let path = as_items_have_it(path);
        let wanted = path.as_os_str().as_encoded_bytes();
        let folder = |item: &Item| folder_and_name(&item.path).0.cmp(wanted);
        let start = self.items.partition_point(|item| folder(item).is_lt());
        let end = self.items.partition_point(|item| folder(item).is_le());
        self.items.get(start..end).unwrap_or_default()
    }

    /// Whether `path` is a folder in it, the top included.
    pub fn is_folder(&self, path: &Path) -> bool {
        path.as_os_str().is_empty() || self.get(path).is_some_and(|item| item.folder)
    }
}

/// Paths and all that is in them. For asking about each thing in an archive, of which there may be a
/// hundred thousand, while as many are chosen.
#[derive(Default)]
pub(super) struct Within<'a> {
    paths: HashSet<&'a Path>,
    /// The letters of the longest. Of a name of thousands of folders only the first few are looked
    /// up then.
    longest: usize,
}

impl<'a> Within<'a> {
    pub(super) fn new(paths: &'a [PathBuf]) -> Self {
        let mut all = Self::default();
        for path in paths {
            all.add(path);
        }
        all
    }

    pub(super) fn add(&mut self, path: &'a Path) {
        self.longest = self.longest.max(path.as_os_str().len());
        self.paths.insert(path);
    }

    /// Whether `path`, as an item has it, is one of them or in one of them.
    pub(super) fn has(&self, path: &Path) -> bool {
        path.ancestors()
            .filter(|above| above.as_os_str().len() <= self.longest)
            .any(|above| self.paths.contains(above))
    }
}

/// A stored name as a path from the top, and whether it began with "./". `None` for one that
/// would lead out of the archive: shown below the archive's own path, "/etc/passwd" or "../x"
/// would name real files.
pub(super) fn inside(name: &[u8]) -> Option<(PathBuf, bool)> {
    let mut path = PathBuf::new();
    for part in Path::new(&from_bytes(name.to_vec())).components() {
        match part {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            Component::RootDir | Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    (!path.as_os_str().is_empty()).then(|| (path, name.starts_with(b"./")))
}

/// The output of `bsdtar -tvf` in the C locale, seen at `now`.
pub(super) fn of_bsdtar(out: &[u8], now: SystemTime) -> Listing {
    let out = printed(out);
    let lines = out.split(|&byte| byte == b'\n');
    Listing::new(lines.filter_map(|line| bsdtar_line(line, now)).collect())
}

/// "-rw-r--r--  0 ann  staff  6 Oct 14 22:57 a/b.txt"
fn bsdtar_line(line: &[u8], now: SystemTime) -> Option<Item> {
    let mut fields: [&str; 8] = [""; 8];
    let mut rest = line;
    for field in &mut fields {
        let start = rest.iter().position(|&byte| byte != b' ')?;
        let from = rest.get(start..)?;
        let end = memchr::memchr(b' ', from)?;
        *field = std::str::from_utf8(from.get(..end)?).unwrap_or_default();
        rest = from.get(end..)?;
    }
    let [kind, _, _, _, size, month, day, year] = fields;
    let kind = kind.as_bytes().first().filter(|_| kind.len() >= 10)?;
    let name = rest.strip_prefix(b" ")?;
    // A device has two numbers where others have a size.
    let (name, after) = match kind {
        b'l' => cut(name, b" -> "),
        b'h' => cut(name, b" link to "),
        _ => (name, None),
    };
    let (path, dot) = inside(&unescape(name))?;
    let same_as = after.filter(|_| *kind == b'h');
    Some(Item {
        path,
        folder: *kind == b'd',
        link: *kind == b'l',
        // One that is stored with another has none of its own.
        size: size.parse().ok().filter(|_| *kind == b'-'),
        modified: when(month, day, year, now),
        same_as: same_as.and_then(|other| Some(inside(&unescape(other))?.0)),
        dot,
    })
}

fn cut<'a>(text: &'a [u8], at: &[u8]) -> (&'a [u8], Option<&'a [u8]>) {
    match memmem::find(text, at) {
        Some(found) => (
            text.get(..found).unwrap_or(text),
            text.get(found + at.len()..),
        ),
        None => (text, None),
    }
}

/// What bsdtar escapes in names it prints: a backslash, control characters by their letter, and
/// anything else that is not text in octal.
fn unescape(name: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len());
    let mut rest = name;
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        let Some((&letter, further)) = after.split_first().filter(|_| byte == b'\\') else {
            out.push(byte);
            continue;
        };
        let plain = match letter {
            b'\\' => Some(b'\\'),
            b'a' => Some(7),
            b'b' => Some(8),
            b't' => Some(b'\t'),
            b'n' => Some(b'\n'),
            b'v' => Some(11),
            b'f' => Some(12),
            b'r' => Some(b'\r'),
            _ => None,
        };
        if let Some(plain) = plain {
            out.push(plain);
            rest = further;
            continue;
        }
        let digits = after.get(..3).and_then(|d| std::str::from_utf8(d).ok());
        if let Some(octal) = digits.and_then(|digits| u8::from_str_radix(digits, 8).ok()) {
            out.push(octal);
            rest = after.get(3..).unwrap_or_default();
        } else {
            out.push(byte);
        }
    }
    out
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// "Oct", "14" and "22:57", which is within the last months or the next, or "2020".
fn when(month: &str, day: &str, year: &str, now: SystemTime) -> Option<SystemTime> {
    let month = MONTHS.iter().position(|known| *known == month)? + 1;
    let month = i32::try_from(month).ok()?;
    let day: i32 = day.parse().ok().filter(|day| (1..=31).contains(day))?;
    let Some((hour, minute)) = year.split_once(':') else {
        let year = year.parse().ok()?;
        return time::from_local(year, month, day, 0, 0, 0).map(time::from_seconds);
    };
    let (hour, minute) = (hour.parse().ok()?, minute.parse().ok()?);
    let now = time::seconds(now);
    let this_year = time::local(now).year;
    // bsdtar leaves the year out for half a year back and as far ahead.
    let near = |year: i32| {
        let at = time::from_local(year, month, day, hour, minute, 0)?;
        Some((at.abs_diff(now), at))
    };
    let years = [this_year, this_year - 1, this_year + 1];
    let nearest = years.into_iter().filter_map(near).min();
    nearest.map(|(_, at)| time::from_seconds(at))
}

/// One block of `7z l -slt`: "Path = a/b.txt" and so on.
struct Block<'a>(&'a [u8]);

impl<'a> Block<'a> {
    fn field(&self, name: &str) -> Option<&'a [u8]> {
        let mut lines = self.0.split(|&byte| byte == b'\n');
        lines.find_map(|line| line.strip_prefix(name.as_bytes())?.strip_prefix(b" = "))
    }

    fn number(&self, name: &str) -> Option<u64> {
        std::str::from_utf8(self.field(name)?).ok()?.parse().ok()
    }

    fn is_folder(&self) -> bool {
        let attributes = self.field("Attributes").unwrap_or_default();
        attributes.starts_with(b"D")
            || self.permissions().starts_with(b"d")
            || self.field("Folder") == Some(b"+")
    }

    /// The Unix ones, "drwxr-xr-x", after the others.
    fn permissions(&self) -> &'a [u8] {
        let attributes = self.field("Attributes").unwrap_or_default();
        attributes
            .split(|&byte| byte == b' ')
            .nth(1)
            .unwrap_or_default()
    }
}

fn blocks(out: &[u8]) -> impl Iterator<Item = Block<'_>> {
    let mut rest = Some(out);
    std::iter::from_fn(move || {
        let (block, after) = cut(rest?, b"\n\n");
        rest = after;
        Some(Block(block))
    })
}

/// The output of `7z l -slt -ba`.
pub(super) fn of_seven(out: &[u8]) -> Listing {
    let item = |block: Block<'_>| {
        let (path, dot) = inside(block.field("Path")?)?;
        let folder = block.is_folder();
        Some(Item {
            path,
            folder,
            link: block.permissions().starts_with(b"l"),
            size: block.number("Size").filter(|_| !folder),
            modified: block.field("Modified").and_then(seven_time),
            same_as: None,
            dot,
        })
    };
    Listing::new(blocks(&printed(out)).filter_map(item).collect())
}

/// "2026-10-15 19:19:57.7941810", on the local clock.
fn seven_time(text: &[u8]) -> Option<SystemTime> {
    let text = std::str::from_utf8(text).ok()?;
    let mut numbers = text
        .split(['-', ' ', ':', '.'])
        .map_while(|number| number.parse::<i32>().ok());
    let mut next = || numbers.next();
    let (year, month, day, hour, minute, second) =
        (next()?, next()?, next()?, next()?, next()?, next()?);
    time::from_local(year, month, day, hour, minute, second).map(time::from_seconds)
}

/// Whether any file in a `7z l -slt -ba` is locked, and the smallest of those, to try a password
/// on.
pub(super) fn locked_in(out: &[u8]) -> Option<OsString> {
    let out = printed(out);
    let locked =
        blocks(&out).filter(|block| block.field("Encrypted") == Some(b"+") && !block.is_folder());
    let smallest = locked.min_by_key(|block| block.number("Size").unwrap_or(0))?;
    Some(from_bytes(smallest.field("Path")?.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i32, month: i32, day: i32, hour: i32, minute: i32) -> SystemTime {
        time::from_seconds(time::from_local(year, month, day, hour, minute, 0).unwrap())
    }

    fn names(items: &[Item]) -> Vec<String> {
        let parts = |item: &Item| {
            let parts = item.path.iter().map(|part| part.to_string_lossy());
            parts.collect::<Vec<_>>().join("/")
        };
        items.iter().map(parts).collect()
    }

    #[test]
    fn what_is_within_is_what_one_of_them_leads_to() {
        maia_testkit::cases(300, |dice| {
            let mut path = |longest: usize| {
                let parts = 1 + dice.below(longest);
                let parts = (0..parts).map(|_| ["a", "ab", "b", "é"][dice.below(4)]);
                // As the person's side may have it: with a slash too many.
                parts.collect::<Vec<_>>().join(["/", "//"][dice.below(2)])
            };
            let chosen: Vec<PathBuf> = (0..4).map(|_| path(3).into()).collect();
            let within = Within::new(&chosen);
            for _ in 0..8 {
                let item = as_items_have_it(Path::new(&path(5)));
                let simple = chosen.iter().any(|above| item.starts_with(above));
                assert_eq!(
                    within.has(&item),
                    simple,
                    "{} in {chosen:?}",
                    item.display()
                );
            }
        });
        assert!(!Within::new(&[]).has(Path::new("a")));
    }

    #[test]
    fn a_name_of_very_many_folders_does_not_fill_the_memory() {
        let item = |at: usize| Item {
            path: format!("{at}/{}x", "a/".repeat(30_000)).into(),
            folder: false,
            link: false,
            size: None,
            modified: None,
            same_as: None,
            dot: false,
        };
        let listing = Listing::new((0..2).map(item).collect());
        let letters = |item: &Item| item.path.as_os_str().len();
        let all: usize = listing.all().iter().map(letters).sum();
        assert!(all <= MOST_IMPLIED + 2 * 61_000, "{all}");
    }

    #[test]
    fn bsdtar_lines_become_a_tree() {
        let out = b"\
drwxr-xr-x  0 ann staff       0 Oct 14 22:57 docs/
-rw-r--r--  0 ann staff    1234 Oct 14 22:57 docs/a  b.txt
-rw-r--r--  0 0      0          5 Mar  5  2020 deep/er/x.txt
lrwxrwxrwx  0 ann staff       0 Dec 30 10:00 link -> docs/a -> b
hrw-r--r--  0 ann staff       0 Oct 14 22:57 twin link to docs/a  b.txt
-rw-r--r--  0 ann staff       9 Oct 14 22:57 a^b\\303\\251\\n\\377
crw-r--r--  0 ann staff     1,3 Oct 14 22:57 null
nonsense
-rw-r--r--  0 ann staff       7 Oct 14 22:57 docs/a  b.txt
";
        let now = at(2027, 1, 2, 12, 0);
        let listing = of_bsdtar(out, now);
        assert_eq!(unescape(br"a\\b\303\t"), b"a\\b\xc3\t");
        let odd = from_bytes(b"a^b\xc3\xa9\n\xff".to_vec());
        let top = [
            "a^b\u{e9}\n\u{fffd}",
            "deep",
            "docs",
            "link",
            "null",
            "twin",
        ];
        assert_eq!(names(listing.folder(Path::new(""))), top);
        assert_eq!(names(listing.folder(Path::new("deep"))), ["deep/er"]);
        assert!(listing.is_folder(Path::new("deep/er")) && listing.is_folder(Path::new("")));
        assert!(
            !listing.is_folder(Path::new("link")) && listing.folder(Path::new("no")).is_empty()
        );
        let get = |path: &str| listing.get(Path::new(path)).unwrap();
        let twice = get("docs/a  b.txt");
        assert_eq!(
            (twice.size, twice.folder),
            (Some(7), false),
            "the later one counts"
        );
        assert_eq!(
            twice.modified,
            Some(at(2026, 10, 14, 22, 57)),
            "last year's autumn"
        );
        assert_eq!(get("deep/er/x.txt").modified, Some(at(2020, 3, 5, 0, 0)));
        assert!(get("link").link && get("link").size.is_none());
        assert_eq!(
            get("twin").same_as.as_deref(),
            Some(Path::new("docs/a  b.txt"))
        );
        assert_eq!(listing.get(Path::new(&odd)).unwrap().size, Some(9));
        assert_eq!(listing.all().len(), 9);
    }

    #[test]
    fn a_new_years_archive_is_from_next_year() {
        let line = b"-rw-r--r--  0 a a 1 Jan  1 00:05 x\n";
        let listing = of_bsdtar(line, at(2026, 12, 31, 23, 0));
        assert_eq!(listing.all()[0].modified, Some(at(2027, 1, 1, 0, 5)));
    }

    #[test]
    fn names_that_lead_out_are_not_listed() {
        let line = |name: &str| format!("-rw-r--r--  0 a a 1 Jan  1 2020 {name}\n");
        let odd = [
            "/etc/passwd",
            "../up",
            "a/../../up",
            "./",
            ".",
            "",
            "./ok/./x",
            "in//side/",
        ];
        let out: String = odd.into_iter().map(line).collect();
        let listing = of_bsdtar(out.as_bytes(), SystemTime::now());
        assert_eq!(names(listing.all()), ["in", "ok", "in/side", "ok/x"]);
        assert!(listing.get(Path::new("ok/x")).unwrap().dot);
        let seven = of_seven(b"Path = ../x\nSize = 1\n\nPath = /y\n\nPath = z\nSize = 2\n");
        assert_eq!(names(seven.all()), ["z"]);
    }

    #[test]
    fn blocks_of_7z_become_a_tree() {
        let out = b"\
Path = d
Attributes = D drwxr-xr-x
Encrypted = -

Path = d/notes = x.txt
Size = 60
Modified = 2026-10-15 19:19:57.7941810
Attributes = A -rw-r--r--
Encrypted = +

Path = d/small
Size = 6
Encrypted = +

Path = l
Size = 3
Attributes = A lrwxrwxrwx
Encrypted = -
";
        let listing = of_seven(out);
        assert_eq!(
            names(listing.folder(Path::new("d"))),
            ["d/notes = x.txt", "d/small"]
        );
        let notes = listing.get(Path::new("d/notes = x.txt")).unwrap();
        let seconds = time::from_seconds(time::seconds(at(2026, 10, 15, 19, 19)) + 57);
        assert_eq!((notes.size, notes.modified), (Some(60), Some(seconds)));
        assert!(listing.get(Path::new("l")).unwrap().link);
        assert!(listing.is_folder(Path::new("d")));
        assert_eq!(locked_in(out), Some("d/small".into()));
        assert_eq!(locked_in(b"Path = x\nEncrypted = -\n"), None);
    }

    #[test]
    fn anything_a_program_says_is_survived() {
        let mut seed = 7_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            seed >> 16
        };
        let words: [&[u8]; 14] = [
            b" ",
            b"\n",
            b"-rw-r--r--",
            b"\\",
            b"\\30",
            b"Path = ",
            b"Oct 14 22:57 ",
            b"/",
            b"..",
            b"\xff",
            b" -> ",
            b"Size = 9999999999999999999999",
            b"99999999999 ",
            b"\n\n",
        ];
        for _ in 0..20_000 {
            let mut out = Vec::new();
            for _ in 0..next() % 24 {
                out.extend_from_slice(words[next() as usize % words.len()]);
            }
            for listing in [of_bsdtar(&out, SystemTime::now()), of_seven(&out)] {
                assert!(listing.all().iter().all(|item| {
                    let normal = |part| matches!(part, Component::Normal(_));
                    item.path.components().all(normal)
                }));
            }
            let _ = locked_in(&out);
        }
    }
}
