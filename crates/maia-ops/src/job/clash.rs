//! Names that are taken where a job puts something: what can be done about them, how the
//! question reads, and what each answer means for the thing at hand.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::name_of;
use crate::trash::NoTrash;

/// What to do when the name something would get is taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Conflict {
    /// Keep both: the one coming becomes "name (1).ext".
    #[default]
    KeepBoth,
    /// The one there goes to the trash.
    Replace,
    /// Replace it only when the one coming is newer; else skip.
    ReplaceOlder,
    /// Leave the one coming where it is.
    Skip,
    /// Put what is in the folder into the folder there. Files that are taken there are replaced.
    Merge,
    /// Land under this name instead.
    Rename(OsString),
    /// Ask when the job comes to it.
    Ask,
}

/// A name that is taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    /// The one coming.
    pub from: PathBuf,
    /// The one there.
    pub there: PathBuf,
    /// How the one there compares: "newer by 2 days".
    pub note: String,
    /// Both are folders, so they can be merged.
    pub folders: bool,
    /// Further things of the job whose names are taken too, and are still to be asked about.
    pub others: usize,
    /// Where the one there would be gone for good if it were replaced, which the person must read
    /// before that is chosen.
    pub no_trash: NoTrash,
}

impl Clash {
    /// The name that is taken.
    pub fn name(&self) -> String {
        name_of(&self.there)
    }

    /// Compares `from` with what is at `there`; `None` when nothing is, or both are one.
    pub fn find(from: &Path, there: &Path) -> Option<Self> {
        let here = std::fs::symlink_metadata(there).ok()?;
        if from == there {
            return None;
        }
        // Dates and kinds are those of what is copied: of a link itself, not its target.
        let ours = std::fs::symlink_metadata(from).ok();
        let modified = ours.as_ref().and_then(|about| about.modified().ok());
        Some(Self {
            from: from.to_path_buf(),
            there: there.to_path_buf(),
            note: compared(here.modified().ok(), modified),
            folders: here.is_dir() && ours.is_some_and(|about| about.is_dir()),
            others: 0,
            no_trash: NoTrash::default(),
        })
    }
}

/// Every one of `sources` whose name is taken in `folder`, to be asked about before a job starts.
/// This looks at the disk, so it is for a worker.
pub fn clashes(sources: &[PathBuf], folder: &Path) -> Vec<Clash> {
    let taken = |from: &PathBuf| Clash::find(from, &folder.join(from.file_name()?));
    sources.iter().filter_map(taken).collect()
}

/// The person's answer to a clash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// What to do.
    pub conflict: Conflict,
    /// The same for the others of this job.
    pub for_all: bool,
}

/// What an answer given for one thing means for another: only two folders merge, and a folder is
/// neither older nor newer as a whole.
pub(crate) fn fitting(conflict: Conflict, both_folders: bool, folder: bool) -> Conflict {
    match conflict {
        Conflict::Merge if !both_folders => Conflict::Replace,
        Conflict::ReplaceOlder if folder => Conflict::Replace,
        other => other,
    }
}

/// How the one there compares by date with the one coming: "newer by 2 days", "older by 3
/// hours", "same date". Empty when either date is not known.
pub fn compared(there: Option<SystemTime>, coming: Option<SystemTime>) -> String {
    let (Some(there), Some(coming)) = (there, coming) else {
        return String::new();
    };
    let (word, apart) = match there.duration_since(coming) {
        Ok(apart) => ("newer", apart),
        Err(error) => ("older", error.duration()),
    };
    let (minute, hour, day) = (60, 3600, 86_400);
    let seconds = apart.as_secs();
    let (n, unit) = match seconds {
        0..2 => return "same date".to_owned(),
        2..60 => (seconds, "second"),
        60..3600 => (seconds / minute, "minute"),
        3600..86_400 => (seconds / hour, "hour"),
        86_400..2_592_000 => (seconds / day, "day"),
        2_592_000..31_536_000 => (seconds / (30 * day), "month"),
        _ => (seconds / (365 * day), "year"),
    };
    let s = if n == 1 { "" } else { "s" };
    format!("{word} by {n} {unit}{s}")
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    #[test]
    fn dates_compare_in_words() {
        let at = |s: u64| Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000 + s));
        let day = 86_400;
        for (there, coming, said) in [
            (0, 0, "same date"),
            (1, 0, "same date"),
            (45, 0, "newer by 45 seconds"),
            (0, 60, "older by 1 minute"),
            (7200, 0, "newer by 2 hours"),
            (0, day * 3 + 5, "older by 3 days"),
            (day * 65, 0, "newer by 2 months"),
            (0, day * 800, "older by 2 years"),
        ] {
            assert_eq!(compared(at(there), at(coming)), said);
        }
        assert_eq!(compared(None, at(0)), "");
        assert_eq!(compared(at(0), None), "");
    }

    #[test]
    fn an_answer_for_all_fits_each() {
        assert_eq!(fitting(Conflict::Merge, true, true), Conflict::Merge);
        assert_eq!(fitting(Conflict::Merge, false, false), Conflict::Replace);
        assert_eq!(
            fitting(Conflict::ReplaceOlder, false, true),
            Conflict::Replace
        );
        assert_eq!(
            fitting(Conflict::ReplaceOlder, false, false),
            Conflict::ReplaceOlder
        );
    }
}
