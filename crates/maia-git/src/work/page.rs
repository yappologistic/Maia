//! The state of the page of changes: the two lists, the files that are opened in them, the
//! lines picked there, and the message. It reads by itself; what it is asked to change it hands
//! out as an [`Op`], to be made by [`crate::act::Changes`].

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use maia_base::Wake;

use super::{Draft, List, Work, WorkDiff, work, work_diff};
use crate::act::{Conflict, Op, Refused, Side};
use crate::branches::last_message;
use crate::changed::ChangedFile;
use crate::diff::{Diff, Direction, LineKind};
use crate::job::{Job, Outcome, take};
use crate::repository::Repository;

/// Files that are open at once. Each holds its lines, a megabyte at most.
const MOST_OPEN: usize = 40;

/// Lines picked in one hunk, to be staged or unstaged alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
    /// The hunk they are in.
    pub hunk: usize,
    /// Their places in the lines of the file's [`Diff`].
    pub lines: BTreeSet<usize>,
    /// The one that was picked by itself last, where a range begins.
    anchor: usize,
}

/// A file whose change is shown under its row.
#[derive(Debug)]
pub struct OpenFile {
    /// The list it is in.
    pub list: List,
    /// Its path.
    pub path: PathBuf,
    /// Its change; `None` until it was read for the first time. While it is read again the old
    /// one is still here.
    pub shown: Option<WorkDiff>,
    picked: Option<Picked>,
    reading: Option<Job<std::io::Result<WorkDiff>>>,
    is_stale: bool,
    trouble: Option<String>,
}

impl OpenFile {
    /// The lines that are picked in it.
    pub fn picked(&self) -> Option<&Picked> {
        self.picked.as_ref()
    }

    /// Why its change can't be shown.
    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    fn pick(&mut self, line: usize, is_range: bool) -> Option<()> {
        let diff = &self.shown.as_ref()?.diff;
        let is_change = |line: usize| {
            let line = diff.lines().get(line);
            line.is_some_and(|line| line.kind != LineKind::Same)
        };
        let hunks = diff.hunks();
        let at = hunks.iter().position(|hunk| hunk.lines.contains(&line))?;
        if !is_change(line) || !diff.splits(at) {
            return None;
        }
        let picked = self.picked.take().filter(|picked| picked.hunk == at);
        let mut picked = picked.unwrap_or_else(|| Picked {
            hunk: at,
            lines: BTreeSet::new(),
            anchor: line,
        });
        if is_range {
            let (from, to) = (picked.anchor.min(line), picked.anchor.max(line));
            picked.lines = (from..=to).filter(|&line| is_change(line)).collect();
        } else {
            if !picked.lines.remove(&line) {
                picked.lines.insert(line);
            }
            picked.anchor = line;
        }
        self.picked = (!picked.lines.is_empty()).then_some(picked);
        Some(())
    }

    /// Reads it again when its file may have changed, and takes in what was read.
    fn poll(&mut self, page: &Reading<'_>) -> bool {
        if self.is_stale && self.reading.is_none() {
            let mut files = page.work.list(self.list).iter();
            let Some(file) = files.find(|file| file.path == self.path).cloned() else {
                return false;
            };
            self.is_stale = false;
            let (repository, list) = (page.repository.clone(), self.list);
            self.reading = Some(Job::ask("git change of a file", page.wake, move |cancel| {
                work_diff(&repository.until(cancel), &file, list)
            }));
        }
        let Some(read) = take(&mut self.reading) else {
            return false;
        };
        match read {
            Ok(new) => {
                let old = self.shown.as_ref().map(|old| &old.diff);
                // Lines stay picked while their hunk reads the same.
                self.picked = self.picked.take().filter(|picked| {
                    old.is_some_and(|old| is_same_hunk(old, &new.diff, picked.hunk))
                });
                self.trouble = None;
                self.shown = Some(new);
            }
            Err(error) => {
                self.picked = None;
                self.shown = None;
                self.trouble = Some(maia_base::say::error(&error));
            }
        }
        true
    }
}

fn is_same_hunk(old: &Diff, new: &Diff, hunk: usize) -> bool {
    let (Some(a), Some(b)) = (old.hunks().get(hunk), new.hunks().get(hunk)) else {
        return false;
    };
    a.lines == b.lines
        && a.lines.clone().all(|line| {
            let kind = |diff: &Diff| diff.lines().get(line).map(|line| line.kind);
            kind(old) == kind(new) && old.text(line) == new.text(line)
        })
}

/// What an open file needs to be read.
struct Reading<'a> {
    repository: &'a Repository,
    work: &'a Work,
    wake: &'a Wake,
}

/// The state of the page of changes.
#[derive(Debug)]
pub struct Page {
    repository: Repository,
    wake: Wake,
    work: Option<Work>,
    trouble: Option<String>,
    reading: Option<Job<std::io::Result<Work>>>,
    is_stale: bool,
    open: Vec<OpenFile>,
    /// The message that is typed.
    pub draft: Draft,
    last_message: Option<Job<std::io::Result<(String, String)>>>,
}

impl Page {
    /// The page of a work tree. It begins to read at once.
    pub fn new(repository: &Repository, wake: Wake) -> Self {
        let mut page = Self {
            repository: repository.clone(),
            wake,
            work: None,
            trouble: None,
            reading: None,
            is_stale: true,
            open: Vec::new(),
            draft: Draft::default(),
            last_message: None,
        };
        page.poll();
        page
    }

    /// The lists; `None` until they were read for the first time.
    pub fn work(&self) -> Option<&Work> {
        self.work.as_ref()
    }

    /// Why the lists can't be read.
    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    /// The files that are open.
    pub fn open(&self) -> &[OpenFile] {
        &self.open
    }

    /// One of the files that are open.
    pub fn open_file(&self, list: List, path: &Path) -> Option<&OpenFile> {
        let mut open = self.open.iter();
        open.find(|open| open.list == list && open.path == path)
    }

    /// Something in the work tree changed: everything is read again, and what is shown stays
    /// until then.
    pub fn reread(&mut self) {
        self.is_stale = true;
    }

    /// Takes in what was read. True when there is something new to show.
    pub fn poll(&mut self) -> bool {
        let mut is_new = false;
        if let Some(read) = take(&mut self.reading) {
            is_new = true;
            match read {
                Ok(work) => self.take_in(work),
                Err(error) => self.trouble = Some(maia_base::say::error(&error)),
            }
        }
        if self.is_stale && self.reading.is_none() {
            self.is_stale = false;
            let repository = self.repository.clone();
            self.reading = Some(Job::ask("git changes", &self.wake, move |cancel| {
                work(&repository.until(cancel))
            }));
        }
        if let Some(message) = &mut self.last_message {
            match message.take() {
                Outcome::Working => {}
                Outcome::Done(Ok((summary, body))) => {
                    self.draft.start_from(summary, body);
                    self.last_message = None;
                    is_new = true;
                }
                Outcome::Done(Err(_)) | Outcome::Lost => self.last_message = None,
            }
        }
        if let Some(work) = &self.work {
            let reading = Reading {
                repository: &self.repository,
                work,
                wake: &self.wake,
            };
            for open in &mut self.open {
                is_new |= open.poll(&reading);
            }
        }
        is_new
    }

    fn take_in(&mut self, work: Work) {
        self.trouble = None;
        self.open.retain(|open| {
            let mut files = work.list(open.list).iter();
            files.any(|file| file.path == open.path)
        });
        for open in &mut self.open {
            open.is_stale = true;
            // What is read at the moment is of before.
            open.reading = None;
        }
        self.work = Some(work);
    }

    /// Opens a file under its row, or closes it.
    pub fn toggle(&mut self, list: List, path: &Path) {
        let open = &mut self.open;
        if let Some(at) = open.iter().position(|o| o.list == list && o.path == path) {
            open.remove(at);
            return;
        }
        if open.len() >= MOST_OPEN {
            open.remove(0);
        }
        open.push(OpenFile {
            list,
            path: path.to_owned(),
            shown: None,
            picked: None,
            reading: None,
            is_stale: true,
            trouble: None,
        });
        self.poll();
    }

    /// Picks a changed line of an open file, or lets go of it. As a range, everything from the
    /// one picked before up to it. Lines of another hunk are let go.
    pub fn pick(&mut self, list: List, path: &Path, line: usize, is_range: bool) {
        let mut open = self.open.iter_mut();
        if let Some(open) = open.find(|open| open.list == list && open.path == path) {
            open.pick(line, is_range);
        }
    }

    /// Begins to amend the last commit, or stops.
    pub fn amend(&mut self, on: bool) {
        self.last_message = None;
        if self.draft.amend(on) {
            let repository = self.repository.clone();
            let job = Job::ask("git message", &self.wake, move |cancel| {
                last_message(&repository.until(cancel))
            });
            self.last_message = Some(job);
        }
    }

    /// Moves a whole file to the other list: staged, or unstaged.
    pub fn move_file(list: List, file: &ChangedFile) -> Op {
        let mut paths = vec![file.path.clone()];
        paths.extend(file.from.clone());
        match list {
            List::Staged => Op::Unstage(paths),
            List::Unstaged => Op::Stage(paths),
        }
    }

    /// Moves a hunk of an open file to the other list, or only the lines picked in it. `None`
    /// when it can't be moved alone, or was just read anew.
    pub fn move_hunk(&self, list: List, path: &Path, hunk: usize) -> Option<Op> {
        let open = self.open_file(list, path)?;
        let diff = &open.shown.as_ref()?.diff;
        let direction = match list {
            List::Staged => Direction::Unstage,
            List::Unstaged => Direction::Stage,
        };
        let picked = open.picked.as_ref().filter(|picked| picked.hunk == hunk);
        let patch = match picked {
            Some(picked) => {
                let lines: Vec<usize> = picked.lines.iter().copied().collect();
                diff.patch_of_lines(hunk, &lines, direction)
            }
            None => diff.patch(hunk, direction),
        };
        patch.map(Op::Part)
    }

    /// Settles a conflict of an open file.
    pub fn settle(&self, path: &Path, at: usize, side: Side) -> Option<Op> {
        let open = self.open_file(List::Unstaged, path)?;
        let seen: &Conflict = open.shown.as_ref()?.conflicts.get(at)?;
        Some(Op::Settle {
            path: path.to_owned(),
            at,
            seen: seen.clone(),
            side,
        })
    }

    /// A change of this work tree has ended: the lists are read again, and the message is
    /// empty once it is in a commit.
    pub fn finished(&mut self, op: &Op, result: &Result<String, Refused>) {
        self.draft.finished(op, result);
        self.reread();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::act::run;
    use crate::testing::Fixture;

    fn wait(page: &mut Page, until: impl Fn(&Page) -> bool) {
        let begun = Instant::now();
        while !until(page) {
            assert!(begun.elapsed() < Duration::from_secs(20), "{page:?}");
            page.poll();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn make(at: &Fixture, page: &mut Page, op: &Op) {
        let result = run(&at.repository(), op, &[], &|_| Ok(()));
        assert!(result.is_ok(), "{op:?}: {result:?}");
        let before = page.work().cloned();
        page.finished(op, &result);
        wait(page, |page| page.work() != before.as_ref());
    }

    fn shown<'a>(page: &'a Page, list: List, path: &str) -> Option<&'a Diff> {
        let open = page.open_file(list, Path::new(path))?;
        open.shown.as_ref().map(|shown| &shown.diff)
    }

    #[test]
    fn lines_are_picked_and_staged_from_the_page() {
        let at = Fixture::new("page");
        at.commit("a.txt", "1\n2\n3\n4\n5\n", "Start");
        at.write("a.txt", "1\nA\nB\nC\n5\n");
        let mut page = Page::new(&at.repository(), Wake::none());
        let path = Path::new("a.txt");
        wait(&mut page, |page| page.work().is_some());
        page.toggle(List::Unstaged, path);
        wait(&mut page, |page| {
            shown(page, List::Unstaged, "a.txt").is_some()
        });
        // 1, -2 -3 -4, +A +B +C, 5
        let picked = |page: &Page| {
            let open = page.open_file(List::Unstaged, path).unwrap();
            open.picked()
                .map(|picked| picked.lines.iter().copied().collect::<Vec<_>>())
        };
        page.pick(List::Unstaged, path, 0, false);
        assert_eq!(picked(&page), None, "nothing changed there");
        page.pick(List::Unstaged, path, 1, false);
        page.pick(List::Unstaged, path, 4, true);
        assert_eq!(picked(&page), Some(vec![1, 2, 3, 4]));
        page.pick(List::Unstaged, path, 2, false);
        page.pick(List::Unstaged, path, 3, false);
        assert_eq!(picked(&page), Some(vec![1, 4]));
        // Read again without a change, they stay picked.
        page.reread();
        page.poll();
        wait(&mut page, |page| {
            page.reading.is_none() && page.open.iter().all(|o| o.reading.is_none() && !o.is_stale)
        });
        assert_eq!(picked(&page), Some(vec![1, 4]));
        let op = page.move_hunk(List::Unstaged, path, 0).unwrap();
        make(&at, &mut page, &op);
        assert_eq!(at.git(&["show", ":a.txt"]), "1\n3\n4\nA\n5");
        page.toggle(List::Staged, path);
        wait(&mut page, |page| {
            shown(page, List::Staged, "a.txt").is_some()
        });
        let op = page.move_hunk(List::Staged, path, 0).unwrap();
        make(&at, &mut page, &op);
        assert_eq!(page.work().unwrap().staged, []);
        assert!(
            page.open_file(List::Staged, path).is_none(),
            "it left that list"
        );
        assert!(page.open_file(List::Unstaged, path).is_some());
        let op = Page::move_file(List::Unstaged, &page.work().unwrap().unstaged[0]);
        make(&at, &mut page, &op);
        page.draft.summary = "Letters".into();
        let op = page.draft.commit();
        make(&at, &mut page, &op);
        assert!(page.work().unwrap().is_empty());
        assert_eq!(page.draft, Draft::default());
        page.amend(true);
        wait(&mut page, |page| page.draft.summary == "Letters");
    }

    #[test]
    fn what_is_open_and_picked_goes_when_it_is_no_longer_there() {
        let at = Fixture::new("pagestale");
        at.write("b.txt", "1\n");
        at.commit("a.txt", "1\n2\n", "Start");
        at.write("a.txt", "A\n2\n");
        at.write("b.txt", "B\n");
        let mut page = Page::new(&at.repository(), Wake::none());
        let (a, b) = (Path::new("a.txt"), Path::new("b.txt"));
        wait(&mut page, |page| page.work().is_some());
        page.toggle(List::Unstaged, a);
        page.toggle(List::Unstaged, b);
        wait(&mut page, |page| {
            page.open().iter().all(|open| open.shown.is_some())
        });
        page.pick(List::Unstaged, a, 0, false);
        page.pick(List::Unstaged, b, 0, false);
        at.write("a.txt", "Z\n2\n");
        page.reread();
        wait(&mut page, |page| {
            shown(page, List::Unstaged, "a.txt").is_some_and(|diff| diff.text(1) == "Z")
        });
        let picked = |page: &Page, path| {
            let open = page.open_file(List::Unstaged, path);
            open.map(|open| open.picked().is_some())
        };
        assert_eq!(picked(&page, a), Some(false), "they were other lines");
        assert_eq!(picked(&page, b), Some(true));
        make(&at, &mut page, &Op::Stage(vec!["b.txt".into()]));
        assert_eq!(picked(&page, a), Some(false));
        assert_eq!(picked(&page, b), None, "it left that list");
    }

    #[test]
    fn a_repository_that_cannot_be_read_says_so() {
        let at = Fixture::new("pagetrouble");
        at.write(".git/config", "[broken");
        let mut page = Page::new(&at.repository(), Wake::none());
        wait(&mut page, |page| page.trouble().is_some());
        assert!(page.work().is_none());
        at.write(".git/config", "");
        page.reread();
        wait(&mut page, |page| page.work().is_some());
        assert_eq!(page.trouble(), None);
    }
}
