use std::fs::File;
use std::process::Stdio;

use maia_base::tool::{Running, Tool};

use super::*;
use crate::testing::{Tree, until};

const SOON: Duration = Duration::from_secs(5);

/// Runs a copy of `sleep` called `name`, in `folder`, with `input` open.
fn sleeper(tree: &Tree, name: &str, folder: &str, input: Stdio) -> Option<Running> {
    let sleep = ["/usr/bin/sleep", "/bin/sleep"].map(Path::new);
    let sleep = sleep.into_iter().find(|path| path.exists());
    let sleep = maia_testkit::found("sleep", sleep)?;
    let program = tree.path("bin").join(name);
    std::fs::create_dir_all(tree.path("bin")).unwrap();
    std::fs::copy(sleep, &program).unwrap();
    // While another test starts a program, that has the copy open for writing for a moment.
    let mut input = Some(input);
    let running = until(|| {
        let ready = File::options().read(true).open(&program).is_ok();
        let tool = Tool::program(&program)
            .ok()?
            .arg("30")
            .within(&tree.path(folder));
        ready
            .then(|| {
                tool.start(
                    input.take().unwrap_or(Stdio::null()),
                    Stdio::null(),
                    Stdio::null(),
                )
            })
            .and_then(Result::ok)
    });
    until(|| read(running.child.id()).filter(|process| process.name == name));
    Some(running)
}

fn holds(paths: &[PathBuf], pids: &[u32]) -> Vec<(u32, How, PathBuf)> {
    of_paths(paths, pids)
        .into_iter()
        .map(|(process, hold)| (process.pid, hold.how, hold.below))
        .collect()
}

fn of_paths(paths: &[PathBuf], pids: &[u32]) -> Vec<(Process, Hold)> {
    holding_of(paths, pids, &Cancel::new())
}

#[test]
fn programs_are_found_by_how_they_hold_a_path() {
    let tree = Tree::new();
    tree.file("Photos/beach.jpg", "jpeg");
    tree.file("notes.txt", "words");
    tree.file("other.txt", "else");
    tree.link(tree.path("Photos"), "to photos");
    let notes = File::open(tree.path("notes.txt")).unwrap();
    let Some(one) = sleeper(&tree, "napper with a long name", "Photos", notes.into()) else {
        return;
    };
    let one = one.child.id();
    let pids = [one, std::process::id()];
    let of = |path: &str| holds(&[tree.path(path)], &pids);
    assert_eq!(of("Photos"), [(one, How::Inside, "".into())]);
    assert_eq!(of("to photos"), of("Photos"), "a link to it");
    assert_eq!(of("notes.txt"), [(one, How::Open, "".into())]);
    assert_eq!(
        of("bin"),
        [(one, How::Runs, "napper with a long name".into())]
    );
    assert_eq!(of("other.txt"), []);
    let (process, hold) = of_paths(&[tree.root().to_path_buf()], &pids).remove(0);
    assert_eq!(hold.text(), "working in Photos");
    assert!(process.is_mine);
    assert_eq!(
        (process.pid, &*process.name),
        (one, "napper with a long name")
    );
    assert!(all().contains(&one) && !all().contains(&std::process::id()));
}

#[test]
fn only_the_program_asked_about_is_stopped() {
    let tree = Tree::new();
    let Some(mut running) = sleeper(&tree, "napper", "", Stdio::null()) else {
        return;
    };
    let process = read(running.child.id()).unwrap();
    let stale = Process {
        start: process.start + 1,
        ..process.clone()
    };
    assert!(stale.stop(true, SOON), "the one asked about is gone");
    assert!(process.is_alive(), "and the one with its number is let be");
    assert!(process.stop(false, SOON));
    assert!(!process.is_alive());
    running.child.wait().unwrap();
    assert!(process.stop(false, SOON));
    let own = read(std::process::id()).unwrap();
    assert!(!own.stop(false, SOON));
}
