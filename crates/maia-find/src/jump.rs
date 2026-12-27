//! Jump: the folders gone to most and last, found by a few letters.
//!
//! Maia counts the folders gone to; when zoxide is installed, those it counted join them.
//! Whether each still exists is looked at on a thread for each mount, so a share that no longer
//! answers hides its own folders and no others.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use maia_base::paths::short;
use maia_base::tool::{Answer, Tools};
use maia_base::work::start;
use maia_base::{Wake, mounts, names};
use maia_fs::fuzzy::{Needle, Scratch};
use serde::{Deserialize, Serialize};

/// Folders remembered. Past a quarter more, the least used are forgotten.
const KEEP: usize = 800;
/// Rows shown.
const SHOWN: usize = 200;
/// Folders taken from zoxide, the best first; it keeps a few thousand.
const FROM_ZOXIDE: usize = 20_000;

/// How often a folder was gone to, and when last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit {
    /// Times.
    pub n: u32,
    /// Seconds since 1970.
    pub at: i64,
}

impl Visit {
    /// How much a folder is used: the visits, weighed by how long ago the last was, as zoxide
    /// weighs its own.
    pub fn weight(self, now: i64) -> f64 {
        let ago = match now.saturating_sub(self.at) {
            ..3600 => 4.0,
            3600..86_400 => 2.0,
            86_400..604_800 => 0.5,
            _ => 0.25,
        };
        f64::from(self.n) * ago
    }
}

/// Counts a visit to `folder`, and forgets the least used once there are too many.
pub fn count(visits: &mut HashMap<PathBuf, Visit>, folder: &Path, now: i64) {
    let visit = visits.entry(folder.to_path_buf()).or_default();
    *visit = Visit {
        n: visit.n.saturating_add(1),
        at: now,
    };
    if visits.len() > KEEP + KEEP / 4 {
        let mut all: Vec<(PathBuf, Visit)> = visits.drain().collect();
        let used = |(path, visit): &(PathBuf, Visit)| (visit.weight(now), visit.at, path.clone());
        all.sort_by_cached_key(|one| {
            let (weight, at, path) = used(one);
            // Weights are quarters, so this is exact.
            std::cmp::Reverse(((weight * 4.0) as u64, at, path))
        });
        visits.extend(all.into_iter().take(KEEP));
    }
}

/// Folders and scores from what `zoxide query --list --score` prints: "  12.5 /path".
fn from_zoxide(printed: &[u8]) -> Vec<(PathBuf, f64)> {
    let row = |line: &[u8]| {
        let line = line.trim_ascii_start();
        let (score, path) = line.split_at_checked(memchr::memchr(b' ', line)?)?;
        let score: f64 = std::str::from_utf8(score).ok()?.parse().ok()?;
        let path = names::os(path.trim_ascii_start());
        let path = Path::new(&path);
        (path.is_absolute() && score.is_finite()).then(|| (path.to_path_buf(), score))
    };
    let lines = printed.split(|&byte| byte == b'\n');
    lines.filter_map(row).take(FROM_ZOXIDE).collect()
}

enum News {
    /// These exist.
    There(Vec<PathBuf>),
    Zoxide(Vec<(PathBuf, f64)>),
}

/// Tells the window what is known. That the last of them goes is news as well: all is said then.
#[derive(Clone)]
struct Tell {
    news: Option<Sender<News>>,
    wake: Wake,
}

impl Tell {
    /// False when nobody listens any more.
    fn say(&self, news: News) -> bool {
        let said = self.news.as_ref().is_some_and(|to| to.send(news).is_ok());
        if said {
            self.wake.wake();
        }
        said
    }
}

impl Drop for Tell {
    fn drop(&mut self) {
        // Before the wake, so that the end is seen on it.
        self.news = None;
        self.wake.wake();
    }
}

struct Known {
    path: PathBuf,
    /// As shown: "~/Projects/maia".
    text: String,
    weight: f64,
    there: bool,
}

/// A folder to jump to.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The folder.
    pub path: PathBuf,
    /// As shown: "~/Projects/maia".
    pub text: String,
    /// How used it is against the most used one, from 1 to 5.
    pub level: u8,
}

/// The folders to jump to.
pub struct Jump {
    here: PathBuf,
    known: Vec<Known>,
    places: HashMap<PathBuf, usize>,
    news: Receiver<News>,
    /// It is known of all of them whether they are there.
    done: bool,
    needle: Needle,
    query: String,
    rows: Vec<Row>,
}

impl Jump {
    /// Starts looking which of `visits` are there and what zoxide knows. `here` is the folder
    /// shown now, which is not offered.
    pub fn start(
        visits: &HashMap<PathBuf, Visit>,
        here: PathBuf,
        now: i64,
        tools: &Tools,
        wake: Wake,
    ) -> Self {
        let (tell, news) = channel();
        let mut jump = Self {
            here,
            known: Vec::with_capacity(visits.len()),
            places: HashMap::with_capacity(visits.len()),
            news,
            done: false,
            needle: Needle::new(""),
            query: String::new(),
            rows: Vec::new(),
        };
        let mut paths: Vec<&PathBuf> = visits.keys().collect();
        paths.sort();
        for path in &paths {
            let weight = visits.get(*path).map_or(0.0, |visit| visit.weight(now));
            jump.know((*path).clone(), weight);
        }
        let paths: Vec<PathBuf> = paths.into_iter().cloned().collect();
        let tools = tools.clone();
        let tell = Tell {
            news: Some(tell),
            wake,
        };
        start("jump", move || {
            look(paths, &tell);
            let folders = zoxide(&tools);
            if folders.is_empty() {
                return;
            }
            let paths = folders.iter().map(|(path, _)| path.clone()).collect();
            if tell.say(News::Zoxide(folders)) {
                look(paths, &tell);
            }
        });
        jump
    }

    fn know(&mut self, path: PathBuf, weight: f64) {
        if let Some(known) = self
            .places
            .get(&path)
            .and_then(|&at| self.known.get_mut(at))
        {
            // Both count the same visits.
            known.weight = known.weight.max(weight);
            return;
        }
        self.places.insert(path.clone(), self.known.len());
        self.known.push(Known {
            text: short(&path),
            path,
            weight,
            there: false,
        });
    }

    /// Takes in what is new. True when there is something to draw.
    pub fn poll(&mut self) -> bool {
        let mut news = false;
        loop {
            let piece = match self.news.try_recv() {
                Ok(piece) => piece,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    news |= !std::mem::replace(&mut self.done, true);
                    break;
                }
            };
            news = true;
            match piece {
                News::There(paths) => {
                    for path in paths {
                        if let Some(known) = self
                            .places
                            .get(&path)
                            .and_then(|&at| self.known.get_mut(at))
                        {
                            known.there = true;
                        }
                    }
                }
                News::Zoxide(folders) => {
                    for (path, weight) in folders {
                        self.know(path, weight);
                    }
                }
            }
        }
        if news {
            self.rank();
        }
        news
    }

    /// Shows the folders that `query` fits.
    pub fn ask(&mut self, query: &str) {
        if self.query != query {
            query.clone_into(&mut self.query);
            self.needle = Needle::new(&maia_base::paths::typed(query));
            self.rank();
        }
    }

    /// The folders, best first.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Whether it is known of all of them if they are there.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// What is said where the rows would be, when there are none.
    pub fn empty_note(&self) -> &'static str {
        if self.done {
            "No folder like that yet: those you go to are remembered"
        } else {
            "No folder like that so far"
        }
    }

    /// The letters of a row's text that were typed, as places of characters.
    pub fn typed(&self, row: &Row) -> Vec<usize> {
        self.needle
            .places(&row.text)
            .map(|(_, places)| places)
            .unwrap_or_default()
    }

    fn rank(&mut self) {
        let there = || self.known.iter().filter(|known| known.there);
        let top = there().map(|known| known.weight).fold(0.01, f64::max);
        let mut scratch = Scratch::default();
        let mut rows: Vec<(f64, &Known)> = there()
            .filter(|known| known.path != self.here)
            .filter_map(|known| {
                if self.needle.is_empty() {
                    return Some((known.weight, known));
                }
                let whole = self.needle.score(known.text.as_bytes(), &mut scratch);
                // Its own name counts for more than the folders above it.
                let name = known
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .as_encoded_bytes();
                let name = self
                    .needle
                    .score(name, &mut scratch)
                    .map(|score| score + 40);
                let score = f64::from(whole.max(name)?);
                Some((score + 25.0 * known.weight.max(0.0).ln_1p(), known))
            })
            .collect();
        rows.sort_by(|(one, a), (other, b)| other.total_cmp(one).then_with(|| a.path.cmp(&b.path)));
        self.rows = rows
            .into_iter()
            .take(SHOWN)
            .map(|(_, known)| Row {
                path: known.path.clone(),
                text: known.text.clone(),
                level: level(known.weight / top),
            })
            .collect();
    }
}

/// How used a folder is, in five steps, for `share` of the most used one's weight.
fn level(share: f64) -> u8 {
    1 + [0.04, 0.12, 0.3, 0.6]
        .iter()
        .filter(|&&step| share >= step)
        .count() as u8
}

fn zoxide(tools: &Tools) -> Vec<(PathBuf, f64)> {
    let answer = tools.tool("zoxide").and_then(|tool| {
        tool.args(["query", "--list", "--score"])
            .timeout(Duration::from_secs(3))
            .most_output(8 << 20)
            .run()
    });
    answer
        .ok()
        .filter(Answer::ok)
        .map(|answer| from_zoxide(&answer.out))
        .unwrap_or_default()
}

/// Tells which of `paths` are folders. Each mount has a thread, for one may never answer.
fn look(paths: Vec<PathBuf>, tell: &Tell) {
    let table = mounts::all();
    let mut by_mount: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    // Two names of one mount are one: the thread belongs to the folder it appears in.
    for path in paths.into_iter().collect::<HashSet<_>>() {
        let mount = mounts::top(&table, &path).to_owned();
        by_mount.entry(mount).or_default().push(path);
    }
    for paths in by_mount.into_values() {
        let tell = tell.clone();
        start("jump check", move || {
            for some in paths.chunks(64) {
                let there = some.iter().filter(|path| path.is_dir()).cloned().collect();
                if !tell.say(News::There(there)) {
                    return;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests;
