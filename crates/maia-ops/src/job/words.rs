//! How a job is said: what it does, did, or could not do, and how far it is.

use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::say;

use super::Job;
use super::name_of;
use super::state::{Phase, Progress};

/// What a job does, in the forms a sentence needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "each is the word itself")]
pub enum Verb {
    Change,
    Compress,
    Convert,
    Copy,
    Create,
    Crop,
    Delete,
    Empty,
    Extract,
    Link,
    Merge,
    Move,
    Paste,
    Redo,
    Rename,
    Resize,
    Restore,
    Rotate,
    Split,
    Sync,
    Tidy,
    Undo,
}

impl Verb {
    /// "Copy", "Copying", "Copied".
    fn forms(self) -> [&'static str; 3] {
        match self {
            Self::Change => ["Change", "Changing", "Changed"],
            Self::Compress => ["Compress", "Compressing", "Compressed"],
            Self::Convert => ["Convert", "Converting", "Converted"],
            Self::Copy => ["Copy", "Copying", "Copied"],
            Self::Create => ["Create", "Creating", "Created"],
            Self::Crop => ["Crop", "Cropping", "Cropped"],
            Self::Delete => ["Delete", "Deleting", "Deleted"],
            Self::Empty => ["Empty", "Emptying", "Emptied"],
            Self::Extract => ["Extract", "Extracting", "Extracted"],
            Self::Link => ["Link", "Linking", "Linked"],
            Self::Merge => ["Merge", "Merging", "Merged"],
            Self::Move => ["Move", "Moving", "Moved"],
            Self::Paste => ["Paste", "Pasting", "Pasted"],
            Self::Redo => ["Redo", "Redoing", "Redid"],
            Self::Rename => ["Rename", "Renaming", "Renamed"],
            Self::Resize => ["Resize", "Resizing", "Resized"],
            Self::Restore => ["Restore", "Restoring", "Restored"],
            Self::Rotate => ["Rotate", "Rotating", "Rotated"],
            Self::Split => ["Split", "Splitting", "Split"],
            Self::Sync => ["Sync", "Syncing", "Synced"],
            Self::Tidy => ["Tidy", "Tidying", "Tidied"],
            Self::Undo => ["Undo", "Undoing", "Undid"],
        }
    }
}

/// The label of a job: a verb and what it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    /// What is done.
    pub verb: Verb,
    /// To what: "notes.txt to the trash".
    pub what: String,
}

impl Label {
    /// A label of `verb` and `what`.
    pub fn new(verb: Verb, what: impl Into<String>) -> Self {
        Self {
            verb,
            what: what.into(),
        }
    }

    /// "Copying notes.txt", while it runs.
    pub fn doing(&self) -> String {
        let [_, doing, _] = self.verb.forms();
        format!("{doing} {}", self.what)
    }

    /// "Copied notes.txt", when it is over.
    pub fn done(&self) -> String {
        let [_, _, done] = self.verb.forms();
        format!("{done} {}", self.what)
    }

    /// "Couldn't copy notes.txt".
    pub fn failed(&self) -> String {
        let [verb, ..] = self.verb.forms();
        format!("Couldn't {} {}", verb.to_lowercase(), self.what)
    }

    /// "Copy notes.txt", as Undo and Redo name it.
    pub fn change(&self) -> String {
        let [verb, ..] = self.verb.forms();
        format!("{verb} {}", self.what)
    }
}

/// One thing by its name, several by their number: "notes.txt", "3 items".
pub fn named(paths: impl IntoIterator<Item = impl AsRef<Path>>) -> String {
    let mut paths = paths.into_iter();
    match (paths.next(), paths.next()) {
        (Some(one), None) => name_of(one),
        (Some(_), Some(_)) => say::count(2 + paths.count(), "item", "items"),
        (None, _) => say::count(0, "item", "items"),
    }
}

/// `named`, for things that have a better word: "song.flac", "3 files".
pub(crate) fn counted(paths: &[PathBuf], what: &str) -> String {
    match paths {
        [one] => name_of(one),
        many => format!("{} {what}", say::number(many.len() as u64)),
    }
}

/// "Copied 3 items to Backup", or "Copied 2 of 3 to Backup" when some stayed behind.
pub(super) fn arrived(verb: Verb, sources: &[PathBuf], arrived: usize, into: &Path) -> String {
    let [_, _, done] = verb.forms();
    let into = name_of(into);
    let of = sources.len();
    if arrived < of {
        format!("{done} {arrived} of {of} to {into}")
    } else {
        format!("{done} {} to {into}", named(sources))
    }
}

/// "2.1 of 3.3 GB": the unit once when both have it.
pub fn amount(done: u64, total: u64) -> String {
    let (done, total) = (say::size(done), say::size(total));
    match (done.rsplit_once(' '), total.rsplit_once(' ')) {
        (Some((number, unit)), Some((_, other))) if unit == other => format!("{number} of {total}"),
        _ => format!("{done} of {total}"),
    }
}

/// "40s", "3 min", "2 h 5 min".
pub fn time_left(left: Duration) -> String {
    let seconds = (left.as_secs_f64().round() as u64).max(1);
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{} min", seconds.div_ceil(60)),
        _ => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

impl Progress {
    /// How far the job is, from 0 to 1.
    pub fn part(&self) -> f32 {
        let (done, total) = if let Some(within) = self.within {
            (self.items.done as f64 + f64::from(within), self.items.total)
        } else if self.bytes.total > 0 {
            (self.bytes.done as f64, self.bytes.total)
        } else {
            (self.items.done as f64, self.items.total)
        };
        if total == 0 {
            return 0.0;
        }
        (done / total as f64).clamp(0.0, 1.0) as f32
    }

    /// Bytes handled in a second, on the whole; `None` before there is anything to go by.
    pub fn speed(&self) -> Option<u64> {
        let seconds = self.active.as_secs_f64();
        (self.bytes.done > 0 && seconds > 0.0).then(|| (self.bytes.done as f64 / seconds) as u64)
    }

    /// How much is done: "15.6 of 45.8 MB", else "3 of 12 items". Empty for a single thing
    /// whose bytes are not counted.
    pub fn amount(&self) -> String {
        if self.bytes.total > 0 {
            amount(self.bytes.done.min(self.bytes.total), self.bytes.total)
        } else {
            self.things()
        }
    }

    /// "412 of 640 files", beside an amount in bytes. Empty for one.
    pub fn things(&self) -> String {
        let (count, what) = if self.files.total > 1 {
            (self.files, "files")
        } else if self.items.total > 1 {
            (self.items, "items")
        } else {
            return String::new();
        };
        let (done, total) = (say::number(count.done), say::number(count.total));
        format!("{done} of {total} {what}")
    }

    /// How far it is, when it will be done and how fast it goes ("25% · 2 min left · 38 MB/s"),
    /// or why it is not going.
    pub fn pace(&self) -> String {
        match &self.phase {
            Phase::Waiting(behind) => format!("waiting for {}", lower_first(behind)),
            Phase::Paused => "paused".to_owned(),
            Phase::Asking(_) => "waiting for you".to_owned(),
            Phase::Settling => "finishing on the disk".to_owned(),
            Phase::Finished => String::new(),
            Phase::Working => {
                let known = self.bytes.total > 0 || self.within.is_some();
                let part = known.then(|| format!("{:.0}%", self.part() * 100.0));
                let speed = self
                    .speed()
                    .filter(|&speed| speed > 0 && self.bytes.total > 0);
                let left = speed.map(|speed| {
                    let left = self.bytes.total.saturating_sub(self.bytes.done);
                    let left = Duration::from_secs_f64(left as f64 / speed as f64);
                    format!("{} left · {}/s", time_left(left), say::size(speed))
                });
                let told: Vec<String> = part.into_iter().chain(left).collect();
                told.join(" · ")
            }
        }
    }
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(char::to_lowercase);
    first.into_iter().flatten().chain(chars).collect()
}

/// "3 jobs · 64%" and how far those that run are together, from 0 to 1. `None` when all are
/// over.
pub fn summary<'a>(jobs: impl IntoIterator<Item = &'a Job>) -> Option<(String, f32)> {
    sum(jobs.into_iter().map(Job::progress))
}

fn sum(jobs: impl Iterator<Item = Progress>) -> Option<(String, f32)> {
    let mut count = 0;
    // Jobs that count bytes are weighed by them; the others are one whole each.
    let (mut done, mut total) = (0, 0);
    let (mut parts, mut others) = (0.0, 0.0);
    for progress in jobs.filter(|progress| progress.phase != Phase::Finished) {
        count += 1;
        if matches!(progress.phase, Phase::Waiting(_)) {
            continue;
        }
        if progress.bytes.total > 0 {
            done += progress.bytes.done;
            total += progress.bytes.total;
        } else {
            others += 1.0;
            parts += progress.part();
        }
    }
    if count == 0 {
        return None;
    }
    if total > 0 {
        others += 1.0;
        parts += (done as f64 / total as f64) as f32;
    }
    let part = if others > 0.0 { parts / others } else { 0.0 };
    let part = part.clamp(0.0, 1.0);
    let jobs = say::count(count, "job", "jobs");
    Some((format!("{jobs} · {:.0}%", part * 100.0), part))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::state::Count;

    fn at(phase: Phase, done: u64, total: u64) -> Progress {
        Progress {
            phase,
            current: String::new(),
            bytes: Count { done, total },
            items: Count { done: 1, total: 4 },
            files: Count::default(),
            within: None,
            problems: 0,
            active: Duration::from_secs(2),
        }
    }

    #[test]
    fn a_label_is_said_in_every_tense() {
        let copy = Label::new(Verb::Copy, "3 items");
        assert_eq!(copy.doing(), "Copying 3 items");
        assert_eq!(copy.done(), "Copied 3 items");
        assert_eq!(copy.failed(), "Couldn't copy 3 items");
        assert_eq!(copy.change(), "Copy 3 items");
        let into = Path::new("/home/me/Backup");
        let three = ["/a", "/b", "/c"].map(PathBuf::from);
        assert_eq!(
            arrived(Verb::Copy, &three, 3, into),
            "Copied 3 items to Backup"
        );
        assert_eq!(
            arrived(Verb::Move, &three, 2, into),
            "Moved 2 of 3 to Backup"
        );
        assert_eq!(
            arrived(Verb::Move, &three[..1], 1, into),
            "Moved a to Backup"
        );
    }

    #[test]
    fn amounts_say_a_shared_unit_once() {
        assert_eq!(amount(2_100_000_000, 3_300_000_000), "2.1 of 3.3 GB");
        assert_eq!(amount(512_000, 3_300_000_000), "512 KB of 3.3 GB");
        assert_eq!(time_left(Duration::from_millis(40_400)), "40s");
        assert_eq!(time_left(Duration::from_millis(90)), "1s");
        assert_eq!(time_left(Duration::from_secs(61)), "2 min");
        assert_eq!(time_left(Duration::from_mins(125)), "2 h 5 min");
    }

    #[test]
    fn progress_says_how_fast_or_why_not() {
        let mb = 1_000_000;
        let working = at(Phase::Working, 10 * mb, 40 * mb);
        assert_eq!(working.pace(), "25% · 6s left · 5.0 MB/s");
        assert_eq!(
            (working.amount(), working.things()),
            ("10.0 of 40.0 MB".into(), "1 of 4 items".into())
        );
        assert_eq!(at(Phase::Paused, 1, 2).pace(), "paused");
        let waiting = Phase::Waiting("Copying big.bin".into());
        assert_eq!(at(waiting, 0, 2).pace(), "waiting for copying big.bin");
        let converting = Progress {
            within: Some(0.5),
            ..at(Phase::Working, 0, 0)
        };
        assert_eq!(converting.pace(), "38%");
        assert_eq!(converting.amount(), "1 of 4 items");
    }

    #[test]
    fn jobs_add_up_without_those_that_wait() {
        assert_eq!(sum(std::iter::empty()), None);
        assert_eq!(sum([at(Phase::Finished, 1, 1)].into_iter()), None);
        let jobs = [
            at(Phase::Working, 30, 100),
            at(Phase::Waiting(String::new()), 0, 900),
            at(Phase::Working, 0, 0),
        ];
        // The mean of 30% and one item of four.
        let (text, _) = sum(jobs.into_iter()).unwrap();
        assert_eq!(text, "3 jobs · 28%");
    }
}
