//! The filter's look inside files: which ones hold a text, and the first line of each that does.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use maia_base::Wake;
use maia_base::files::{is_elsewhere, open_plain};
use maia_base::folder::Kind;
use maia_base::work::{Cancel, CancelOnDrop, lock, start, threads};
use maia_fs::walk::{Folder, Options, on_virtual, walk};

use crate::code::{Matcher, Span};
use crate::read::{BLOCK, Buffer, is_binary};

/// Bigger files are passed over: to read a disk image for a word is never what was meant.
pub const MAX_BYTES: u64 = 32 << 20;

/// Bytes shown before a match and after it.
const LEAD: usize = 40;
const TRAIL: usize = 80;

/// Files of one folder looked into by one thread. A folder with more is shared out.
const SHARE: usize = 256;

/// Where to look.
#[derive(Clone, Debug)]
pub enum Where {
    /// In the files directly in these folders: the one shown and those unfolded in it.
    In(Vec<PathBuf>),
    /// In everything below a folder.
    Below(PathBuf),
}

#[derive(Debug, Default)]
struct Shared {
    found: Mutex<Vec<(PathBuf, String)>>,
    done: AtomicBool,
}

/// A search in progress. Dropping it stops it.
#[derive(Debug)]
pub struct Search {
    shared: Arc<Shared>,
    _stop: CancelOnDrop,
}

impl Search {
    /// Looks for `text` in any case. Hidden files, and what is in hidden folders below the one
    /// given, only with `hidden`. `None` when there is nothing to look for.
    pub fn start(text: &str, place: Where, hidden: bool, wake: Wake) -> Option<Self> {
        let task = Task {
            matcher: Matcher::new(text.trim(), false, false, false).ok()?,
            // A match across two reads is found whole, with what comes before it.
            overlap: text.len() + LEAD,
            hidden,
            cancel: Cancel::new(),
            shared: Arc::default(),
            wake,
        };
        let search = Self {
            shared: Arc::clone(&task.shared),
            _stop: CancelOnDrop(task.cancel.clone()),
        };
        start("contents", move || task.run(&place))?;
        Some(search)
    }

    /// Files that match, found since the last call, each with its first matching line.
    pub fn take(&self) -> Vec<(PathBuf, String)> {
        std::mem::take(&mut lock(&self.shared.found))
    }

    /// Whether everything was looked at. Ask before the last [`take`](Self::take).
    pub fn done(&self) -> bool {
        self.shared.done.load(Ordering::Acquire)
    }
}

struct Task {
    matcher: Matcher,
    overlap: usize,
    hidden: bool,
    cancel: Cancel,
    shared: Arc<Shared>,
    wake: Wake,
}

impl Task {
    fn run(&self, place: &Where) {
        let (roots, below) = match place {
            Where::In(folders) => (folders.as_slice(), false),
            Where::Below(folder) => (std::slice::from_ref(folder), true),
        };
        let options = Options {
            hidden: self.hidden,
            other_disks: true,
            threads: 0,
        };
        for root in roots.iter().filter(|root| !on_virtual(root)) {
            // One that can't be read has nothing to show.
            let _ = walk(root, &options, &self.cancel, (), |folder, (), buffer| {
                if !below {
                    folder.skip_all();
                }
                self.visit(folder, buffer);
            });
        }
        self.shared.done.store(true, Ordering::Release);
        self.wake.wake();
    }

    fn visit(&self, folder: &Folder<'_>, buffer: &mut Buffer) {
        let names = folder.names;
        let files: Vec<usize> = (0..names.len())
            .filter(|&at| matches!(names.what(at), Kind::File | Kind::Link))
            .filter(|&at| self.hidden || !names.hidden(at))
            .collect();
        let next = AtomicUsize::new(0);
        let work = |buffer: &mut Buffer| {
            while let Some(&at) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                if self.cancel.is_cancelled() {
                    return;
                }
                let file = if names.what(at) == Kind::Link {
                    behind(&folder.path.join(names.os(at)))
                } else {
                    folder.open.file_here(names.os(at)).ok()
                };
                if let Some(line) = file.and_then(|file| self.look(file, buffer)) {
                    let path = folder.path.join(names.os(at));
                    lock(&self.shared.found).push((path, line));
                    self.wake.wake();
                }
            }
        };
        std::thread::scope(|scope| {
            for _ in 1..threads(8).min(files.len().div_ceil(SHARE)) {
                scope.spawn(|| work(&mut Buffer::default()));
            }
            work(buffer);
        });
    }

    /// The first line of `file` that matches; none in one that is not text.
    fn look(&self, mut file: File, buffer: &mut Buffer) -> Option<String> {
        buffer.clear();
        let mut kept = 0;
        loop {
            let ended = buffer.fill(&mut file, kept + BLOCK).ok()?;
            let bytes = buffer.bytes();
            if kept == 0 {
                let large = !ended && file.metadata().ok()?.len() > MAX_BYTES;
                if large || is_binary(bytes) {
                    return None;
                }
            }
            if let Some((text, span)) = self.matcher.first(bytes) {
                return Some(line_of(&text, span, kept > 0));
            }
            if ended || self.cancel.is_cancelled() {
                return None;
            }
            buffer.drop_start(bytes.len().saturating_sub(self.overlap));
            kept = buffer.bytes().len();
        }
    }
}

/// The plain file that a link leads to, unless its bytes would have to come over the network.
fn behind(link: &Path) -> Option<File> {
    let file = open_plain(link)?;
    (!is_elsewhere(&file.metadata().ok()?)).then_some(file)
}

/// The line around a match, cut to what is near it; runs of blanks read as one. `goes_on` says
/// that there is more before `text`.
fn line_of(text: &str, (from, to): Span, goes_on: bool) -> String {
    let (before, after) = text.split_at(from);
    let line_start = before.rfind('\n').map(|at| at + 1);
    let near = text.ceil_char_boundary(from.saturating_sub(LEAD));
    let start = line_start.unwrap_or(0).max(near);
    let cut = start > line_start.unwrap_or(0) || (line_start.is_none() && goes_on);
    let line_end = after.find('\n').map_or(text.len(), |at| from + at);
    let end = line_end.min(text.floor_char_boundary(to + TRAIL)).max(from);
    let mut out = String::from(if cut { "…" } else { "" });
    for (n, word) in text
        .get(start..end)
        .unwrap_or_default()
        .split_whitespace()
        .enumerate()
    {
        if n > 0 {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// The first line of the file at `path` that holds `text`, as a search shows it.
pub fn first_line(path: &Path, text: &str) -> Option<String> {
    let task = Task {
        matcher: Matcher::new(text, false, false, false).ok()?,
        overlap: text.len() + LEAD,
        hidden: true,
        cancel: Cancel::new(),
        shared: Arc::default(),
        wake: Wake::none(),
    };
    task.look(open_plain(path)?, &mut Buffer::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Tree, slashed, until};

    fn found(tree: &Tree, text: &str, place: Where, hidden: bool) -> Vec<(String, String)> {
        let search = Search::start(text, place, hidden, Wake::none()).unwrap();
        until(|| search.done().then_some(()));
        let mut all: Vec<_> = search
            .take()
            .into_iter()
            .map(|(path, line)| (slashed(crate::project::relative(&path, tree.root())), line))
            .collect();
        all.sort();
        all
    }

    fn names(found: &[(String, String)]) -> Vec<&str> {
        found.iter().map(|(path, _)| &**path).collect()
    }

    fn tree() -> Tree {
        let tree = Tree::new();
        tree.file(
            "a.txt",
            "Hello\n\tsecond   line has Needle here\nthird needle\n",
        );
        tree.file("needle-in-name.txt", "the name matches, the text does not");
        tree.file("c.bin", b"\x7fELF\0\0 needle");
        tree.file(".hidden.txt", "a hidden needle");
        tree.file("sub/deep.txt", "NEEDLE at depth");
        tree.file(".sub/deep.txt", "hidden needle at depth");
        for hidden in [".hidden.txt", ".sub"] {
            maia_testkit::hide(&tree.path(hidden));
        }
        tree.file("grüße.txt", "Viel ÄRGER heute\n");
        tree.file(
            "long.txt",
            format!("{}needle{}\n", "x".repeat(500), "y".repeat(500)),
        );
        // Across the end of the first read, and in the third.
        tree.file(
            "seam.txt",
            [&vec![b'.'; BLOCK - 3][..], b"needle\n"].concat(),
        );
        tree.file(
            "seams.txt",
            [&vec![b'.'; 3 * BLOCK][..], b"needle\n"].concat(),
        );
        let big = File::create(tree.path("big.log")).unwrap();
        std::io::Write::write_all(&mut &big, b"needle\n").unwrap();
        big.set_len(MAX_BYTES + 1).unwrap();
        tree
    }

    #[test]
    fn text_is_found_and_binary_big_and_hidden_files_are_not_looked_into() {
        let tree = tree();
        let here = || Where::In(vec![tree.root().to_path_buf()]);
        let all = found(&tree, "needle", here(), false);
        let wanted = ["a.txt", "long.txt", "seam.txt", "seams.txt"];
        assert_eq!(names(&all), wanted);
        assert_eq!(all[0].1, "second line has Needle here");
        let long = &all[1].1;
        assert!(long.starts_with('…') && long.contains("needle"), "{long}");
        assert!(long.chars().count() < 140);
        assert!(all[3].1.starts_with("…...") && all[3].1.ends_with("needle"));
        assert!(names(&found(&tree, "needle", here(), true)).contains(&".hidden.txt"));
        let any_case = found(&tree, "ärger", here(), false);
        assert_eq!(any_case, [("grüße.txt".into(), "Viel ÄRGER heute".into())]);
    }

    #[test]
    fn folders_below_and_unfolded_ones_are_looked_into() {
        let tree = tree();
        let root = tree.root().to_path_buf();
        let below = found(&tree, "at depth", Where::Below(root.clone()), false);
        assert_eq!(names(&below), ["sub/deep.txt"]);
        let below = found(&tree, "at depth", Where::Below(root.clone()), true);
        assert_eq!(names(&below), [".sub/deep.txt", "sub/deep.txt"]);
        let both = Where::In(vec![root.clone(), root.join("sub")]);
        assert_eq!(
            names(&found(&tree, "at depth", both, false)),
            ["sub/deep.txt"]
        );
    }

    #[test]
    fn a_folder_of_many_files_is_looked_through_once() {
        let tree = Tree::new();
        for n in 0..SHARE * 3 {
            tree.file(&format!("f{n}"), format!("needle {n}"));
        }
        let all = found(
            &tree,
            "needle",
            Where::In(vec![tree.root().to_path_buf()]),
            false,
        );
        assert_eq!(all.len(), SHARE * 3);
        assert!(all.iter().all(|(path, line)| path[1..] == line[7..]));
    }

    #[test]
    fn a_link_here_is_looked_behind() {
        let tree = tree();
        if tree.link("sub/deep.txt", "link.txt") {
            let root = tree.root().to_path_buf();
            for place in [Where::In(vec![root.clone()]), Where::Below(root)] {
                let all = found(&tree, "at depth", place, false);
                assert_eq!(all[0].0, "link.txt");
            }
        }
    }

    #[test]
    fn a_pipe_is_not_waited_for() {
        let tree = Tree::new();
        let at = tree.path("pipe");
        if !maia_testkit::pipe(&at) {
            return;
        }
        assert_eq!(first_line(&at, "needle"), None);
        tree.link("pipe", "link");
        let all = found(
            &tree,
            "needle",
            Where::In(vec![tree.root().to_path_buf()]),
            true,
        );
        assert_eq!(all, []);
    }

    #[test]
    fn nothing_to_look_for_starts_nothing() {
        assert!(Search::start("  ", Where::In(Vec::new()), true, Wake::none()).is_none());
    }
}
