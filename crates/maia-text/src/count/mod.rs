//! How much of a project is code, and in which languages.
//!
//! One folder is counted at a time, the one that was asked for last.

mod lines;
#[cfg(test)]
mod tests;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::files::open_plain;
use maia_base::work::{self, Cancel, lock};

use crate::language::{by_extension, comments};

/// Files read of one project. Of a huge one the part that was counted is shown.
const MOST_FILES: usize = 30_000;
/// Bytes read of one project.
const MOST_BYTES: u64 = 256 << 20;
/// A larger file was made by a program, not written.
const LARGEST: u64 = 1 << 20;
/// Files a thread is worth being started for.
const SHARE: u32 = 64;
/// A count as old as this is made again when its folder is shown again.
const STALE: Duration = Duration::from_mins(2);
/// Counts that are kept, for going back and forth.
const MOST_KEPT: usize = 64;

/// The languages that are counted: what the highlighter calls each, its name, and the colour it
/// is known by.
#[rustfmt::skip]
const LANGUAGES: &[(&[&str], &str, [u8; 3])] = &[
    (&["rust"], "Rust", [0xde, 0xa5, 0x84]),
    (&["python"], "Python", [0x35, 0x72, 0xa5]),
    (&["javascript", "jsx"], "JavaScript", [0xf1, 0xe0, 0x5a]),
    (&["typescript", "tsx"], "TypeScript", [0x31, 0x78, 0xc6]),
    (&["go"], "Go", [0x00, 0xad, 0xd8]),
    (&["c"], "C", [0x8f, 0x8f, 0x99]),
    (&["cpp"], "C++", [0xf3, 0x4b, 0x7d]),
    (&["csharp"], "C#", [0x17, 0x86, 0x00]),
    (&["java"], "Java", [0xb0, 0x72, 0x19]),
    (&["kotlin"], "Kotlin", [0xa9, 0x7b, 0xff]),
    (&["swift"], "Swift", [0xf0, 0x51, 0x38]),
    (&["ruby"], "Ruby", [0xcc, 0x34, 0x2d]),
    (&["php"], "PHP", [0x4f, 0x5d, 0x95]),
    (&["shellscript", "fish"], "Shell", [0x89, 0xe0, 0x51]),
    (&["lua"], "Lua", [0x5b, 0x6c, 0xd8]),
    (&["haskell"], "Haskell", [0x5e, 0x50, 0x86]),
    (&["zig"], "Zig", [0xec, 0x91, 0x5c]),
    (&["dart"], "Dart", [0x00, 0xb4, 0xab]),
    (&["scala"], "Scala", [0xc2, 0x2d, 0x40]),
    (&["elixir"], "Elixir", [0x6e, 0x4a, 0x7e]),
    (&["vue"], "Vue", [0x41, 0xb8, 0x83]),
    (&["svelte"], "Svelte", [0xff, 0x3e, 0x00]),
    (&["html"], "HTML", [0xe3, 0x4c, 0x26]),
    (&["css", "scss", "sass", "less"], "CSS", [0x66, 0x33, 0x99]),
    (&["sql"], "SQL", [0xe3, 0x8c, 0x00]),
    (&["nix"], "Nix", [0x7e, 0x7e, 0xff]),
    (&["qml"], "QML", [0x44, 0xa5, 0x1c]),
    (&["glsl", "wgsl"], "Shaders", [0x5f, 0x86, 0xc4]),
    (&["toml"], "TOML", [0x9c, 0x42, 0x21]),
    (&["yaml"], "YAML", [0xcb, 0x17, 0x1e]),
    (&["markdown"], "Markdown", [0x6a, 0x8f, 0xd0]),
];

/// What a project has of one language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share {
    /// Its name, for people.
    pub name: &'static str,
    /// The colour it is known by: red, green and blue.
    pub colour: [u8; 3],
    /// Lines with code on them.
    pub lines: u64,
    /// Files it is in.
    pub files: u64,
}

/// The code of a project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Count {
    /// Its languages, those with most lines first.
    pub languages: Vec<Share>,
    /// Lines of all of them.
    pub lines: u64,
    /// The project is so large that only a part was read.
    pub is_part: bool,
}

/// Counts the code in `files`, which are written from `root`. `None` when there is none. For a
/// worker.
pub fn count(root: &Path, files: &[PathBuf], cancel: &Cancel) -> Option<Count> {
    let kept = files.get(..MOST_FILES).unwrap_or(files);
    let read = AtomicU64::new(0);
    let parts = work::split(kept.len() as u32, SHARE, |range| {
        let files = kept.get(range.start as usize..range.end as usize);
        count_part(root, files.unwrap_or_default(), &read, cancel)
    });
    let sum = |at: usize, of: fn(&(u64, u64)) -> u64| -> u64 {
        parts.iter().filter_map(|part| part.get(at)).map(of).sum()
    };
    let languages = LANGUAGES.iter().enumerate();
    let mut languages: Vec<_> = languages
        .map(|(at, &(_, name, colour))| Share {
            name,
            colour,
            lines: sum(at, |part| part.0),
            files: sum(at, |part| part.1),
        })
        .filter(|share| share.lines > 0)
        .collect();
    languages.sort_by_key(|share| (std::cmp::Reverse(share.lines), share.name));
    let lines = languages.iter().map(|share| share.lines).sum();
    (lines > 0).then_some(Count {
        languages,
        lines,
        is_part: kept.len() < files.len() || read.into_inner() >= MOST_BYTES,
    })
}

/// Lines and files of each language in some of the files.
fn count_part(
    root: &Path,
    files: &[PathBuf],
    read: &AtomicU64,
    cancel: &Cancel,
) -> Vec<(u64, u64)> {
    let mut counts = vec![(0, 0); LANGUAGES.len()];
    let mut text = Vec::new();
    for file in files {
        if cancel.is_cancelled() || read.load(Ordering::Relaxed) >= MOST_BYTES {
            break;
        }
        // By its extension alone: a lock file is written like a settings file, and nobody wrote it.
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let Some(language) = by_extension(&name.to_ascii_lowercase()) else {
            continue;
        };
        let at = LANGUAGES
            .iter()
            .position(|(names, ..)| names.contains(&language));
        let Some(count) = at.and_then(|at| counts.get_mut(at)) else {
            continue;
        };
        // Never waits: a pipe can have the name of a source file too.
        let Some(file) = open_plain(&root.join(file)) else {
            continue;
        };
        text.clear();
        let is_read = file.take(LARGEST + 1).read_to_end(&mut text).is_ok();
        read.fetch_add(text.len() as u64, Ordering::Relaxed);
        if is_read && text.len() as u64 <= LARGEST && memchr::memchr(0, &text).is_none() {
            count.0 += lines::of(&text, comments(language));
            count.1 += 1;
        }
    }
    counts
}

/// Lists the files of the project whose top is this folder, written from it. `None` when it is
/// the top of none. It runs on the counter's thread and may take its time.
pub type List = dyn Fn(&Path, &Cancel) -> Option<Vec<PathBuf>> + Send + Sync;

/// Counts the projects that are looked at, on a thread of its own.
pub struct LineCounter {
    shared: Arc<Shared>,
}

struct Shared {
    list: Box<List>,
    wake: Wake,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Used last comes last.
    kept: Vec<Kept>,
    next: Option<PathBuf>,
    /// What is counted now. There is a thread as long as there is something here.
    now: Option<(PathBuf, Cancel)>,
    has_thread: bool,
}

struct Kept {
    folder: PathBuf,
    made: Instant,
    count: Option<Arc<Count>>,
}

impl LineCounter {
    /// A counter that learns from `list` what to count.
    pub fn new(
        list: impl Fn(&Path, &Cancel) -> Option<Vec<PathBuf>> + Send + Sync + 'static,
        wake: Wake,
    ) -> Self {
        let shared = Shared {
            list: Box::new(list),
            wake,
            state: Mutex::default(),
        };
        Self {
            shared: Arc::new(shared),
        }
    }

    /// Tells that `folder` is shown from now on. It is counted when that was never done, or long
    /// ago. What was asked for before is given up.
    pub fn show(&self, folder: &Path) {
        let mut state = lock(&self.shared.state);
        let kept = state.kept.iter().find(|kept| kept.folder == folder);
        if kept.is_some_and(|kept| kept.made.elapsed() < STALE) {
            state.next = None;
            return;
        }
        if let Some((now, cancel)) = &state.now {
            if now == folder && !cancel.is_cancelled() {
                state.next = None;
                return;
            }
            cancel.cancel();
        }
        state.next = Some(folder.to_owned());
        if !state.has_thread {
            let shared = Arc::clone(&self.shared);
            state.has_thread = work::start("line count", move || shared.work()).is_some();
        }
    }

    /// What was counted in `folder`, also while it is counted again. `None` before that, and when
    /// it has no code.
    pub fn count(&self, folder: &Path) -> Option<Arc<Count>> {
        let state = lock(&self.shared.state);
        let kept = state.kept.iter().find(|kept| kept.folder == folder)?;
        kept.count.clone()
    }
}

impl Drop for LineCounter {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        state.next = None;
        if let Some((_, cancel)) = &state.now {
            cancel.cancel();
        }
    }
}

impl Shared {
    fn work(&self) {
        while let Some((folder, cancel)) = self.next() {
            let files = (self.list)(&folder, &cancel);
            let count = files.and_then(|files| count(&folder, &files, &cancel));
            if !cancel.is_cancelled() {
                self.keep(folder, count);
                self.wake.wake();
            }
        }
    }

    fn next(&self) -> Option<(PathBuf, Cancel)> {
        let mut state = lock(&self.state);
        state.now = state.next.take().map(|folder| (folder, Cancel::new()));
        state.has_thread = state.now.is_some();
        state.now.clone()
    }

    fn keep(&self, folder: PathBuf, count: Option<Count>) {
        let mut state = lock(&self.state);
        state.kept.retain(|kept| kept.folder != folder);
        if state.kept.len() >= MOST_KEPT {
            state.kept.remove(0);
        }
        state.kept.push(Kept {
            folder,
            made: Instant::now(),
            count: count.map(Arc::new),
        });
    }
}
