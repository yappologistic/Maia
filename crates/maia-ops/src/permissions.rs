//! What may be done with files and whose they are, changed for several at once and, when asked,
//! for all that is inside.

mod back;

use std::ffi::OsStr;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use maia_fs::people;
use maia_fs::walk::{Names, open_folder};
use rustix::fs::{AtFlags, CWD, FileType, Gid, Mode, OFlags, Uid, chmodat, chownat, fstat, openat};

pub(crate) use back::{MOST_CHANGED, turn};
pub use back::{Permitted, Rights};

use crate::administrator::Errand;
use crate::job::state::State;
use crate::place::Place;

/// A change: the bits of the mode turned on and off, and a new owner or group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// Turned on.
    pub set: u32,
    /// Turned off.
    pub clear: u32,
    /// The number of the new owner.
    pub owner: Option<u32>,
    /// The number of the new group.
    pub group: Option<u32>,
}

impl Change {
    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What the mode `old` becomes. A file inside a folder that is changed as a whole can be run
    /// afterwards only if someone could run it before: documents don't turn into programs.
    pub fn mode(&self, old: u32, file_inside: bool) -> u32 {
        let set = if file_inside && old & 0o111 == 0 {
            self.set & !0o111
        } else {
            self.set
        };
        (old & !self.clear) | set
    }

    /// The same as an administrator does it. `None` when it changes nothing.
    pub fn as_administrator(&self, paths: Vec<PathBuf>, deep: bool) -> Option<Errand> {
        let name = |list, number: Option<u32>| {
            number.map_or_else(String::new, |number| people::name(list, number))
        };
        let owner = (self.owner.is_some() || self.group.is_some()).then(|| {
            let owner = name(people::users(), self.owner);
            let group = name(people::groups(), self.group);
            if group.is_empty() {
                owner
            } else {
                format!("{owner}:{group}")
            }
        });
        let mode = self.symbolic(deep);
        (owner.is_some() || mode.is_some()).then_some(Errand::Permissions {
            paths,
            owner,
            mode,
            deep,
        })
    }

    /// The bits as `chmod` takes them: "u+rwX,g-w,u+s".
    fn symbolic(&self, deep: bool) -> Option<String> {
        let mut parts = Vec::new();
        for (who, shift, special, letter) in [
            ('u', 6, 0o4000, 's'),
            ('g', 3, 0o2000, 's'),
            ('o', 0, 0o1000, 't'),
        ] {
            for (sign, bits) in [('+', self.set), ('-', self.clear)] {
                let run = if deep { 'X' } else { 'x' };
                let ordinary = [(4, 'r'), (2, 'w'), (1, run)];
                let ordinary = ordinary
                    .into_iter()
                    .filter(|(bit, _)| (bits >> shift) & bit != 0);
                let mut letters: String = ordinary.map(|(_, letter)| letter).collect();
                if bits & special != 0 {
                    letters.push(letter);
                }
                if !letters.is_empty() {
                    parts.push(format!("{who}{sign}{letters}"));
                }
            }
        }
        (!parts.is_empty()).then(|| parts.join(","))
    }
}

/// A folder held by itself, and the mode it is still to get.
type Later = (OwnedFd, u32);

/// A folder whose contents are being changed.
struct Level {
    folder: OwnedFd,
    path: PathBuf,
    names: Names,
    next: usize,
    /// What the folder itself gets once all in it is done: a folder that may no longer be entered
    /// would keep us out too.
    last: Option<Later>,
}

/// Changes `top`, and with `deep` everything inside it. `failed` is told what could not be, and
/// `changed` gets what was, one more than are kept at most.
pub(crate) fn apply(
    top: &Path,
    change: &Change,
    deep: bool,
    state: &State,
    changed: &mut Vec<Permitted>,
    mut failed: impl FnMut(&Path, io::Error),
) {
    let mut levels: Vec<Level> = Vec::new();
    let first = Place::new(top)
        .and_then(|at| one(at.folder(), at.name(), change, deep, None))
        .map(|(folder, rights)| {
            note(changed, top, rights);
            folder
        })
        .and_then(|folder| folder.map(|last| Level::new(last, top)).transpose());
    match first {
        Ok(level) => levels.extend(level),
        Err(error) => return failed(top, error),
    }
    while let Some(level) = levels.last_mut() {
        if level.next >= level.names.len() || state.stop() {
            // Also when stopped: a folder is not left with rights it had only for our work.
            if let Some((folder, mode)) = level.last.take()
                && let Err(error) = set_mode(&folder, mode)
            {
                failed(&level.path, error);
            }
            levels.pop();
            continue;
        }
        let name = OsStr::from_bytes(level.names.name(level.next));
        let path = level.path.join(name);
        level.next += 1;
        state.passing(name);
        let below = one(&level.folder, name, change, true, Some(()))
            .map(|(folder, rights)| {
                note(changed, &path, rights);
                folder
            })
            .and_then(|folder| folder.map(|last| Level::new(last, &path)).transpose());
        match below {
            Ok(level) => levels.extend(level),
            Err(error) => failed(&path, error),
        }
        state.file_done();
    }
}

/// Writes down what `path` had and has now, when that is not the same.
fn note(changed: &mut Vec<Permitted>, path: &Path, (before, after): (Rights, Rights)) {
    if before != after && changed.len() <= MOST_CHANGED {
        changed.push((path.to_path_buf(), before, after));
    }
}

/// What is called `name` in `folder`, held by itself and not opened: that takes no rights, and no
/// link is followed. Nothing can be put in its place while it is worked on.
fn held(folder: &OwnedFd, name: &OsStr) -> io::Result<OwnedFd> {
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(openat(folder, name, flags, Mode::empty())?)
}

impl Level {
    fn new((itself, mode): Later, path: &Path) -> io::Result<Self> {
        // By what is held open, whatever its name leads to by now.
        let folder = open_folder(&itself, Path::new("."), false)?;
        let mut names = Names::default();
        names.read(&folder)?;
        Ok(Self {
            folder,
            path: path.to_path_buf(),
            names,
            next: 0,
            last: Some((itself, mode)),
        })
    }
}

/// Changes what is called `name` in `folder`. For a folder whose contents come next, gives it
/// back with the mode it is still to get. The rights are those before and after.
fn one(
    folder: &OwnedFd,
    name: &OsStr,
    change: &Change,
    deep: bool,
    inside: Option<()>,
) -> io::Result<(Option<Later>, (Rights, Rights))> {
    let itself = held(folder, name)?;
    let about = fstat(&itself)?;
    let rights = |mode| {
        let owner = change.owner.unwrap_or(about.st_uid);
        let group = change.group.unwrap_or(about.st_gid);
        let before = [about.st_mode & 0o7777, about.st_uid, about.st_gid];
        (before, [mode, owner, group])
    };
    if change.owner.is_some() || change.group.is_some() {
        let owner = change.owner.map(Uid::from_raw);
        let group = change.group.map(Gid::from_raw);
        chownat(&itself, "", owner, group, AtFlags::EMPTY_PATH)?;
    }
    let kind = FileType::from_raw_mode(about.st_mode);
    if kind == FileType::Symlink {
        // A link's own mode means nothing, and what it leads to is changed where that is.
        return Ok((None, rights(about.st_mode & 0o7777)));
    }
    let is_folder = kind == FileType::Directory;
    let old = about.st_mode & 0o7777;
    let new = change.mode(old, inside.is_some() && !is_folder);
    if is_folder && deep {
        // What it gains now, what it loses at the end.
        set_mode(&itself, old | new)?;
        return Ok((Some((itself, new)), rights(new)));
    }
    set_mode(&itself, new)?;
    Ok((None, rights(new)))
}

fn set_mode(itself: &OwnedFd, mode: u32) -> io::Result<()> {
    // Looked at again, as a new owner may have turned bits off.
    if fstat(itself)?.st_mode & 0o7777 == mode {
        return Ok(());
    }
    let path = format!("/proc/self/fd/{}", itself.as_raw_fd());
    Ok(chmodat(
        CWD,
        path,
        Mode::from_raw_mode(mode),
        AtFlags::empty(),
    )?)
}

/// Those a file can be given to: the administrator and the people who log in, by name.
pub fn owners() -> Vec<(u32, String)> {
    let mut people: Vec<_> = people::users()
        .iter()
        .filter(|(number, _)| *number == 0 || (1000..60_000).contains(number))
        .cloned()
        .collect();
    people.sort_by(|a, b| a.1.cmp(&b.1));
    people
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    use super::*;
    use crate::fixture::Fixture;
    use crate::job::Task;
    use crate::undo::Stack;

    #[test]
    fn bits_are_turned_on_and_off_but_documents_stay_documents() {
        let change = Change {
            set: 0o4111,
            clear: 0o022,
            ..Change::default()
        };
        assert_eq!(change.mode(0o664, false), 0o4755);
        assert_eq!(change.mode(0o664, true), 0o4644);
        assert_eq!(change.mode(0o700, true), 0o4711);
        let said = |deep| change.symbolic(deep).unwrap();
        assert_eq!(said(false), "u+xs,g+x,g-w,o+x,o-w");
        assert_eq!(said(true), "u+Xs,g+X,g-w,o+X,o-w");
        assert_eq!(Change::default().symbolic(true), None);
        let owner = Change {
            set: 0o100,
            owner: Some(0),
            ..Change::default()
        };
        let Some(Errand::Permissions { owner, mode, .. }) =
            owner.as_administrator(vec!["/x".into()], true)
        else {
            panic!()
        };
        assert_eq!(
            (owner.unwrap(), mode.unwrap()),
            ("root".into(), "u+X".into())
        );
    }

    fn set(f: &Fixture, name: &str, mode: u32) {
        fs::set_permissions(f.path(name), fs::Permissions::from_mode(mode)).unwrap();
    }

    fn mode(f: &Fixture, name: &str) -> u32 {
        fs::metadata(f.path(name)).unwrap().mode() & 0o7777
    }

    #[test]
    fn all_that_is_inside_changes_and_nothing_outside() {
        let f = Fixture::new("permissions");
        f.write("top/doc.txt", "x");
        f.write("top/sub/run.sh", "x");
        f.write("outside.txt", "x");
        symlink(f.path("outside.txt"), f.path("top/link")).unwrap();
        set(&f, "top/doc.txt", 0o666);
        set(&f, "top/sub/run.sh", 0o744);
        set(&f, "outside.txt", 0o666);
        for name in ["top", "top/sub"] {
            set(&f, name, 0o755);
        }
        let group = fs::metadata(f.root()).unwrap().gid();
        let run = |set, clear, deep| {
            let change = Change {
                set,
                clear,
                owner: None,
                group: Some(group),
            };
            f.run(Task::Permissions {
                paths: vec![f.path("top")],
                change,
                deep,
            })
        };
        assert!(run(0o011, 0o002, true).is_ok());
        let modes = ["top", "top/sub", "top/doc.txt", "top/sub/run.sh"].map(|name| mode(&f, name));
        assert_eq!(modes, [0o755, 0o755, 0o664, 0o755]);
        assert_eq!(mode(&f, "outside.txt"), 0o666, "not through the link");
        // Every right taken away, from the innermost out.
        let outcome = run(0, 0o777, true);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(mode(&f, "top"), 0);
        // And given back, from the outside in.
        assert!(run(0o700, 0, true).is_ok());
        assert_eq!(
            (mode(&f, "top/sub"), mode(&f, "top/doc.txt")),
            (0o700, 0o600)
        );
        assert!(run(0o070, 0, false).is_ok());
        assert_eq!((mode(&f, "top"), mode(&f, "top/sub")), (0o770, 0o700));
        let gone = f.run(Task::Permissions {
            paths: vec![f.path("gone")],
            change: Change::default(),
            deep: true,
        });
        assert_eq!(gone.problems.len(), 1);
    }

    #[test]
    fn undo_gives_all_rights_back_also_where_none_were_left() {
        let f = Fixture::new("permissions-back");
        f.write("top/sub/doc.txt", "x");
        f.write("top/since.txt", "x");
        let names = ["top", "top/sub", "top/sub/doc.txt", "top/since.txt"];
        for (name, mode) in names.iter().zip([0o750, 0o755, 0o640, 0o600]) {
            set(&f, name, mode);
        }
        let task = |set, clear| Task::Permissions {
            paths: vec![f.path("top")],
            change: Change {
                set,
                clear,
                ..Change::default()
            },
            deep: true,
        };
        let mut stack = Stack::default();
        assert!(f.done(task(0, 0o777), &mut stack).is_ok());
        assert_eq!(mode(&f, "top"), 0);
        assert!(f.undo(&mut stack).is_ok());
        let modes = || names.map(|name| mode(&f, name));
        assert_eq!(modes(), [0o750, 0o755, 0o640, 0o600]);
        // What got others since is left alone.
        assert!(f.done(task(0o004, 0), &mut stack).is_ok());
        set(&f, "top/since.txt", 0o666);
        assert_eq!(f.undo(&mut stack).problems.len(), 1);
        assert_eq!(modes(), [0o750, 0o755, 0o640, 0o666]);
        assert!(f.redo(&mut stack).is_ok());
        assert_eq!(modes(), [0o754, 0o755, 0o644, 0o666]);
    }

    #[test]
    fn a_new_owner_does_not_cost_the_other_bits() {
        let f = Fixture::new("owner");
        let tool = f.write("tool", "x");
        set(&f, "tool", 0o6755);
        if !rustix::process::geteuid().is_root() {
            return;
        }
        let change = Change {
            owner: Some(12_345),
            ..Change::default()
        };
        let outcome = f.run(Task::Permissions {
            paths: vec![tool.clone()],
            change,
            deep: false,
        });
        assert!(outcome.is_ok());
        let about = fs::metadata(tool).unwrap();
        assert_eq!((about.uid(), about.mode() & 0o7777), (12_345, 0o6755));
    }
}
