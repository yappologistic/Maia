use std::borrow::Cow;
use std::cmp::Reverse;
use std::ops::Range;
use std::path::{MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path};
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use maia_base::folder::Kind;
use maia_base::work::{Cancel, lock};
use maia_base::{names, paths};
use maia_fs::fuzzy::{Gauge, Needle, Scratch};
use maia_fs::walk::{Folder, Options, on_virtual};

use super::{MAX_FILES, SHOWN};
use crate::builds::skip_in;
use crate::gather::gather;
use crate::parallel;
use crate::project::{self, Git};

/// What stands between the names of a path.
const LINE: u8 = MAIN_SEPARATOR as u8;

/// Paths looked at by one thread before it takes more.
const SHARE: usize = 2048;

/// What a match in the file's own name is worth over one in its folders.
const OWN: i32 = 1000;
/// With no more letters than this, the worst match in a name is worth more than the best one in
/// the folders.
const FEW: usize = 14;

/// Paths from a project's top, in the order of their bytes.
#[derive(Debug, Default)]
pub(super) struct Paths {
    text: Vec<u8>,
    ends: Vec<u32>,
    /// Where each file's own name begins, and how many folders are before it.
    names: Vec<(u32, u32)>,
    /// For each path the letters it has, one bit each: most don't have all that are asked for.
    letters: Vec<u64>,
}

/// A question, in which `/` stands between names on every system.
fn typed(query: &str) -> Cow<'_, str> {
    if LINE == b'/' {
        query.into()
    } else {
        query.replace('/', MAIN_SEPARATOR_STR).into()
    }
}

/// Everything that matched a question.
#[derive(Debug)]
pub(super) struct Matches {
    query: String,
    places: Vec<u32>,
}

/// The letters of a text. Those that are not ASCII could be any in small letters, so a text with
/// one is taken to have them all.
fn letters(text: &[u8]) -> u64 {
    text.iter().fold(0, |all, byte| {
        all | match byte.to_ascii_lowercase() {
            letter @ b'a'..=b'z' => 1 << (letter - b'a'),
            digit @ b'0'..=b'9' => 1 << (26 + digit - b'0'),
            b'_' => 1 << 36,
            b'-' => 1 << 37,
            b'.' => 1 << 38,
            LINE => 1 << 39,
            other if other.is_ascii() => 1 << 40,
            _ => u64::MAX,
        }
    })
}

impl Paths {
    /// The files of the project at `root`: git's when it is the top of a repository.
    pub(super) fn list(root: &Path, home: &Path, git: Option<&Git>, cancel: &Cancel) -> Self {
        if on_virtual(root) {
            return Self::default();
        }
        if let Some(git) = git
            && project::git_root(root, home).as_deref() == Some(root)
        {
            let ask = [
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
            ];
            if let Ok(out) = git(root, &ask, cancel) {
                return Self::new(paths::separated(out).split(|&byte| byte == 0));
            }
        }
        Self::walk(root, cancel)
    }

    fn new<'a>(paths: impl Iterator<Item = &'a [u8]>) -> Self {
        let inside = |path: &&[u8]| {
            !path.is_empty()
                && path.first() != Some(&LINE)
                && !path.split(|&byte| byte == LINE).any(|part| part == b"..")
                // The letter of a drive.
                && (LINE == b'/' || !path.contains(&b':'))
        };
        let mut paths: Vec<&[u8]> = paths.filter(inside).take(MAX_FILES).collect();
        // Mostly in order already, tracked files and then new ones.
        paths.sort();
        // A file in conflict is listed once for each of its versions.
        paths.dedup();
        let mut out = Self::default();
        for path in paths {
            let name = memchr::memrchr(LINE, path).map_or(0, |at| at + 1);
            let start = u32::try_from(out.text.len() + name).unwrap_or(u32::MAX);
            let depth = memchr::memchr_iter(LINE, path).count();
            out.text.extend_from_slice(path);
            let Ok(end) = u32::try_from(out.text.len()) else {
                break;
            };
            out.ends.push(end);
            out.names.push((start, depth as u32));
            out.letters.push(letters(path));
        }
        out
    }

    fn walk(root: &Path, cancel: &Cancel) -> Self {
        let options = Options {
            hidden: false,
            other_disks: false,
            threads: 0,
        };
        let choose = |folder: &mut Folder<'_>, (): &(), wanted: &mut Vec<usize>| {
            skip_in(folder);
            let names = folder.names;
            wanted.extend(
                (0..names.len())
                    .filter(|&at| names.what(at) != Kind::Folder && !names.is_private(at)),
            );
        };
        let Ok(files) = gather(root, &options, cancel, (), choose) else {
            return Self::default();
        };
        let mut all = Vec::new();
        let mut ends = Vec::new();
        for at in 0..files.len() {
            let folder = files.folder(at).strip_prefix(root).unwrap_or(Path::new(""));
            all.extend_from_slice(folder.as_os_str().as_encoded_bytes());
            if !folder.as_os_str().is_empty() {
                all.push(LINE);
            }
            all.extend_from_slice(files.name(at));
            ends.push(all.len());
        }
        let mut from = 0;
        Self::new(ends.iter().map(|&end| {
            let path = all.get(from..end).unwrap_or_default();
            from = end;
            path
        }))
    }

    pub(super) fn len(&self) -> usize {
        self.ends.len()
    }

    fn bytes(&self, place: u32) -> &[u8] {
        let place = place as usize;
        let start = place
            .checked_sub(1)
            .and_then(|before| self.ends.get(before));
        let start = start.map_or(0, |&end| end as usize);
        let end = self.ends.get(place).map_or(start, |&end| end as usize);
        self.text.get(start..end).unwrap_or_default()
    }

    pub(super) fn get(&self, place: u32) -> &Path {
        names::borrowed(self.bytes(place)).map_or(Path::new(""), Path::new)
    }

    /// The place of a path, if it is there.
    pub(super) fn find(&self, path: &Path) -> Option<u32> {
        let wanted = path.as_os_str().as_encoded_bytes();
        let mut range: Range<usize> = 0..self.len();
        while !range.is_empty() {
            let middle = range.start.midpoint(range.end);
            match self.bytes(middle as u32).cmp(wanted) {
                std::cmp::Ordering::Equal => return u32::try_from(middle).ok(),
                std::cmp::Ordering::Less => range.start = middle + 1,
                std::cmp::Ordering::Greater => range.end = middle,
            }
        }
        None
    }

    /// Every match for `query`, and the places of the best [`SHOWN`], best first: letters in the
    /// file's own name count for more than letters in its folders. `None` when it was called
    /// off. `before` are the matches of a question before this one.
    pub(super) fn rank(
        &self,
        query: &str,
        before: Option<&Matches>,
        cancel: &Cancel,
    ) -> Option<(Matches, Vec<u32>)> {
        let query = &*typed(query);
        let small = query.to_lowercase();
        // The letters each path must have; one outside ASCII is looked for the long way.
        let wanted = if small.is_ascii() {
            letters(small.as_bytes()) & !(1 << 40)
        } else {
            0
        };
        // Letters typed behind others only take matches away.
        let known = before.filter(|before| small.starts_with(&*before.query));
        let count = known.map_or(self.len(), |known| known.places.len());
        let ranking = Ranking::new(query);
        let parts = parallel::map(
            count.div_ceil(SHARE),
            8,
            cancel,
            |scratch: &mut Scratch, part| {
                let range = part * SHARE..((part + 1) * SHARE).min(count);
                let places = range.filter_map(|at| match known {
                    Some(known) => known.places.get(at).copied(),
                    None => u32::try_from(at).ok(),
                });
                let has_all = |place: &u32| {
                    let has = self.letters.get(*place as usize).copied().unwrap_or(0);
                    wanted & !has == 0
                };
                let mut hits = Vec::new();
                let matches = places
                    .filter(has_all)
                    .filter(|&place| self.judge(place, &ranking, scratch, &mut hits))
                    .collect::<Vec<_>>();
                ranking.add(&hits);
                matches
            },
        );
        if cancel.is_cancelled() {
            return None;
        }
        let places = parts.into_iter().flatten().collect::<Vec<_>>().concat();
        let mut hits = ranking.into_best();
        hits.sort_unstable_by_key(|&hit| order(hit));
        let all = Matches {
            query: small,
            places,
        };
        Some((all, hits.into_iter().map(|hit| hit.1).collect()))
    }

    /// Whether a path matches. One that may be among the best goes to `hits` with its score.
    fn judge(
        &self,
        place: u32,
        ranking: &Ranking,
        scratch: &mut Scratch,
        hits: &mut Vec<Hit>,
    ) -> bool {
        let path = self.bytes(place);
        let &(start, depth) = self.names.get(place as usize).unwrap_or(&(0, 0));
        let end = self.ends.get(place as usize).copied().unwrap_or(0);
        let name = self
            .text
            .get(start as usize..end as usize)
            .unwrap_or_default();
        let depth = depth as i32;
        let own = ranking.at_most(name);
        let most = match own {
            Some(most) if ranking.letters <= FEW => OWN.saturating_add(most),
            // Letters all over the folders can be worth more only when there are very many.
            Some(_) => i32::MAX,
            None => match ranking.at_most(path) {
                Some(most) => most,
                None => return false,
            },
        };
        if (most.saturating_sub(depth), Reverse(place)) < ranking.floor() {
            return true;
        }
        let needle = &ranking.needle;
        let own = own.and_then(|_| needle.score(name, scratch));
        let own = own.map(|score| OWN + score);
        let score = match own {
            Some(own) if ranking.letters <= FEW => Some(own),
            own => needle.score(path, scratch).max(own),
        };
        if let Some(score) = score {
            hits.push((score - depth, place));
        }
        score.is_some()
    }
}

/// A score and the place of the path that has it.
type Hit = (i32, u32);

/// The best come first, and of equal ones the first in the order of the paths.
fn order((score, place): Hit) -> (Reverse<i32>, u32) {
    (Reverse(score), place)
}

/// The best matches so far, of all threads. What can't be among them needs no score.
struct Ranking {
    needle: Needle,
    gauge: Option<Gauge>,
    /// How many letters are looked for.
    letters: usize,
    best: Mutex<Vec<Hit>>,
    /// The last of the best [`SHOWN`] once there are as many: its score in the upper half, and
    /// its place in the lower one, turned round since a later place is worth less.
    floor: AtomicI64,
}

impl Ranking {
    fn new(query: &str) -> Self {
        let needle = Needle::new(query);
        Self {
            gauge: Gauge::new(&needle),
            needle,
            letters: query
                .chars()
                .filter(|letter| !letter.is_whitespace())
                .count(),
            best: Mutex::default(),
            floor: AtomicI64::new(i64::MIN),
        }
    }

    /// The most that a match in `text` can be worth; `None` when there is none for certain.
    fn at_most(&self, text: &[u8]) -> Option<i32> {
        match &self.gauge {
            Some(gauge) if text.is_ascii() => gauge.at_most(text),
            // Only its score tells.
            _ => Some(i32::MAX),
        }
    }

    fn floor(&self) -> (i32, Reverse<u32>) {
        let floor = self.floor.load(Relaxed);
        ((floor >> 32) as i32, Reverse(!(floor as u32)))
    }

    fn add(&self, hits: &[Hit]) {
        if hits.is_empty() {
            return;
        }
        let mut best = lock(&self.best);
        best.extend_from_slice(hits);
        if best.len() > SHOWN {
            let (_, &mut (score, place), _) =
                best.select_nth_unstable_by_key(SHOWN - 1, |&hit| order(hit));
            let floor = i64::from(score) << 32 | i64::from(!place);
            self.floor.fetch_max(floor, Relaxed);
            best.truncate(SHOWN);
        }
    }

    fn into_best(self) -> Vec<Hit> {
        self.best
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names from a few pieces, so that there are many matches of every worth.
    fn paths() -> Paths {
        let pieces = [
            "report", "re", "port", "Rep", "ort", "x_", "main", "é", "o", "r", "/", "-p", "a.rs",
            "Reporter", "/re",
        ];
        let path = |n: usize| {
            let mut rest = n * 2_654_435_761 % (1 << 32);
            let mut path = format!("{}", n % 7);
            for _ in 0..2 + n % 5 {
                path.push_str(pieces[rest % pieces.len()]);
                rest /= pieces.len();
            }
            paths::separated(path.into_bytes())
        };
        let all: Vec<Vec<u8>> = (0..12_000).map(path).collect();
        Paths::new(all.iter().map(Vec::as_slice))
    }

    #[test]
    fn nothing_that_belongs_to_the_best_is_passed_over() {
        let paths = paths();
        let mut scratch = Scratch::default();
        for query in [
            "r",
            "re",
            "report",
            "x_r",
            "rER",
            "é",
            "reportreportreport",
            "zz",
        ] {
            let needle = Needle::new(query);
            let mut all: Vec<Hit> = Vec::new();
            for place in 0..paths.len() as u32 {
                let path = paths.bytes(place);
                let name = path.rsplit(|&byte| byte == LINE).next().unwrap();
                let depth = path.split(|&byte| byte == LINE).count() as i32 - 1;
                let own = needle.score(name, &mut scratch).map(|score| 1000 + score);
                if let Some(whole) = needle.score(path, &mut scratch) {
                    all.push((own.unwrap_or(whole).max(whole) - depth, place));
                }
            }
            let (matches, best) = paths.rank(query, None, &Cancel::new()).unwrap();
            assert_eq!(
                matches.places,
                all.iter().map(|hit| hit.1).collect::<Vec<_>>()
            );
            all.sort_by_key(|&hit| order(hit));
            all.truncate(SHOWN);
            assert_eq!(
                best,
                all.iter().map(|hit| hit.1).collect::<Vec<_>>(),
                "{query}"
            );
        }
    }
}
