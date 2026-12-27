use std::fs::File;
use std::process::Stdio;

use maia_base::tool::Tool;

use super::*;
use crate::testing::{Tree, until};

#[test]
fn a_program_that_stays_is_made_to_end() {
    let tree = Tree::new();
    // Tells that it is ready with a file, and does not end when asked.
    let program = maia_testkit::stand_in(
        tree.root(),
        "stay",
        "trap '' TERM; echo > ready; while :; do sleep 1; done",
    );
    let busy = tree.folder("busy");
    let notes = tree.file("notes.txt", "words");
    let running = until(|| {
        let tool = Tool::program(&program).unwrap().within(&busy);
        let input = File::open(&notes).unwrap().into();
        tool.start(input, Stdio::null(), Stdio::null()).ok()
    });
    until(|| tree.path("busy/ready").exists().then_some(()));
    let mut holders = Holders::start(What::Paths(vec![tree.path("busy")]), Wake::none());
    assert_eq!(holders.title(), "What's using “busy”");
    assert_eq!(holders.empty_note(), "Looking…");
    until(|| holders.poll().then_some(()));
    // What it started works there too.
    let row = |holders: &Holders| {
        let mut rows = (0..holders.count()).filter_map(|at| holders.row(at));
        let it = |row: &&Row| {
            let process = row.process.as_ref();
            process.is_some_and(|process| process.pid == running.child.id())
        };
        rows.find(it).cloned()
    };
    let Some(Row {
        process: Some(process),
        hold: Some(hold),
        ..
    }) = row(&holders)
    else {
        panic!("it was not found");
    };
    assert!(process.is_mine);
    assert_eq!(
        (hold.how, hold.text()),
        (How::Inside, "working in it".into())
    );
    let mut files = Holders::start(What::Paths(vec![notes]), Wake::none());
    until(|| files.poll().then_some(()));
    let how = row(&files).and_then(|row| row.hold).map(|hold| hold.how);
    assert_eq!(how, Some(How::Open));
    holders.stop(&process, false);
    assert!(holders.is_stopping(&process));
    let outlasted = until(|| {
        holders.poll();
        holders.take_outlasted()
    });
    assert_eq!(outlasted, process);
    assert!(holders.is_stubborn(&process) && process.is_alive());
    assert!(holders.said().unwrap().ends_with("is still running"));
    holders.stop(&process, true);
    until(|| {
        holders.poll();
        (holders.said()?.starts_with("Stopped") && row(&holders).is_none()).then_some(())
    });
    assert!(!process.is_alive());
}

#[test]
fn what_an_earlier_look_found_is_not_listed() {
    let mut holders = Holders::start(What::Paths(Vec::new()), Wake::none());
    let old = holders.looks;
    // Something was stopped while it looked, so it looks again.
    holders.look();
    holders
        .tell
        .send(News::Rows(old, vec![row(80, "gone")]))
        .unwrap();
    until(|| {
        holders.poll();
        holders.looking.is_none().then_some(())
    });
    assert_eq!(holders.count(), 0);
}

fn row(number: u16, name: &str) -> Row {
    Row {
        process: Some(Process {
            pid: 1,
            start: 1,
            name: name.into(),
            is_mine: false,
            owner: None,
        }),
        hold: None,
        port: Some(Port {
            tcp: true,
            address: [0, 0, 0, 0].into(),
            number,
            owner: None,
        }),
    }
}

#[test]
fn rows_are_found_by_port_and_by_name() {
    let rows = vec![row(8080, "Web"), row(80, "nginx"), row(180, "web-old")];
    let mut holders = Holders::known(What::Ports, rows);
    let mut found = |query: &str| -> Vec<u16> {
        holders.ask(query);
        (0..holders.count())
            .filter_map(|at| Some(holders.row(at)?.port.as_ref()?.number))
            .collect()
    };
    assert_eq!(found("80"), [8080, 80]);
    assert_eq!(found(" WEB"), [8080, 180]);
    assert_eq!(found("").len(), 3);
}
