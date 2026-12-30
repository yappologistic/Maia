use super::*;

/// The repository with a remote beside it, a folder on the same disk that has all branches.
fn with_remote() -> Stage {
    let mut stage = Stage::harbor(demo::clean);
    let remote = stage.path("remote.git");
    let remote = remote.to_str().unwrap();
    stage.git(&["init", "--quiet", "--bare", remote]);
    stage.git(&["remote", "set-url", "origin", remote]);
    stage.git(&["push", "--quiet", "origin", "main~1:refs/heads/main"]);
    stage.git(&["fetch", "--quiet"]);
    stage.run(Command::Refresh);
    stage.app().pages.fills = true;
    stage
}

/// Someone else adds a commit with the file `name` to the branch on the remote.
fn someone_adds(stage: &Stage, name: &str) {
    let other = stage.path(&format!("other-{name}"));
    let remote = stage.path("remote.git");
    let (at, remote) = (other.to_str().unwrap(), remote.to_str().unwrap());
    stage.git(&["clone", "--quiet", "--branch", "main", remote, at]);
    std::fs::write(other.join(name), "from afar\n").unwrap();
    stage.git(&["-C", at, "add", "."]);
    stage.git(&["-C", at, "commit", "--quiet", "-m", &format!("Add {name}")]);
    stage.git(&["-C", at, "push", "--quiet"]);
}

fn on_remote(stage: &Stage) -> String {
    let remote = stage.path("remote.git");
    let log = ["log", "-1", "--format=%s", "main"];
    stage.git(&[&["--git-dir", remote.to_str().unwrap()][..], &log[..]].concat())
}

fn head(stage: &Stage) -> String {
    stage.git(&["log", "-1", "--format=%s"])
}

#[test]
fn commits_go_to_the_remote_and_come_from_there() {
    let mut stage = with_remote();
    stage.run(Command::GitBranches);
    stage.click("branches/push");
    until(&mut stage, |stage| {
        on_remote(stage) == "Read when the ships are due"
    });
    until(&mut stage, |stage| !stage.shows("Push 1"));
    someone_adds(&stage, "buoy.txt");
    stage.click("branches/fetch");
    until(&mut stage, |stage| stage.shows("Pull 1"));
    assert!(stage.shows("\u{2193}1"), "beside the branch too");
    assert_eq!(head(&stage), "Read when the ships are due");
    stage.click("branches/pull");
    until(&mut stage, |stage| head(stage) == "Add buoy.txt");
    stage.press("escape");
    until(&mut stage, |stage| {
        stage.names().contains(&"buoy.txt".into())
    });
    // The same from the page of the repository.
    someone_adds(&stage, "ropes.txt");
    stage.run(Command::GitHistory);
    tap(&mut stage, "pull");
    until(&mut stage, |stage| stage.shows("Add ropes.txt"));
}

#[test]
fn when_both_sides_moved_on_the_person_chooses() {
    let mut stage = with_remote();
    someone_adds(&stage, "buoy.txt");
    stage.run(Command::GitHistory);
    tap(&mut stage, "pull");
    let both = "This branch and its remote have both moved on";
    until(&mut stage, |stage| stage.shows(both));
    // It comes when git has answered. An Enter that was meant for something else changes nothing.
    let before = head(&stage);
    stage.press("enter");
    assert!(!stage.shows(both));
    assert_eq!(head(&stage), before);
    tap(&mut stage, "pull");
    until(&mut stage, |stage| stage.shows(both));
    stage.click("refusal/rebase");
    until(&mut stage, |stage| {
        stage.git(&["log", "-1", "--format=%s", "HEAD~1"]) == "Add buoy.txt"
    });
    // A push that would lose what is there offers to pull first.
    someone_adds(&stage, "ropes.txt");
    tap(&mut stage, "push");
    let behind = "The remote has commits this branch doesn't";
    until(&mut stage, |stage| stage.shows(behind));
    assert_eq!(on_remote(&stage), "Add ropes.txt");
    stage.click("refusal/pull");
    until(&mut stage, |stage| stage.shows(both));
    stage.click("refusal/merge");
    until(&mut stage, |stage| head(stage).starts_with("Merge"));
    tap(&mut stage, "push");
    until(&mut stage, |stage| on_remote(stage).starts_with("Merge"));
}

#[test]
fn what_takes_long_says_so_and_can_be_stopped() {
    let mut stage = with_remote();
    let folder = stage.folder.path().to_owned();
    program(&folder, "slow", "sleep 30");
    let slow = folder.join("tools/slow");
    // The person's own setting, which nothing asks about.
    stage.git(&[
        "config",
        "--global",
        "core.sshCommand",
        slow.to_str().unwrap(),
    ]);
    stage.git(&[
        "remote",
        "set-url",
        "origin",
        "ssh://harbor.invalid/harbor.git",
    ]);
    stage.run(Command::GitBranches);
    let clicked = std::time::Instant::now();
    stage.window.click("branches/fetch");
    stage.window.frame(0.016);
    assert!(stage.shows("Fetching\u{2026}"));
    stage.click("branches/stop");
    until(&mut stage, |stage| !stage.shows("Fetching\u{2026}"));
    assert!(clicked.elapsed().as_secs() < 20, "it did not wait for it");
}
