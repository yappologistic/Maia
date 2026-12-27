use std::fs;
use std::path::PathBuf;

use maia_config::Command;
use maia_ops::{Phase, Transfer};

use super::panel::waiting;
use super::*;
use crate::files::scenes;
use crate::tests::Stage;

fn phases(stage: &mut Stage) -> Vec<Phase> {
    let running = &stage.app().jobs.running;
    running.iter().map(|it| it.job.progress().phase).collect()
}

fn labels(stage: &mut Stage) -> Vec<String> {
    let waiting = waiting(stage.app());
    waiting.iter().map(|it| it.job.label.what.clone()).collect()
}

fn into(stage: &Stage) -> PathBuf {
    stage.folder.path().join("state/scenes/jobs/Backup")
}

fn count(folder: PathBuf) -> usize {
    fs::read_dir(folder).unwrap().count()
}

fn until(stage: &mut Stage, is: impl Fn(&mut Stage) -> bool) {
    for _ in 0..4_000 {
        stage.window.frame(0.02);
        if is(stage) {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("it never comes to that");
}

#[test]
fn jobs_are_paused_put_in_order_and_given_up_from_their_panel() {
    let mut stage = Stage::new(&["Documents/a.txt"]);
    stage.window.update(|app, _| scenes::chip(app));
    stage.rest();
    assert!(stage.shows("3 jobs"), "no chip");
    stage.click("transfers");
    assert!(stage.shows("Paused") && stage.shows("Waiting · 2"));
    assert_eq!(labels(&mut stage).first().unwrap(), "Invoices 2025");
    // Past the one at work, the first in line goes behind the second.
    stage.press("down");
    stage.press("down");
    stage.press("alt down");
    assert_eq!(labels(&mut stage).last().unwrap(), "Invoices 2025");
    // The one the keyboard is at is given up.
    stage.press("delete");
    until(&mut stage, |stage| stage.app().jobs.running.len() == 2);
    // The one that is left does not wait any longer than it is told to.
    let left = stage.app().jobs.running[1].job.id;
    stage.click(&format!("job/{left}/now"));
    until(&mut stage, |stage| stage.app().jobs.running.len() == 1);
    assert!(
        into(&stage)
            .join("Recordings of the choir, unedited")
            .is_dir()
    );
    assert!(!into(&stage).join("Invoices 2025").exists());

    let first = stage.app().jobs.running[0].job.id;
    assert_eq!(phases(&mut stage), [Phase::Paused]);
    stage.click(&format!("job/{first}/cancel"));
    until(&mut stage, |stage| stage.app().jobs.running.is_empty());
    assert_eq!(count(into(&stage)), 1, "half a film was left");
    let film = stage.folder.path();
    assert!(
        film.join("state/scenes/jobs/Autumn by the lake.mkv")
            .is_file()
    );
}

#[test]
fn space_pauses_all_and_has_them_go_on() {
    let mut stage = Stage::new(&["Documents/a.txt"]);
    stage.window.update(|app, _| scenes::jobs(app));
    stage.rest();
    assert_eq!(phases(&mut stage)[0], Phase::Paused);
    stage.press("space");
    until(&mut stage, |stage| stage.app().jobs.running.is_empty());
    assert_eq!(count(into(&stage)), 3);
}

#[test]
fn the_keys_reach_every_job() {
    let mut stage = Stage::new(&["Documents/a.txt"]);
    stage.window.update(|app, _| scenes::jobs(app));
    stage.rest();
    let running = phases(&mut stage).len();
    // The first is paused, and Return has it go on.
    stage.press("down");
    stage.strike("enter");
    until(&mut stage, |stage| {
        stage.app().jobs.running.len() < running || !matches!(phases(stage)[0], Phase::Paused)
    });
}

#[test]
fn a_waiting_job_is_carried_to_another_place() {
    let mut stage = Stage::new(&["Documents/a.txt"]);
    stage.window.update(|app, _| scenes::jobs(app));
    stage.rest();
    let first = waiting(stage.app())[0].job.id;
    let (x, y) = stage.at(&format!("job/{first}/grip"));
    stage.carry((x, y), (x, y + 40.0));
    assert_eq!(waiting(stage.app())[1].job.id, first);
}

#[test]
fn what_failed_is_told_and_done_again() {
    let mut stage = Stage::new(&["a.txt", "into/"]);
    let gone = stage.path("b.txt");
    let transfer = Transfer::new(vec![stage.path("a.txt"), gone.clone()], stage.path("into"));
    stage
        .window
        .update(|app, _| app.start(Task::Copy(transfer), Some("Copied".into())));
    stage.rest();
    assert!(stage.is("into/a.txt"));
    assert!(stage.shows("1 problem"), "nobody is told");
    fs::write(&gone, "here now").unwrap();
    stage.run(Command::Transfers);
    let id = stage.app().files.transfers.ended[0].id;
    stage.click(&format!("job/{id}/again"));
    assert!(stage.is("into/b.txt") && !stage.is("into/a (1).txt"));
    stage.press("escape");
    assert!(!stage.shows("1 problem"), "it was looked at");
}

#[test]
fn what_an_archive_could_not_hold_is_told_in_the_panel() {
    let mut stage = Stage::new(&["box/a.txt"]);
    if !stage.lend(&["bsdtar", "7z"]) {
        return;
    }
    if !maia_testkit::pipe(&stage.path("box/s")) {
        return;
    }
    let task = Task::Compress {
        sources: vec![stage.path("box")],
        to: stage.path("box.zip"),
        level: maia_ops::archive::Level::Fast,
        password: None,
    };
    // The caller's own words do not keep it from being told.
    let done = Some("Compressed box".into());
    stage.window.update(|app, _| app.start(task, done));
    stage.comes_to("it is packed", |stage| stage.is("box.zip"));
    stage.rest();
    assert!(stage.shows("Compressed box. “s” was left out, as it is a pipe"));
    stage.run(Command::Transfers);
    let remark = stage.app().files.transfers.ended[0].remarks[0].to_string();
    stage.sees(&remark);
}
