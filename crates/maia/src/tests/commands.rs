//! Every command does something.

use std::fmt::Write as _;
use std::panic::catch_unwind;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use maia_config::Command;

use super::Stage;
use crate::git::demo;

/// What a person could notice, in words: what is drawn, what is chosen, what is kept, what is on
/// the disk, and what was handed to other programs.
fn seen(stage: &mut Stage) -> String {
    let mut out = String::new();
    for it in stage.window.elements().iter().filter(|it| !it.exiting) {
        let says = (it.role, &it.key, &it.label, &it.text, it.focused);
        let fill = it.effective_fill;
        writeln!(out, "{says:?} {:?} {fill:?}", it.rect).unwrap();
    }
    let copied = stage.window.take_copy_request();
    let app = stage.app();
    let tab = app.tab();
    let chosen: Vec<u32> = tab.choice.marks.iter().collect();
    write!(
        out,
        "{:?} {:?} {:?} {chosen:?} {:?} {:?} {copied:?} {:?}",
        app.settings, app.saved, tab.settings, tab.choice.cursor, tab.path, app.underway.cut
    )
    .unwrap();
    // The checks in menus.
    for command in Command::ALL {
        write!(out, "{:?}", app.is_on(*command)).unwrap();
    }
    let home = app.engines.around.folders.home.clone();
    let mut folders = vec![home];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let kind = entry.file_type().unwrap();
            write!(out, "{}", entry.path().display()).unwrap();
            if kind.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    out
}

/// The same once nothing changes by itself any more: a repository is read, a shell greets. What
/// went on changing would make every command look as if it did something.
fn settled(place: &str, stage: &mut Stage) -> String {
    let mut before = seen(stage);
    let mut same = 0;
    for _ in 0..400 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        stage.rest();
        let now = seen(stage);
        same = if now == before { same + 1 } else { 0 };
        if same == 12 {
            return now;
        }
        before = now;
    }
    panic!("{place} never comes to rest");
}

/// A window to try commands in, and a name for it.
type Place = (&'static str, fn() -> Stage);

fn files() -> Stage {
    let mut stage = Stage::new(&["one.txt", "two.txt", "three.png", "sub/inner.txt", "zed/"]);
    stage.choose("two.txt");
    stage
}

fn folder() -> Stage {
    let mut stage = files();
    stage.choose("sub");
    stage
}

fn below() -> Stage {
    let mut stage = files();
    stage.go("sub");
    stage.run(Command::SelectAll);
    stage.run(Command::AddToShelf);
    stage
}

/// Several tabs and panels, and something closed behind.
fn full() -> Stage {
    let mut stage = files();
    stage.run(Command::SplitRight);
    for _ in 0..8 {
        stage.run(Command::NewTab);
    }
    stage.run(Command::CloseTab);
    stage.run(Command::Tab2);
    stage.choose("one.txt");
    stage
}

/// In groups, by size and large.
fn arranged() -> Stage {
    let mut stage = files();
    for command in [
        Command::GroupType,
        Command::SortSizeDesc,
        Command::ViewLarge,
    ] {
        stage.run(command);
    }
    stage
}

fn folded() -> Stage {
    let mut stage = arranged();
    stage.run(Command::GroupCollapseAll);
    stage
}

/// Back from another folder, in the first of two tabs.
fn went() -> Stage {
    let mut stage = files();
    stage.run(Command::NewTab);
    stage.run(Command::Tab1);
    stage.go("sub");
    stage.run(Command::Back);
    stage
}

/// A repository, with a changed file of it inspected.
fn repository() -> Stage {
    let mut stage = Stage::harbor(demo::changed);
    stage.go("harbor/src");
    stage.press("space");
    stage.pick("src/tide.rs");
    stage
}

/// Code beside the list, and secrets.
fn code() -> Stage {
    let mut stage = files();
    let line = "    let far = \"a line that is too long to be shown whole beside a list\";\n";
    std::fs::write(stage.path("a.rs"), line.repeat(200)).unwrap();
    stage.press("space");
    stage.choose("a.rs");
    stage
}

fn secrets() -> Stage {
    let mut stage = files();
    std::fs::write(stage.path("keys.env"), "TOKEN=invented\n").unwrap();
    stage.press("space");
    stage.choose("keys.env");
    stage
}

fn picture() -> Stage {
    let mut stage = files();
    let photo = include_bytes!("../../../maia-media/samples/passes.png");
    std::fs::write(stage.path("photo.png"), photo).unwrap();
    stage.press("space");
    stage.choose("photo.png");
    stage
}

fn untracked() -> Stage {
    let mut stage = Stage::harbor(demo::changed);
    stage.write_file("own.log", "x");
    stage.run(Command::Refresh);
    stage.pick("own.log");
    stage
}

fn terminals() -> Stage {
    let mut stage = files();
    stage.run(Command::TerminalPanel);
    stage.run(Command::NewTerminal);
    stage
}

/// With the history of the repository beside the files.
fn history() -> Stage {
    let mut stage = Stage::harbor(demo::clean);
    stage.run(Command::GitHistory);
    stage
}

const PLACES: [Place; 14] = [
    ("files", files),
    ("folder", folder),
    ("below", below),
    ("full", full),
    ("arranged", arranged),
    ("folded", folded),
    ("went", went),
    ("repository", repository),
    ("code", code),
    ("secrets", secrets),
    ("picture", picture),
    ("untracked", untracked),
    ("terminals", terminals),
    ("history", history),
];

/// Commands that do what cannot be seen here, and why.
const UNSEEN: &[(Command, &str)] = &[
    (Command::Quit, "it ends the program"),
    (Command::Refresh, "a folder that is watched is never behind"),
    (Command::Paste, "the clipboard is empty"),
];

#[test]
fn every_command_does_something() {
    let next = AtomicUsize::new(0);
    let wrong = Mutex::new(Vec::new());
    let walk = || {
        while let Some(&command) = Command::ALL.get(next.fetch_add(1, Ordering::Relaxed)) {
            // One that never comes to rest is told by its name, like the others.
            let what = catch_unwind(|| wrong_with(command)).unwrap_or(Some("fails"));
            if let Some(what) = what {
                let id = command.info().id;
                wrong.lock().unwrap().push(format!("{id}: {what}"));
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(walk);
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn wrong_with(command: Command) -> Option<&'static str> {
    if !command.is_here() {
        let is_offered = files().app().can(command);
        return is_offered.then_some("is offered on a system that has it not");
    }
    let mut taken = false;
    files()
        .window
        .update(|app, tx| taken = app.hand_out(command, tx));
    if !taken {
        return Some("no part of the window does it");
    }
    if UNSEEN.iter().any(|(unseen, _)| *unseen == command) {
        return None;
    }
    let does = PLACES.iter().any(|(name, open)| {
        let mut stage = open();
        // Some wait for an answer from outside, with something turning.
        stage.app().settings.animations = false;
        stage.app().keep_settings();
        let before = settled(name, &mut stage);
        stage.run(command);
        before != seen(&mut stage)
    });
    (!does).then_some("changes nothing anywhere")
}
