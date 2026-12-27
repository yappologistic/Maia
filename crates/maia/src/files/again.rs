//! What is left of a job that did not do everything, to be tried again or done by an
//! administrator. Only what failed is taken: the rest is done, and doing it twice would leave
//! copies of copies.

use std::path::{Path, PathBuf};

use maia_base::meant::Meant;
use maia_ops::administrator::Errand;
use maia_ops::convert::Conversion;
use maia_ops::{Conflict, Outcome, Task, Transfer};

/// The part of `task` that failed, when that can be told apart.
pub fn what_failed(task: &Task, outcome: &Outcome) -> Option<Task> {
    // Of what was not kept word for word nobody knows what it was about.
    if outcome.problems.is_empty() || outcome.more_problems > 0 {
        return None;
    }
    let failed = |path: &Path| outcome.problems.iter().any(|it| it.item == path);
    let part = |paths: &[PathBuf]| those(paths, |path| failed(path));
    let rest = |transfer: &Transfer| {
        Some(Transfer {
            sources: part(&transfer.sources)?,
            // A folder of which only some arrived is there already: what then, is asked.
            otherwise: Conflict::Ask,
            ..transfer.clone()
        })
    };
    Some(match task {
        Task::Copy(transfer) => Task::Copy(rest(transfer)?),
        Task::Move(transfer) => Task::Move(rest(transfer)?),
        Task::Trash(paths) => Task::Trash(part(paths)?),
        // Only what the person said may go goes, also the second time.
        Task::Delete(things) => Task::Delete(those(things, |it| failed(it.path()))?),
        Task::Permissions {
            paths,
            change,
            deep,
        } => Task::Permissions {
            paths: part(paths)?,
            change: change.clone(),
            deep: *deep,
        },
        Task::Convert(conversion) if !conversion.to.is_one_of_all() => Task::Convert(Conversion {
            sources: part(&conversion.sources)?,
            ..conversion.clone()
        }),
        // These leave nothing behind when they fail, so all of them is done again.
        Task::Compress { .. }
        | Task::ChangeArchive { .. }
        | Task::NewFolder(..)
        | Task::NewFile(..)
        | Task::Paste { .. }
        | Task::Administrator(_)
        | Task::Convert(_) => task.clone(),
        _ => return None,
    })
}

/// Those of `things` that `are`, when there are any.
fn those<T: Clone>(things: &[T], are: impl Fn(&T) -> bool) -> Option<Vec<T>> {
    let those: Vec<T> = things.iter().filter(|it| are(it)).cloned().collect();
    (!those.is_empty()).then_some(those)
}

/// What an administrator does of `task` for the things that were `refused`.
pub fn as_administrator(task: &Task, refused: &[&Path]) -> Option<Errand> {
    let part = |paths: &[PathBuf]| those(paths, |path| refused.contains(&path.as_path()));
    Some(match task {
        Task::Copy(transfer) => Errand::Copy(part(&transfer.sources)?, transfer.into.clone()),
        Task::Move(transfer) => Errand::Move(part(&transfer.sources)?, transfer.into.clone()),
        // Nobody was asked yet whether these are deleted for good.
        Task::Trash(paths) => Errand::Delete(part(paths)?.into_iter().map(Meant::unseen).collect()),
        Task::Delete(things) => Errand::Delete(those(things, |it| refused.contains(&it.path()))?),
        Task::NewFolder(into, name) => Errand::NewFolder(into.join(name)),
        Task::NewFile(into, name) => Errand::NewFile(into.join(name)),
        Task::Rename(plan) => match plan.as_slice() {
            [(from, to)] => Errand::Rename(from.clone(), from.with_file_name(to)),
            _ => return None,
        },
        Task::Permissions {
            paths,
            change,
            deep,
        } => return change.as_administrator(part(paths)?, *deep),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use maia_ops::{Problem, Reason};

    use super::*;

    fn failed(paths: &[&str]) -> Outcome {
        let problem = |path: &&str| Problem {
            path: PathBuf::from(path).join("inside"),
            item: path.into(),
            text: "no".into(),
            reason: Reason::Denied,
        };
        Outcome {
            problems: paths.iter().map(problem).collect(),
            ..Outcome::default()
        }
    }

    #[test]
    fn only_what_failed_is_done_again() {
        let sources = ["/a", "/b", "/c"].map(PathBuf::from).to_vec();
        let task = Task::Copy(Transfer::new(sources, "/into"));
        let Some(Task::Copy(again)) = what_failed(&task, &failed(&["/b"])) else {
            panic!("nothing is left")
        };
        assert_eq!(again.sources, [PathBuf::from("/b")]);
        assert_eq!(again.otherwise, Conflict::Ask);
        assert!(what_failed(&task, &Outcome::default()).is_none());
        let unknown = Outcome {
            more_problems: 1,
            ..failed(&["/b"])
        };
        assert!(what_failed(&task, &unknown).is_none());
    }

    #[test]
    fn an_administrator_does_what_was_refused_and_no_more() {
        let trash = Task::Trash(vec!["/a".into(), "/b".into()]);
        let errand = as_administrator(&trash, &[Path::new("/b")]);
        let meant = Meant::unseen("/b".into());
        assert_eq!(errand, Some(Errand::Delete(vec![meant])));
        let named = Task::Rename(vec![("/etc/a".into(), "b".into())]);
        let errand = as_administrator(&named, &[Path::new("/etc/a")]);
        assert_eq!(
            errand,
            Some(Errand::Rename("/etc/a".into(), "/etc/b".into()))
        );
        assert_eq!(as_administrator(&trash, &[]), None);
    }
}
