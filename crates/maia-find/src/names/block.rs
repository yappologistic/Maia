use std::cmp::Ordering;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use memchr::memmem::{Finder, FinderRev};

/// The most words of a query that are looked at. A name has fewer.
const MOST_WORDS: usize = 16;

/// Set in [`Item::folder`] when the item is a folder itself.
const IS_FOLDER: u32 = 1 << 31;

/// The words of a query, in small letters.
#[derive(Debug)]
pub(super) struct Words {
    finders: Vec<Finder<'static>>,
    whole: Vec<u8>,
}

impl Words {
    pub(super) fn new(query: &str) -> Option<Self> {
        let words: Vec<String> = query
            // The blocks part their names with it.
            .split(|c: char| c.is_whitespace() || c == '\0')
            .filter(|word| !word.is_empty())
            .take(MOST_WORDS)
            .map(str::to_lowercase)
            .collect();
        (!words.is_empty()).then(|| Self {
            whole: words.join(" ").into(),
            finders: words
                .iter()
                .map(|word| Finder::new(word).into_owned())
                .collect(),
        })
    }

    /// Whether whatever matches these matched `before`: each word holds the one in its place.
    pub(super) fn narrow(&self, before: &[String]) -> bool {
        self.finders.len() == before.len()
            && self
                .finders
                .iter()
                .zip(before)
                .all(|(finder, before)| FinderRev::new(before).rfind(finder.needle()).is_some())
    }

    pub(super) fn into_texts(self) -> Vec<String> {
        let text = |finder: &Finder<'_>| String::from_utf8_lossy(finder.needle()).into_owned();
        self.finders.iter().map(text).collect()
    }
}

/// A match: the item's place in its block, and how well it fits.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hit {
    pub(super) place: u32,
    pub(super) score: i32,
}

#[derive(Clone, Copy, Debug)]
struct Item {
    /// Where its name starts in `names`, and in `small`.
    name: u32,
    small: u32,
    /// Its folder, by number, and [`IS_FOLDER`].
    folder: u32,
}

#[derive(Debug)]
struct Above {
    path: PathBuf,
    /// Its path below the root, in small letters.
    small: Box<[u8]>,
}

/// Names of many folders, one after the other. Made once, then only read.
#[derive(Debug, Default)]
pub(super) struct Block {
    items: Vec<Item>,
    folders: Vec<Above>,
    /// The names as they are.
    names: Vec<u8>,
    /// The names in small letters, each with a nul behind it.
    small: Vec<u8>,
}

fn add_small(name: &[u8], out: &mut Vec<u8>) {
    if name.is_ascii() {
        out.extend(name.iter().map(u8::to_ascii_lowercase));
    } else {
        let name = String::from_utf8_lossy(name).to_lowercase();
        out.extend_from_slice(name.as_bytes());
    }
}

impl Block {
    pub(super) fn len(&self) -> usize {
        self.items.len()
    }

    /// The items added next are in this folder.
    pub(super) fn folder(&mut self, path: &Path, below: &Path) {
        let mut small = Vec::new();
        add_small(below.as_os_str().as_bytes(), &mut small);
        self.folders.push(Above {
            path: path.to_path_buf(),
            small: small.into(),
        });
    }

    pub(super) fn add(&mut self, name: &[u8], is_folder: bool) {
        // A block is handed over long before it is 4 GB large.
        let (Ok(at), Ok(small)) = (self.names.len().try_into(), self.small.len().try_into()) else {
            return;
        };
        let folder = (self.folders.len().saturating_sub(1)) as u32;
        self.items.push(Item {
            name: at,
            small,
            folder: folder | if is_folder { IS_FOLDER } else { 0 },
        });
        self.names.extend_from_slice(name);
        add_small(name, &mut self.small);
        self.small.push(0);
    }

    /// Lets go of the room that was not needed.
    pub(super) fn finish(&mut self) {
        self.items.shrink_to_fit();
        self.folders.shrink_to_fit();
        self.names.shrink_to_fit();
        self.small.shrink_to_fit();
    }

    fn name(&self, place: u32) -> &[u8] {
        let start = self.items.get(place as usize).map_or(0, |item| item.name);
        let next = self.items.get(place as usize + 1);
        let end = next.map_or(self.names.len(), |next| next.name as usize);
        self.names.get(start as usize..end).unwrap_or_default()
    }

    /// Where the name of an item is in `small`, its nul aside.
    fn small_range(&self, place: usize) -> (usize, usize) {
        let start = |place: usize| self.items.get(place).map(|item| item.small as usize);
        let end = start(place + 1).unwrap_or(self.small.len());
        (start(place).unwrap_or(end), end.saturating_sub(1))
    }

    fn above(&self, place: u32) -> Option<&Above> {
        let item = self.items.get(place as usize)?;
        self.folders.get((item.folder & !IS_FOLDER) as usize)
    }

    pub(super) fn path(&self, place: u32) -> PathBuf {
        let folder = self.above(place).map_or(Path::new(""), |above| &above.path);
        folder.join(OsStr::from_bytes(self.name(place)))
    }

    pub(super) fn is_folder(&self, place: u32) -> bool {
        let item = self.items.get(place as usize);
        item.is_some_and(|item| item.folder & IS_FOLDER != 0)
    }

    /// The order of two items by name, then by folder.
    pub(super) fn compare(&self, place: u32, other: &Self, theirs: u32) -> Ordering {
        self.name(place).cmp(other.name(theirs)).then_with(|| {
            let folder = self.above(place).map(|above| &above.path);
            folder.cmp(&other.above(theirs).map(|above| &above.path))
        })
    }

    /// Hands every match to `found`.
    pub(super) fn search(&self, words: &Words, found: &mut impl FnMut(Hit)) {
        let find = |finder: &Finder<'_>, from: usize| {
            let at = finder.find(self.small.get(from..)?)?;
            Some(from + at)
        };
        // The next place of each word. Names that hold none of them are leapt over.
        let mut next: Vec<Option<usize>> = words.finders.iter().map(|w| find(w, 0)).collect();
        let mut folder = Folders::default();
        let mut place = 0;
        while let Some(at) = next.iter().flatten().min().copied() {
            place = self.item_at(at, place);
            let (start, end) = self.small_range(place);
            let held = |word: usize| {
                let at = next.get(word).copied().flatten()?;
                (at < end).then(|| at - start)
            };
            if let Some(score) = self.score(words, place as u32, held, &mut folder) {
                found(Hit {
                    place: place as u32,
                    score,
                });
            }
            for (next, finder) in next.iter_mut().zip(&words.finders) {
                if next.is_some_and(|at| at < end) {
                    *next = find(finder, end);
                }
            }
            place += 1;
        }
    }

    /// As [`search`](Self::search), but only among the items at `places`.
    pub(super) fn search_among(&self, words: &Words, places: &[u32], found: &mut impl FnMut(Hit)) {
        let mut folder = Folders::default();
        for &place in places {
            let (start, end) = self.small_range(place as usize);
            let name = self.small.get(start..end).unwrap_or_default();
            let held = |word: usize| words.finders.get(word)?.find(name);
            if let Some(score) = self.score(words, place, held, &mut folder) {
                found(Hit { place, score });
            }
        }
    }

    /// The item whose name is at `at` in `small`; none before `from` is. Those that follow each
    /// other are near, so it looks nearby first.
    fn item_at(&self, at: usize, from: usize) -> usize {
        let after = |item: &Item| item.small as usize <= at;
        let mut step = 1;
        while self.items.get(from + step).is_some_and(after) {
            step *= 2;
        }
        let near = self
            .items
            .get(from + step / 2..self.items.len().min(from + step))
            .unwrap_or_default();
        (from + step / 2 + near.partition_point(after)).saturating_sub(1)
    }

    /// How well an item fits, `held` telling where in its name each word is first.
    fn score(
        &self,
        words: &Words,
        place: u32,
        held: impl Fn(usize) -> Option<usize>,
        folder: &mut Folders,
    ) -> Option<i32> {
        let (start, end) = self.small_range(place as usize);
        let name = self.small.get(start..end)?;
        let (mut score, mut named) = (0, false);
        for word in 0..words.finders.len() {
            let Some(at) = held(word) else {
                if folder.lacks(self, place, words, word) {
                    return None;
                }
                continue;
            };
            named = true;
            score += 40;
            score += match at.checked_sub(1).and_then(|before| name.get(before)) {
                None => 120,
                Some(before) if !before.is_ascii_alphanumeric() => 50,
                Some(_) => 0,
            };
        }
        if !named {
            return None;
        }
        if name == words.whole {
            score += 1000;
        }
        // Letters, not bytes: those that continue one don't count.
        let letters = name.iter().filter(|&&byte| byte & 0xC0 != 0x80).count();
        Some(score - letters.min(200) as i32)
    }
}

/// Which words the last folder asked about has in its path. Items of one folder follow each other.
#[derive(Default)]
struct Folders {
    folder: Option<u32>,
    has: u32,
    asked: u32,
}

impl Folders {
    fn lacks(&mut self, block: &Block, place: u32, words: &Words, word: usize) -> bool {
        let folder = block
            .items
            .get(place as usize)
            .map(|item| item.folder & !IS_FOLDER);
        if self.folder != folder {
            *self = Self {
                folder,
                ..Self::default()
            };
        }
        let bit = 1 << word;
        if self.asked & bit == 0 {
            self.asked |= bit;
            let finder = words.finders.get(word);
            let has = block
                .above(place)
                .zip(finder)
                .is_some_and(|(above, finder)| finder.find(&above.small).is_some());
            self.has |= if has { bit } else { 0 };
        }
        self.has & bit == 0
    }
}
