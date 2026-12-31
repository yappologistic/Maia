//! What must hold whatever a person does, in any order: made-up trees, made-up tasks, and after
//! each of them the question where everything is that was there before.
//!
//! Every file has something in it that no other has, and every link leads somewhere of its own.
//! So nothing is lost as long as each of these is in the tree or in the trash.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use maia_base::Wake;
use maia_base::names::is_part;
use maia_base::tool::{Tool, Tools};
use maia_base::work::Cancel;
use maia_testkit::{Dice, cases};

use crate::fixture::{Fixture, over, set_mode};
use crate::place::folded_path;
use crate::undo::{Record, Stack};
use crate::{
    Answer, Conflict, Engine, Job, Outcome, Phase, Task, Transfer, Trash, archive, compare, trash,
};

/// What one thing in a tree is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Thing {
    Folder(u32),
    File(Vec<u8>, SystemTime),
    Link(PathBuf),
}

type Tree = BTreeMap<PathBuf, Thing>;

/// The first of it, as the large files say the same again and again.
fn short(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes.truncate(40);
    bytes
}

/// Adds all that is below `folder`, links not followed.
fn look(folder: &Path, found: &mut Tree) {
    for entry in fs::read_dir(folder).unwrap() {
        look_at(entry.unwrap().path(), found);
    }
}

/// Adds what is at `path`, with all that is below it.
fn look_at(path: PathBuf, found: &mut Tree) {
    let about = fs::symlink_metadata(&path).unwrap();
    let thing = if about.is_dir() {
        look(&path, found);
        Thing::Folder(mode(&about))
    } else if about.is_symlink() {
        Thing::Link(fs::read_link(&path).unwrap())
    } else {
        Thing::File(short(fs::read(&path).unwrap()), about.modified().unwrap())
    };
    found.insert(path, thing);
}

/// What may be done with it, where files have that.
fn mode(about: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    return std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o7777;
    #[cfg(not(unix))]
    u32::from(about.permissions().readonly())
}

/// What must not get lost: files by what is in them, links by where they lead.
fn precious(tree: &Tree) -> BTreeSet<Vec<u8>> {
    let things = tree.values().filter_map(|thing| match thing {
        Thing::File(bytes, _) if !bytes.is_empty() => Some(bytes.clone()),
        Thing::Link(to) => Some(to.as_os_str().as_encoded_bytes().to_vec()),
        _ => None,
    });
    things.collect()
}

/// A tree on two disks with a trash, and beside it a folder that nobody is asked to change.
struct World {
    f: Fixture,
    /// The folders everything happens in.
    tops: Vec<PathBuf>,
    outside: PathBuf,
    /// The made-up disk without case, where all is on one.
    alike: Option<PathBuf>,
    made: u32,
    /// What some of the folders are open to.
    rights: &'static [u32],
    stack: Stack,
    /// What was done, for whoever reads a failure.
    said: Vec<String>,
}

impl World {
    fn new(f: Fixture, far: Option<PathBuf>, rights: &'static [u32], dice: &mut Dice) -> Self {
        let outside = f.root().with_file_name("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("theirs"), "outside").unwrap();
        fs::create_dir(outside.join("folder")).unwrap();
        fs::write(outside.join("folder/a"), "outside too").unwrap();
        fs::write(outside.join("folder/never named"), "nor this").unwrap();
        let mut tops = vec![f.root().to_path_buf()];
        tops.extend(far);
        let mut world = Self {
            f,
            tops,
            outside,
            alike: None,
            made: 0,
            rights,
            stack: Stack::default(),
            said: Vec::new(),
        };
        for _ in 0..4 + dice.below(14) {
            world.add(dice);
        }
        world
    }

    /// Puts something new somewhere, where its name is free.
    fn add(&mut self, dice: &mut Dice) {
        let folders = self.folders(&self.tree());
        let at = dice.one_of(&folders).join(name(dice));
        if at.symlink_metadata().is_ok() {
            return;
        }
        self.made += 1;
        let number = self.made;
        let added = match dice.below(12) {
            0..5 => fs::create_dir(&at),
            #[cfg(unix)]
            5 => std::os::unix::fs::symlink(format!("nowhere {number}"), &at),
            #[cfg(unix)]
            6 => std::os::unix::fs::symlink(self.outside.join(format!("folder/../{number}")), &at),
            #[cfg(unix)]
            7 => std::os::unix::fs::symlink(dice.one_of(&folders), &at),
            8 if dice.once_in(6) => fs::write(&at, format!("large {number}\n").repeat(110_000)),
            _ => fs::write(&at, format!("file {number}\n")),
        };
        if added.is_ok() && at.is_dir() && !at.is_symlink() && dice.once_in(4) {
            set_mode(&at, *dice.one_of(self.rights));
        }
        // A long name does not fit in a deep place.
        if added.is_ok() && at.is_file() {
            let old = SystemTime::now() - Duration::from_secs(1000 * dice.below(9) as u64);
            let file = fs::File::options().write(true).open(&at).unwrap();
            file.set_modified(old).unwrap();
        }
    }

    fn tree(&self) -> Tree {
        let mut tree = Tree::new();
        for top in &self.tops {
            look(top, &mut tree);
        }
        // The trash of the other disk is on it.
        tree.retain(|path, _| !self.f.trash.holds(path));
        tree
    }

    /// Everything that there is somewhere. What lies in the trash and not in its list is as good as
    /// lost, however the system keeps its trash.
    fn there(&self) -> BTreeSet<Vec<u8>> {
        let mut tree = self.tree();
        look(&self.outside, &mut tree);
        for item in self.f.trash.list() {
            look_at(item.file, &mut tree);
        }
        precious(&tree)
    }

    fn folders(&self, tree: &Tree) -> Vec<PathBuf> {
        let folders = tree
            .iter()
            .filter(|(_, thing)| matches!(thing, Thing::Folder(_)))
            .map(|(path, _)| path.clone());
        self.tops.iter().cloned().chain(folders).collect()
    }

    /// The same place by another path, now and then, where a link that stays leads to a folder
    /// above it.
    fn by_a_link(path: PathBuf, tree: &Tree, dice: &mut Dice) -> PathBuf {
        if !dice.once_in(6) {
            return path;
        }
        let mut ways = tree.iter().filter_map(|(link, thing)| {
            let Thing::Link(to) = thing else { return None };
            let rest = path.strip_prefix(to).ok()?;
            let goes_along = rest.as_os_str().is_empty() || link.starts_with(&path);
            (!goes_along).then(|| link.join(rest))
        });
        ways.next_back().unwrap_or(path)
    }

    /// Something that a person could ask for now.
    fn task(&self, dice: &mut Dice) -> Option<Task> {
        let tree = self.tree();
        let folders = self.folders(&tree);
        let all: Vec<&PathBuf> = tree.keys().collect();
        let real = dice.one_of(&folders).clone();
        let mut into = Self::by_a_link(real.clone(), &tree, dice);
        let (mut some, count) = (Vec::new(), 1 + dice.below(4));
        while some.len() < count && !all.is_empty() {
            let one = (*dice.one_of(&all)).clone();
            // Also one that is in another, and now and then one twice.
            if !some.contains(&one) || dice.once_in(5) {
                some.push(one);
            } else if all.len() <= count {
                break;
            }
        }
        if let [one] = some.as_mut_slice() {
            // With others beside it, what is in what would only be known by asking the disk.
            *one = Self::by_a_link(std::mem::take(one), &tree, dice);
        }
        let mut on_the_way = into.ancestors().map(trash::real);
        let is_on_the_way = |link: PathBuf| some.iter().any(|one| trash::real(one) == link);
        if some.iter().any(|one| into.starts_with(one)) || on_the_way.any(is_on_the_way) {
            // The way there would go along with what is moved.
            into = real;
        }
        let task = match dice.below(24) {
            0..5 => {
                // Known limit: one folder twice, the second time into the first copy. What came with
                // that goes along when the copy goes, and Undo says that it is not there.
                let twice = some.clone();
                let mut index = 0;
                some.retain(|one| {
                    index += 1;
                    !one.is_dir() || !twice[..index - 1].contains(one)
                });
                Task::Copy(transfer(some, into, dice))
            }
            5..11 => {
                // Known limit: a folder that becomes one with another and then one around it. Done
                // again, an empty one stays.
                let around = some.clone();
                some.retain(|one| {
                    let is_in = |it: &PathBuf| it != one && one.starts_with(it);
                    !one.is_dir() || !around.iter().any(is_in)
                });
                // Known limit too: something in the place of another of them, when that comes from
                // another disk or was in that very folder. The first is written down too late, and
                // with the second the old folder is still held when the next is taken from it. Undo
                // then says that it has no place.
                let mut real = trash::real(&into.join("it"));
                real.pop();
                let told = |it: &Path| told_apart(it, self.alike.as_deref());
                let is_far = |it: &Path| self.tops.get(1).is_some_and(|far| it.starts_with(far));
                some.retain(|one| {
                    let replaced = |it: &PathBuf| {
                        let place = real.join(it.file_name().unwrap_or_default());
                        let is_below = |it: &Path| told(it).starts_with(told(&place));
                        let is_late = is_far(it) != is_far(&real) || is_below(it);
                        is_late && told(&place) != told(one) && it != one && is_below(one)
                    };
                    !around.iter().any(replaced)
                });
                Task::Move(transfer(some, into, dice))
            }
            11..14 => {
                some.sort();
                some.dedup();
                Task::Rename(names_for(&some, dice))
            }
            14..16 => Task::Trash(some),
            // What went to another disk and back is another file, which Redo does not take for the
            // one that was restored: it stops there and says so.
            16 | 17 if self.tops.len() == 1 => {
                let items = self.f.trash.list();
                let items = items.into_iter().filter(|_| dice.once_in(2)).collect();
                if dice.once_in(2) {
                    Task::Restore(items)
                } else {
                    Task::RestoreOver(items)
                }
            }
            18 => match dice.below(3) {
                0 => Task::NewFolder(into, name(dice)),
                1 => Task::NewFile(into, name(dice)),
                _ => Task::Link {
                    targets: some,
                    into,
                    plain: dice.once_in(2),
                },
            },
            19 => {
                // As tidying does: files of one folder, into folders in it.
                let is_file = |path: &&PathBuf| {
                    path.parent() == Some(&*into) && matches!(tree[*path], Thing::File(..))
                };
                let folders = [into.join(name(dice)), into.join(name(dice))];
                let files = all.iter().copied().filter(is_file).cloned();
                let moves = files.map(|from| (from, dice.one_of(&folders).clone()));
                Task::Sort {
                    moves: moves.collect(),
                    what: "it".to_owned(),
                }
            }
            20 | 21 => {
                let from = dice.one_of(&folders);
                let plan = compare::plan(from, &into, &Cancel::new()).unwrap();
                return plan.task(dice.once_in(2));
            }
            22 => {
                let ending = dice.one_of(&["zip", "tar", "tar.gz"]);
                some.dedup();
                Task::Compress {
                    sources: some,
                    to: into.join(format!("made.{ending}")),
                    level: archive::Level::Fast,
                    password: None,
                }
            }
            _ => {
                let is_archive = |path: &&&PathBuf| {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    name.starts_with("made")
                };
                Task::Extract {
                    archive: (*all.iter().find(is_archive)?).clone(),
                    paths: Vec::new(),
                    into,
                }
            }
        };
        Some(task)
    }

    /// Does it to its end, answers what it asks, and now and then changes its mind.
    fn run(&mut self, task: Task, stops: bool, dice: &mut Dice) -> Outcome {
        self.said.push(format!("{task:?}"));
        let job = self.f.engine.start(task, false);
        if stops {
            std::thread::sleep(Duration::from_micros(dice.below(900) as u64));
            job.cancel();
        }
        finish(std::slice::from_ref(&job), dice);
        let outcome = over(&job);
        let problems = outcome.problems.iter().map(|it| format!("    {it}"));
        self.said.extend(problems);
        outcome
    }

    /// What holds after anything at all, when `before` was everything.
    fn check(&self, before: &BTreeSet<Vec<u8>>) {
        let there = self.there();
        let lost: Vec<_> = before.difference(&there).collect();
        assert!(lost.is_empty(), "lost: {lost:?}");
        let mut tree = self.tree();
        look(&self.outside, &mut tree);
        for path in tree.keys() {
            let name = path.file_name().unwrap();
            let is_left = is_part(name.as_encoded_bytes());
            assert!(!is_left, "left behind: {}", path.display());
        }
        // Not even an empty file, or a folder.
        let trash = &self.f.trash;
        for folder in trash.folders() {
            let lies = fs::read_dir(folder.join("files")).map_or(0, Iterator::count);
            assert_eq!(lies, trash.list_around(&folder.join("files")).len());
        }
    }

    /// Nothing went to the folder beside the tree or came from it.
    fn check_outside(&self) {
        let mut outside = Tree::new();
        look(&self.outside, &mut outside);
        assert_eq!(outside.len(), 4, "outside: {outside:?}");
    }

    /// Takes the last change back, or does it again, and finds the tree as it was.
    fn turn(&mut self, again: bool, expected: &Tree, dice: &mut Dice) {
        let undoing = if again {
            self.stack.redo()
        } else {
            self.stack.undo()
        };
        let before = self.there();
        let outcome = self.run(Task::Undo(undoing.unwrap()), false, dice);
        self.stack.record(outcome.record.clone().unwrap());
        self.check(&before);
        self.check_outside();
        assert_eq!(
            difference(expected, &self.tree(), self.alike.as_deref()),
            ""
        );
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
    }
}

impl Drop for World {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("what was done:\n{}", self.said.join("\n"));
        }
        // The outside is beside the tree, and goes with it.
    }
}

/// Answers whatever any of `jobs` asks until all are at their end. One that stands in line waits for
/// the answer to another too.
fn finish(jobs: &[Job], dice: &mut Dice) {
    while !jobs.iter().all(Job::is_finished) {
        for job in jobs {
            if let Phase::Asking(_) = job.progress().phase {
                job.answer(Answer {
                    conflict: conflict(dice),
                    for_all: dice.once_in(3),
                });
            }
        }
        std::thread::sleep(Duration::from_micros(50));
    }
}

/// Names of which many meet, and some that are odd.
fn name(dice: &mut Dice) -> OsString {
    const FEW: [&str; 12] = [
        "a", "b", "A", "a (1)", "b.txt", "B.txt", "a.tar.gz", "é", "e\u{301}", "-rf", ".a", "x y",
    ];
    match dice.below(20) {
        0 => dice.name().into(),
        1 => "l".repeat(255).into(),
        #[cfg(target_os = "linux")]
        2 => std::os::unix::ffi::OsStringExt::from_vec(b"no text \xff".to_vec()),
        _ => (*dice.one_of(&FEW)).into(),
    }
}

fn conflict(dice: &mut Dice) -> Conflict {
    match dice.below(6) {
        0 => Conflict::KeepBoth,
        1 => Conflict::Replace,
        2 => Conflict::ReplaceOlder,
        3 => Conflict::Skip,
        4 => Conflict::Merge,
        _ => Conflict::Rename(name(dice)),
    }
}

fn transfer(sources: Vec<PathBuf>, into: PathBuf, dice: &mut Dice) -> Transfer {
    let conflict = |dice: &mut Dice| match dice.below(4) {
        0 => Conflict::Ask,
        1 => Conflict::Merge,
        _ => conflict(dice),
    };
    let decided = sources.iter().filter(|_| dice.once_in(4)).cloned();
    let decided: Vec<PathBuf> = decided.collect();
    let decided: HashMap<_, _> = decided
        .into_iter()
        .map(|path| (path, conflict(dice)))
        .collect();
    Transfer {
        decided,
        otherwise: conflict(dice),
        ..Transfer::new(sources, into)
    }
}

/// New names for all of `paths`: made up, or those of each other.
fn names_for(paths: &[PathBuf], dice: &mut Dice) -> Vec<(PathBuf, OsString)> {
    let old: Vec<&OsStr> = paths.iter().filter_map(|path| path.file_name()).collect();
    let turn = dice.below(old.len());
    let named = paths.iter().enumerate().map(|(index, path)| {
        let new = if turn == 0 {
            name(dice)
        } else {
            old[(index + turn) % old.len()].to_owned()
        };
        (path.clone(), new)
    });
    named.collect()
}

/// `path` as its disk tells it from others. Known limit: where a disk takes "B.txt" and "b.txt" for
/// one, what "B.txt" replaced comes back with that name. The trash knows only that path of it. On Linux
/// only the made-up disk at `alike` is one.
fn told_apart(path: &Path, alike: Option<&Path>) -> PathBuf {
    if cfg!(target_os = "linux") && !alike.is_some_and(|disk| path.starts_with(disk)) {
        return path.to_path_buf();
    }
    folded_path(path)
}

fn difference(expected: &Tree, found: &Tree, alike: Option<&Path>) -> String {
    use std::fmt::Write;

    let by_name = |tree: &Tree| -> Tree {
        let things = tree.iter();
        let things = things.map(|(path, thing)| (told_apart(path, alike), thing.clone()));
        things.collect()
    };
    let (expected, found) = (&by_name(expected), &by_name(found));
    let mut out = String::new();
    for (path, thing) in expected {
        if found.get(path) != Some(thing) {
            let _ = write!(out, "\n- {}: {thing:?}", path.display());
        }
    }
    for (path, thing) in found {
        if expected.get(path) != Some(thing) {
            let _ = write!(out, "\n+ {}: {thing:?}", path.display());
        }
    }
    out
}

/// Whatever is asked for, and also when it fails or is stopped: nothing is lost, Undo gives back
/// what was there and Redo what was done, each time and all the way.
#[test]
fn everything_can_be_taken_back_and_done_again() {
    goes_both_ways(100, || Some(Fixture::new("always")));
}

/// As most disks of macOS and Windows are.
#[test]
fn everything_can_be_taken_back_where_two_spellings_are_one_name() {
    goes_both_ways(30, || Fixture::on_caseless("always-alike"));
}

/// Does things in each of the made-up trees, takes all of them back and does them again.
fn goes_both_ways(count: u64, fixture: impl Fn() -> Option<Fixture>) {
    cases(count, |dice| {
        let Some(f) = fixture() else {
            return;
        };
        let far = f.far.clone().filter(|_| dice.once_in(2));
        // Not one to read only: no system lets its owner move that to another folder.
        let mut world = World::new(f, far, &[0o700, 0o770], dice);
        world.alike = world.f.is_caseless().then(|| world.tops[0].clone());
        let mut trees = vec![world.tree()];
        // Most are short, as each step is done four times and looked at each time.
        let steps = if dice.once_in(8) { 6 } else { 2 };
        for _ in 0..=dice.below(steps) {
            let Some(task) = world.task(dice) else {
                continue;
            };
            let (before, there) = (world.tree(), world.there());
            let stops = dice.once_in(6);
            let outcome = world.run(task, stops, dice);
            world.check(&there);
            world.check_outside();
            let after = world.tree();
            let Some(record) = outcome.record else {
                assert_eq!(
                    difference(&before, &after, world.alike.as_deref()),
                    "",
                    "but nothing to take back"
                );
                continue;
            };
            assert!(matches!(record, Record::New(_)));
            world.stack.record(record);
            world.turn(false, &before, dice);
            world.turn(true, &after, dice);
            trees.push(after);
        }
        for tree in trees.iter().rev().skip(1) {
            world.turn(false, tree, dice);
        }
        for tree in trees.iter().skip(1) {
            world.turn(true, tree, dice);
        }
    });
}

/// What somebody else did while a job ran: what is no longer anywhere because of that, and what is
/// there instead.
#[derive(Default)]
struct Meddled {
    gone: BTreeSet<Vec<u8>>,
    new: BTreeSet<Vec<u8>>,
    said: Vec<String>,
}

/// Another program at work in the same folders: it writes files, moves things, and puts a link
/// where a folder was.
fn meddle(paths: &[PathBuf], outside: &Path, number: u32, dice: &mut Dice) -> Meddled {
    let mut done = Meddled::default();
    for turn in 0..=dice.below(4) {
        std::thread::sleep(Duration::from_micros(dice.below(400) as u64));
        let path = dice.one_of(paths);
        let free = path.with_file_name(format!("theirs {number} {turn}"));
        let Ok(about) = fs::symlink_metadata(path) else {
            continue;
        };
        // By way of a link that was put there before.
        if !path
            .parent()
            .unwrap()
            .canonicalize()
            .is_ok_and(|real| !real.starts_with(outside))
        {
            continue;
        }
        let what = match dice.below(3) {
            0 if about.is_file() => {
                let Ok(old) = fs::read(path) else { continue };
                let new = format!("theirs {number} {turn}\n").into_bytes();
                // In place, as an editor does that keeps the file.
                let file = fs::File::options().write(true).open(path);
                let Ok(mut file) = file else { continue };
                done.new.remove(&old);
                done.gone.insert(short(old));
                if file.set_len(0).and_then(|()| file.write_all(&new)).is_ok() {
                    done.new.insert(new);
                }
                "wrote"
            }
            1 => {
                if maia_base::files::rename_new(path, &free).is_err() {
                    continue;
                }
                "moved"
            }
            _ if about.is_dir() => {
                if maia_base::files::rename_new(path, &free).is_err() {
                    continue;
                }
                // The folder it was in may have gone just now.
                #[cfg(unix)]
                let _ = std::os::unix::fs::symlink(outside.join("folder"), path);
                #[cfg(windows)]
                let _ = std::os::windows::fs::symlink_dir(outside.join("folder"), path);
                "put a link at"
            }
            _ => continue,
        };
        done.said
            .push(format!("  others {what} {}", path.display()));
    }
    done
}

/// Whoever else is at work in the same folders, another job too: nothing is lost by us, nothing of
/// ours is left over, and no job goes through a link to what nobody named. A path that was named
/// leads where it leads by the time the job comes to it, so `a` in the folder outside may go to the
/// trash or get company; what is beside it stays.
#[test]
fn nothing_is_lost_whoever_else_is_at_work() {
    cases(100, |dice| {
        let f = Fixture::new("meddled");
        let far = f.far.clone().filter(|_| dice.once_in(2));
        let mut world = World::new(f, far, &[0o700, 0o500], dice);
        for number in 0..=dice.below(5) as u32 {
            let paths: Vec<PathBuf> = world.tree().into_keys().collect();
            if paths.is_empty() {
                world.add(dice);
                continue;
            }
            let mut there = world.there();
            let tasks: Vec<Task> = (0..=dice.below(2))
                .filter_map(|_| match dice.below(5) {
                    0 => world.stack.undo().map(Task::Undo),
                    1 => world.stack.redo().map(Task::Undo),
                    _ => world.task(dice),
                })
                .collect();
            let said = tasks.iter().map(|task| format!("{task:?}"));
            world.said.extend(said);
            let start = |task| world.f.engine.start(task, false);
            let jobs: Vec<Job> = tasks.into_iter().map(start).collect();
            let done = meddle(&paths, &world.outside, number, dice);
            if let Some(first) = jobs.first().filter(|_| dice.once_in(5)) {
                first.cancel();
            }
            finish(&jobs, dice);
            for job in &jobs {
                let outcome = over(job);
                let problems = outcome.problems.iter().map(|it| format!("    {it}"));
                world.said.extend(problems);
                if let Some(record) = outcome.record {
                    world.stack.record(record);
                }
            }
            world.said.extend(done.said);
            there.retain(|one| !done.gone.contains(one));
            there.extend(done.new);
            world.check(&there);
            let never = fs::read(world.outside.join("folder/never named"));
            assert_eq!(never.unwrap(), b"nor this", "went through a link");
        }
    });
}

/// The program itself ends while it moves things to another disk, over what is there: each file is
/// whole where it was or where it goes, and what it replaces is there or in the trash.
#[test]
fn killed_in_a_move_to_another_disk_every_file_is_somewhere() {
    const HERE: &str = "MAIA_TEST_KILLED_MOVE";
    const COUNT: usize = 400;
    let engine = |top: &Path, far: &Path| {
        let trash = Trash::at(&top.join("Trash"), &[far.to_path_buf()]);
        Engine::new(trash, Tools::system(), Wake::none())
    };
    if let Some(here) = std::env::var_os(HERE) {
        let paths: Vec<PathBuf> = std::env::split_paths(&here).collect();
        let [root, far] = paths.as_slice() else {
            panic!("{paths:?}")
        };
        let sources = (0..COUNT).map(|n| root.join(n.to_string()));
        let mut all = Transfer::new(sources.collect(), far);
        all.otherwise = Conflict::Replace;
        let top = root.parent().unwrap();
        engine(top, far).start(Task::Move(all), false).wait();
        return;
    }
    let ended = Cell::new(0);
    if Fixture::new("killed-move").other_disk().is_none() {
        return;
    }
    cases(8, |dice| {
        let f = Fixture::new("killed-move");
        let Some(far) = f.other_disk().cloned() else {
            return;
        };
        let content = |what: &str, n: usize| format!("{what} {n}\n").repeat(300);
        for n in 0..COUNT {
            f.write(&n.to_string(), &content("new", n));
            fs::write(far.join(n.to_string()), content("old", n)).unwrap();
        }
        let cancel = Cancel::new();
        let test = "tests::killed_in_a_move_to_another_disk_every_file_is_somewhere";
        let here = std::env::join_paths([f.root(), &far]).unwrap();
        let child = Tool::program(&std::env::current_exe().unwrap()).unwrap();
        let child = child
            .args(["--exact", test])
            .env(HERE, here)
            .cancel(&cancel);
        let was_killed = std::thread::scope(|scope| {
            let ran = scope.spawn(|| child.run());
            if dice.once_in(2) {
                std::thread::sleep(Duration::from_millis(5 + dice.below(120) as u64));
            } else {
                // While the originals go, which is soon over.
                let first = f.path("0");
                while first.exists() && !ran.is_finished() {
                    std::thread::yield_now();
                }
            }
            cancel.cancel();
            ran.join().unwrap().is_err()
        });
        ended.set(ended.get() + usize::from(was_killed));
        // Whole, and not only the beginning.
        let mut there = BTreeSet::new();
        // Where a system keeps what is in its trash: in a folder of that, or in the trash itself.
        let bins = f.trash.folders().into_iter();
        let bins = bins.flat_map(|bin| [bin.join("files"), bin]);
        for folder in bins.chain([f.root().to_path_buf(), far]) {
            for entry in fs::read_dir(folder).into_iter().flatten() {
                let path = entry.unwrap().path();
                if path.is_file() {
                    there.insert(fs::read(path).unwrap());
                }
            }
        }
        for n in 0..COUNT {
            for what in ["new", "old"] {
                assert!(there.contains(content(what, n).as_bytes()), "{what} {n}");
            }
        }
    });
    assert!(ended.get() > 0, "it was never killed on the way");
}
