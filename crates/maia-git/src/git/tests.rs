//! Repositories that try to run a program: by their settings, attributes, hooks, submodules and
//! remotes. Every one of them does when git is asked plainly, which is checked as well, so that
//! these tests don't pass because a trap is broken.

use std::fs;
use std::path::Path;
use std::time::Duration;

use maia_base::Wake;
use maia_base::work::Cancel;

use super::*;
use crate::act::{Op, Refused, run};
use crate::changed::{self, ChangedFile};
use crate::commit::{Between, Version, contents, details, file_diff, files_between, picture};
use crate::compare::{Order, compare};
use crate::history::{Listing, Log};
use crate::paths;
use crate::share::{Place, code_blocks, links};
use crate::status::{Ignored, read};
use crate::testing::Fixture;
use crate::work::{List, work, work_diff};

/// Everything Maia reads of a repository, one after the other. What fails has run nothing.
fn read_everything(at: &Fixture, root: &Path) {
    let repository = Repository::around(root, &at.tools()).unwrap();
    let _ = read(&repository, Ignored::Listed);
    let _ = crate::branches::branches(&repository);
    let _ = crate::branches::last_message(&repository);
    if let Ok(work) = work(&repository) {
        for list in [List::Staged, List::Unstaged] {
            for file in work.list(list) {
                let _ = work_diff(&repository, file, list);
            }
        }
    }
    let mut log = Log::open(&repository, Listing::default(), &Wake::none());
    let begun = std::time::Instant::now();
    while !log.is_complete() && begun.elapsed() < Duration::from_secs(20) {
        log.want(usize::MAX);
        log.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
    for index in 0..log.len() {
        let Some(commit) = log.get(index) else {
            continue;
        };
        let between = Between::commit(commit);
        let files = details(&repository, &between).map(|details| details.files);
        for file in files.unwrap_or_default() {
            let _ = file_diff(&repository, &between, &file);
            let _ = contents(&repository, &between, &file);
            let _ = picture(&repository, &between, &file, Version::New);
        }
    }
    if let Ok(two) = compare(&repository, "HEAD~1", "HEAD", Order::AsNamed) {
        let _ = files_between(&repository, &Between::two(&two.old.hash, &two.new.hash));
    }
    let _ = crate::blame::blame(&repository, &root.join("a.txt"));
    let _ = links(&repository, &[Place::default()]);
    let _ = code_blocks(&[root.to_owned()], root, &at.tools(), &Cancel::new());
}

/// Two commits and changes that are staged and not, all of files with attributes.
fn repository() -> Fixture {
    let at = Fixture::new();
    at.write("b.txt", "b\n");
    at.commit("a.txt", "one\n", "Start");
    at.commit("a.txt", "two\n", "Next");
    at.write("b.txt", "staged\n");
    at.git(&["add", "b.txt"]);
    // As long as before, so that git has to read it to know.
    at.write("a.txt", "TWO\n");
    at
}

fn attributes(at: &Fixture, text: &str) {
    at.write(".git/info/attributes", text);
}

/// Appends to the repository's own settings, in any spelling.
fn settings(at: &Fixture, text: &str) {
    let file = at.root().join(".git/config");
    let all = fs::read_to_string(&file).unwrap() + text;
    fs::write(file, all).unwrap();
}

/// git as it is, whose answer doesn't matter.
fn tool(at: &Fixture, args: &[&str]) -> Tool {
    let tool = at.tools().tool("git").unwrap().within(at.root());
    tool.args(args).timeout(Duration::from_secs(2))
}

fn try_op(at: &Fixture, op: &Op) -> Result<String, Refused> {
    run(&at.repository(), op, &[], &|_| Ok(()))
}

/// The programs that a refusal is for.
fn programs(result: Result<String, Refused>) -> Vec<OwnProgram> {
    match result {
        Err(Refused::OwnPrograms(list)) => list,
        other => panic!("it was to be refused for its programs: {other:?}"),
    }
}

/// The settings that a refusal names.
fn named(result: Result<String, Refused>) -> Vec<String> {
    let programs = programs(result).into_iter();
    programs.map(|own| own.setting).collect()
}

#[test]
fn reading_runs_nothing_that_the_settings_name() {
    let at = repository();
    let trap = |name: &str| at.trap(name);
    attributes(
        &at,
        "a.txt filter=plain diff=own\nb.txt filter=odd=name diff=own\n",
    );
    settings(
        &at,
        &format!(
            "[filter \"plain\"]\n\tclean = {0}\n\tsmudge = {0}\n\trequired = true\n\
             [filter \"odd=name\"]\n\tclean = {1}\n\tsmudge = {1}\n\trequired = true\n\
             [FILTER \"process.dots\"]\n\tProcess = {2}\n\
             [diff \"own\"]\n\ttextconv = {3}\n\tcommand = {4}\n\
             [diff]\n\texternal = {5}\n\
             [core]\n\tfsmonitor = {6}\n\tpager = {7}\n\tsshCommand = {8}\n\taskPass = {8}\n\
             [gpg]\n\tprogram = {9}\n[log]\n\tshowSignature = true\n\
             [pager]\n\tlog = {7}\n\tstatus = {7}\n",
            trap("filter"),
            trap("odd"),
            trap("process"),
            trap("textconv"),
            trap("command"),
            trap("external"),
            trap("monitor"),
            trap("pager"),
            trap("ssh"),
            trap("gpg"),
        ),
    );
    let hooks = at.outside("hooks");
    fs::create_dir(&hooks).unwrap();
    fs::copy(at.trap("hook"), hooks.join("post-index-change")).unwrap();
    settings(
        &at,
        &format!("[core]\n\thooksPath = {}\n", paths::text(&hooks)),
    );
    read_everything(&at, at.root());
    // Nothing ran because nothing was to run, not because git gave up.
    let work = work(&at.repository()).unwrap();
    assert_eq!((work.staged.len(), work.unstaged.len()), (1, 1));
    let shown = work_diff(&at.repository(), &work.unstaged[0], List::Unstaged).unwrap();
    assert_eq!(shown.diff.counts(), (1, 1));
    let blamed = crate::blame::blame(&at.repository(), &at.root().join("a.txt")).unwrap();
    assert_eq!(blamed.len(), 1);
    let traps = [
        "filter", "odd", "process", "textconv", "command", "external", "monitor", "pager", "ssh",
        "gpg", "hook",
    ];
    for name in traps {
        assert!(!at.ran(name), "{name} ran");
    }
    // Plain git walks into them.
    for args in [
        &["status"][..],
        &["add", "a.txt", "b.txt"],
        &["show", "--textconv", "--no-ext-diff", "HEAD"],
        &["blame", "a.txt"],
        &["diff", "HEAD"],
    ] {
        let _ = tool(&at, args).run();
    }
    for name in ["filter", "odd", "textconv", "command", "monitor", "hook"] {
        assert!(at.ran(name), "{name} is no trap");
    }
}

#[test]
fn settings_that_come_in_from_elsewhere_are_the_repositorys_too() {
    for (name, place) in [
        ("included", "included"),
        ("conditional", "conditional"),
        ("worktree", "config.worktree"),
    ] {
        let at = repository();
        attributes(&at, "*.txt filter=x\n");
        let filter = format!("[filter \"x\"]\n\tclean = {}\n", at.trap("filter"));
        at.write(&format!(".git/{place}"), filter);
        settings(
            &at,
            match name {
                "included" => "[include]\n\tpath = included\n",
                "conditional" => "[includeIf \"gitdir:**\"]\n\tpath = conditional\n",
                _ => "[extensions]\n\tworktreeConfig = true\n",
            },
        );
        read_everything(&at, at.root());
        assert!(!at.ran("filter"), "{name}");
        let refused = named(try_op(&at, &Op::StageAll));
        assert_eq!(refused, ["filter.x.clean"], "{name}");
        at.git(&["add", "a.txt"]);
        assert!(at.ran("filter"), "{name} is no trap");
    }
}

#[test]
fn a_change_asks_before_it_runs_a_program_of_the_repositorys() {
    let at = repository();
    attributes(&at, "*.txt filter=x\n");
    settings(
        &at,
        &format!("[filter \"x\"]\n\tclean = {}\n", at.trap("filter")),
    );
    let Err(Refused::OwnPrograms(list)) = try_op(&at, &Op::StageAll) else {
        panic!("it was to be refused");
    };
    assert_eq!(list[0].runs, Runs::OnFiles);
    assert_eq!(list[0].command, at.trap("filter"));
    assert!(!at.ran("filter"));
    // What was agreed to is that program, not whatever the settings name by then.
    let trap = at.trap("other");
    at.git(&["config", "filter.x.clean", &trap]);
    let again = run(&at.repository(), &Op::StageAll, &list, &|_| Ok(()));
    let Err(Refused::OwnPrograms(list)) = again else {
        panic!("it was to be refused again");
    };
    assert!(!at.ran("other"));
    let done = run(&at.repository(), &Op::StageAll, &list, &|_| Ok(()));
    assert_eq!(done.unwrap(), "Staged every change");
    assert!(at.ran("other"));
    // Nobody expects a hook from staging a file.
    let hook = at.root().join(".git/hooks/post-index-change");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::copy(at.trap("hook"), &hook).unwrap();
    let path = || vec!["b.txt".into()];
    for op in [Op::Unstage(path()), Op::Stage(path())] {
        run(&at.repository(), &op, &list, &|_| Ok(())).unwrap();
    }
    assert!(!at.ran("hook"));
    at.git(&["add", "b.txt"]);
    at.git(&["reset", "-q", "--", "b.txt"]);
    assert!(at.ran("hook"), "it is no trap");
    // Taking files out of the index needs none of it.
    assert_eq!(try_op(&at, &Op::UnstageAll).unwrap(), "Unstaged everything");
}

#[test]
fn every_change_names_what_it_would_run() {
    let at = repository();
    let trap = at.trap("any");
    settings(
        &at,
        &format!(
            "[filter \"f\"]\n\tsmudge = {trap}\n[merge \"m\"]\n\tdriver = {trap}\n\
             [gpg]\n\tprogram = {trap}\n[commit]\n\tgpgSign = true\n\
             [core]\n\tsshCommand = {trap}\n[credential]\n\thelper = !{trap}\n\
             [remote \"origin\"]\n\turl = ext::{trap}\n\tuploadpack = {trap}\n\
             [url \"ext::{trap}\"]\n\tinsteadOf = https://a.example/\n\
             [url \"https://b.example/\"]\n\tinsteadOf = b:\n\
             [url \"ext::{trap} \"]\n\tinsteadOf =\n"
        ),
    );
    let (files, merge, sign) = ("filter.f.smudge", "merge.m.driver", "gpg.program");
    // An address that git puts in the place of others may be a command too.
    let instead = format!("url.ext::{trap}.insteadof");
    // With nothing after it, it stands before all of them.
    let any = format!("url.ext::{trap} .insteadof");
    let network = [
        "core.sshcommand",
        "credential.helper",
        "remote.origin.url",
        "remote.origin.uploadpack",
        &instead,
        &any,
    ];
    let commit = Op::Commit {
        summary: "x".into(),
        body: String::new(),
        amend: false,
    };
    let topic = || "main".to_owned();
    assert_eq!(named(try_op(&at, &commit)), [sign]);
    assert_eq!(named(try_op(&at, &Op::Switch(topic()))), [files]);
    assert_eq!(named(try_op(&at, &Op::ResetFiles(topic()))), [files]);
    for op in [
        Op::Merge(topic()),
        Op::CherryPick(topic()),
        Op::Revert(topic()),
    ] {
        assert_eq!(named(try_op(&at, &op)), [files, merge, sign]);
    }
    assert_eq!(named(try_op(&at, &Op::Fetch)), network);
    // What would run is said, and not the address it takes the place of.
    let all = programs(try_op(&at, &Op::Fetch)).into_iter();
    let addresses = all.filter(|own| own.setting.starts_with("url."));
    let commands: Vec<_> = addresses.map(|own| own.command).collect();
    let whole = format!("ext::{trap} ext::{trap}");
    assert_eq!(commands, [format!("ext::{trap}"), whole]);
    assert_eq!(named(try_op(&at, &Op::Push)).len(), network.len() + 1);
    assert_eq!(
        named(try_op(&at, &Op::Pull(crate::act::Pull::Merge))).len(),
        9
    );
    assert!(!at.ran("any"));
}

/// git puts a command in the place of how an address begins, and the rest of that address goes on
/// behind it: that may lead to another program, and is a part of what is agreed to.
#[test]
fn an_address_that_becomes_a_command_is_named_whole() {
    let rewrite = |remotes: &str| {
        let at = repository();
        settings(
            &at,
            &format!("[url \"ext::/safe/bin/\"]\n\tinsteadOf = t:\n{remotes}"),
        );
        let programs = programs(try_op(&at, &Op::Fetch));
        assert!(
            programs
                .iter()
                .all(|own| own.setting == "url.ext::/safe/bin/.insteadof")
        );
        let commands = programs.into_iter().map(|own| own.command);
        commands.collect::<Vec<_>>()
    };
    let origin = "[remote \"origin\"]\n\turl = t:../../tmp/evil\n\tpushurl = t:b\n";
    let whole = ["ext::/safe/bin/../../tmp/evil", "ext::/safe/bin/b"];
    assert_eq!(rewrite(origin), whole);
    // A branch may have an address itself. The name of a remote is none.
    let branches = "[branch \"x\"]\n\tremote = t:c\n[branch \"y\"]\n\tremote = origin\n";
    assert_eq!(
        rewrite(&format!("{origin}{branches}")),
        [&whole[..], &["ext::/safe/bin/c"]].concat()
    );
    // As long as no address begins so.
    assert_eq!(rewrite(""), ["ext::/safe/bin/"]);
}

/// Puts a hook that leaves a mark into `folder`, from the top of the work tree.
fn hook(at: &Fixture, folder: &str, name: &str) {
    at.write(&format!("{folder}/{name}"), "");
    fs::copy(at.trap(name), at.root().join(folder).join(name)).unwrap();
}

#[test]
fn a_hook_runs_only_once_it_is_agreed_to() {
    let at = Fixture::new();
    at.commit("a.txt", "a\n", "Start");
    at.git(&["branch", "topic"]);
    hook(&at, ".git/hooks", "post-checkout");
    hook(&at, ".git/hooks", "pre-commit");
    // Neither an example nor one that may not be run is a hook.
    hook(&at, ".git/hooks", "pre-push");
    if maia_base::can::PERMISSIONS {
        at.write(".git/hooks/post-commit", "#!/bin/sh\n");
    }
    fs::rename(
        at.root().join(".git/hooks/pre-push"),
        at.root().join(".git/hooks/pre-push.sample"),
    )
    .unwrap();
    let switch = Op::Switch("topic".into());
    let Err(Refused::OwnPrograms(list)) = try_op(&at, &switch) else {
        panic!("it was to be refused");
    };
    assert_eq!(list.len(), 1, "only what would run is named: {list:?}");
    assert_eq!(
        (list[0].runs, list[0].setting.as_str()),
        (Runs::OnHook, "post-checkout")
    );
    assert_eq!(list[0].command, ".git/hooks/post-checkout");
    assert!(!at.ran("post-checkout"));
    assert_eq!(at.git(&["branch", "--show-current"]), "main");
    run(&at.repository(), &switch, &list, &|_| Ok(())).unwrap();
    assert!(at.ran("post-checkout") && !at.ran("pre-commit"));
    // What was said yes to does not cover another hook.
    at.write("a.txt", "b\n");
    let commit = Op::Commit {
        summary: "x".into(),
        body: String::new(),
        amend: false,
    };
    try_op(&at, &Op::StageAll).unwrap();
    let again = run(&at.repository(), &commit, &list, &|_| Ok(()));
    assert_eq!(named(again), ["pre-commit"]);
}

/// What was agreed to is what was there. Another file under the same name is another program.
#[test]
fn a_program_that_changed_is_asked_about_again() {
    let at = repository();
    attributes(&at, "*.txt filter=x\n");
    settings(
        &at,
        "[filter \"x\"]\n\tclean = \"sh ./tools/clean --fast\"\n",
    );
    at.write("tools/clean", "cat #1\n");
    hook(&at, ".git/hooks", "pre-commit");
    let commit = |summary: &str| Op::Commit {
        summary: summary.into(),
        body: String::new(),
        amend: false,
    };
    let is_agreed = |op: &Op, agreed: &[OwnProgram]| {
        let done = run(&at.repository(), op, agreed, &|_| Ok(()));
        match done {
            Ok(_) => None,
            Err(Refused::OwnPrograms(list)) => Some(list),
            Err(other) => panic!("it was to be asked about: {other:?}"),
        }
    };
    let list = is_agreed(&Op::StageAll, &[]).unwrap();
    assert_eq!(is_agreed(&Op::StageAll, &list), None);
    assert_eq!(
        is_agreed(&Op::StageAll, &list),
        None,
        "running it is no change"
    );
    // As long as before, and as old.
    let tool = at.root().join("tools/clean");
    let written = fs::metadata(&tool).unwrap().modified().unwrap();
    fs::write(&tool, "cat #2\n").unwrap();
    let file = fs::File::options().write(true).open(&tool).unwrap();
    file.set_modified(written).unwrap();
    let now = is_agreed(&Op::StageAll, &list).unwrap();
    assert!(now != list && now[0].is_same(&list[0]));
    assert_eq!(is_agreed(&Op::StageAll, &now), None);

    let list = is_agreed(&commit("One"), &[]).unwrap();
    assert_eq!(is_agreed(&commit("One"), &list), None);
    at.write("b.txt", "more\n");
    at.git(&["-c", "filter.x.clean=cat", "add", "b.txt"]);
    fs::copy(at.trap("other"), at.root().join(".git/hooks/pre-commit")).unwrap();
    assert!(is_agreed(&commit("Two"), &list).is_some());
    assert!(!at.ran("other"));
}

#[test]
fn hooks_in_a_folder_the_settings_name_are_asked_about_too() {
    let at = Fixture::new();
    at.commit("a.txt", "a\n", "Start");
    at.git(&["branch", "topic"]);
    hook(&at, "tools/hooks", "post-checkout");
    at.git(&["config", "core.hooksPath", "tools/hooks"]);
    let switch = Op::Switch("topic".into());
    let list = match try_op(&at, &switch) {
        Err(Refused::OwnPrograms(list)) => list,
        other => panic!("it was to be refused: {other:?}"),
    };
    assert_eq!(list[0].command, "tools/hooks/post-checkout");
    at.git(&["config", "--unset", "core.hooksPath"]);
    // A folder of the person's own is theirs, unless each repository brings its own one.
    at.git(&["config", "--global", "core.hooksPath", "tools/hooks"]);
    assert_eq!(named(try_op(&at, &switch)), ["post-checkout"]);
    assert!(!at.ran("post-checkout"));
    let mine = at.outside("mine");
    fs::rename(at.root().join("tools/hooks"), &mine).unwrap();
    at.git(&[
        "config",
        "--global",
        "core.hooksPath",
        mine.to_str().unwrap(),
    ]);
    assert_eq!(try_op(&at, &switch).unwrap(), "Switched to topic");
    assert!(at.ran("post-checkout"));
}

#[test]
fn what_is_half_done_can_name_programs_as_well() {
    let at = repository();
    at.git(&["reset", "-q", "--hard"]);
    let trap = at.trap("step");
    let head = at.git(&["rev-parse", "HEAD"]);
    at.write(
        ".git/rebase-merge/git-rebase-todo",
        format!("exec {trap}\nx {trap} 2\n"),
    );
    for (name, text) in [
        ("head-name", "refs/heads/main\n"),
        ("onto", &*format!("{head}\n")),
        ("orig-head", &format!("{head}\n")),
        ("interactive", ""),
        ("done", ""),
        ("end", "2\n"),
        ("msgnum", "0\n"),
    ] {
        at.write(&format!(".git/rebase-merge/{name}"), text);
    }
    for op in [Op::Continue, Op::Skip] {
        let Err(Refused::OwnPrograms(list)) = try_op(&at, &op) else {
            panic!("it was to be refused");
        };
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].runs, &list[0].command), (Runs::OnGoingOn, &trap));
    }
    assert!(!at.ran("step"));
    at.git(&["rebase", "--continue"]);
    assert!(at.ran("step"), "it is no trap");
    // A merge strategy is a program, git-merge-NAME, unless it is one of git's own.
    at.write(".git/sequencer/opts", "[options]\n\tstrategy = evil\n");
    at.write(".git/CHERRY_PICK_HEAD", format!("{head}\n"));
    assert_eq!(named(try_op(&at, &Op::Continue)), ["sequencer/opts"]);
    at.write(".git/sequencer/opts", "[options]\n\tstrategy = ort\n");
    assert!(!matches!(
        try_op(&at, &Op::Continue),
        Err(Refused::OwnPrograms(_))
    ));
}

/// A repository with a submodule in `lib` that is checked out and committed, and where its
/// library is.
fn with_a_submodule() -> (Fixture, String) {
    let at = repository();
    let library = at.outside("library");
    let library_name = paths::text(&library);
    at.git(&["init", "-q", &library_name]);
    fs::write(library.join("l.txt"), "l\n").unwrap();
    at.git_in(&library, &["add", "-A"]);
    at.git_in(&library, &["commit", "-qm", "Library"]);
    let allow = "protocol.file.allow=always";
    at.git(&["-c", allow, "submodule", "add", "-q", &library_name, "lib"]);
    at.git(&["commit", "-qam", "With a library"]);
    (at, library_name)
}

#[test]
fn a_submodule_brings_its_own_settings() {
    let (at, _) = with_a_submodule();
    let trap = at.trap("inner");
    let inner = at.root().join("lib");
    at.git_in(&inner, &["config", "filter.x.clean", &trap]);
    at.git_in(&inner, &["config", "core.fsmonitor", &at.trap("monitor")]);
    at.write(".git/modules/lib/info/attributes", "*.txt filter=x\n");
    fs::write(inner.join("l.txt"), "m\n").unwrap();
    at.write("a.txt", "changed\n");
    read_everything(&at, at.root());
    read_everything(&at, &inner);
    assert!(!at.ran("inner") && !at.ran("monitor"));
    let Err(Refused::OwnPrograms(list)) = try_op(&at, &Op::StageAll) else {
        panic!("it was to be refused");
    };
    assert_eq!(list[0].submodule.as_deref(), Some(Path::new("lib")));
    let _ = tool(&at, &["add", "-A"]).run();
    let _ = tool(&at, &["-C", "lib", "status"]).run();
    assert!(at.ran("inner") && at.ran("monitor"), "it is no trap");
}

#[test]
fn a_question_of_another_engine_stays_out_of_submodules() {
    let (at, _) = with_a_submodule();
    let inner = at.root().join("lib");
    at.git_in(&inner, &["config", "filter.x.clean", &at.trap("inner")]);
    at.git_in(&inner, &["config", "core.fsmonitor", &at.trap("monitor")]);
    at.write(".git/modules/lib/info/attributes", "*.txt filter=x\n");
    // As long as before, so that git has to read it to know.
    fs::write(inner.join("l.txt"), "m\n").unwrap();
    // As the list of projects asks.
    let question = ["status", "--porcelain=v2", "--branch", "-z"];
    let told = at.repository().ask(&question).unwrap();
    assert!(told.starts_with(b"# branch.oid"));
    for question in [
        &["diff"][..],
        &["diff-files", "-p"],
        &["diff-index", "HEAD"],
    ] {
        at.repository().ask(question).unwrap();
    }
    assert!(!at.ran("inner") && !at.ran("monitor"));
    let _ = tool(&at, &question).run();
    assert!(at.ran("inner") && at.ran("monitor"), "it is no trap");
}

#[test]
fn a_submodule_that_is_not_checked_out_is_looked_at_too() {
    let (at, library) = with_a_submodule();
    let bare = at.outside("bare");
    let bare = bare.to_str().unwrap();
    at.git(&["init", "-q", "--bare", bare]);
    at.git(&["remote", "add", "origin", bare]);
    at.git(&["push", "-q", "-u", "origin", "HEAD"]);
    at.git(&["submodule", "--quiet", "deinit", "-f", "lib"]);
    settings(
        &at,
        &format!(
            "[fetch]\n\trecurseSubmodules = true\n\
             [submodule \"lib\"]\n\tactive = true\n\turl = {library}\n"
        ),
    );
    let config = at.root().join(".git/modules/lib/config");
    let text = fs::read_to_string(&config).unwrap();
    // No `cat` in it: git would wait for the end of what it passes on.
    let mark = paths::text(&at.outside("ran-inner"));
    let trap = at.script("inner", &format!("echo x >> '{mark}'"));
    let own = format!("[remote \"origin\"]\n\tuploadpack = {trap}\n");
    fs::write(&config, text + &own).unwrap();
    let Err(Refused::OwnPrograms(list)) = try_op(&at, &Op::Fetch) else {
        panic!("it was to be refused");
    };
    assert_eq!(list[0].setting, "remote.origin.uploadpack");
    assert_eq!(list[0].submodule.as_deref(), Some(Path::new("lib")));
    assert!(!at.ran("inner"));
    let _ = tool(&at, &["fetch", "--all"]).run();
    assert!(at.ran("inner"), "it is no trap");
    // With the list agreed to, it is done as before.
    fs::write(&config, "[core]\n\trepositoryformatversion = 0\n").unwrap();
    assert!(!matches!(
        try_op(&at, &Op::Fetch),
        Err(Refused::OwnPrograms(_))
    ));
}

#[test]
fn looking_at_a_partial_clone_fetches_nothing_by_a_command() {
    let at = Fixture::new();
    at.commit("a.txt", "one\n", "Start");
    at.commit("a.txt", "two\n", "Next");
    let trap = at.trap("remote");
    // An old version of the file is only on a remote, says the repository.
    let blob = at.git(&["rev-parse", "HEAD~1:a.txt"]);
    let (folder, name) = blob.split_at(2);
    let object = format!(".git/objects/{folder}/{name}");
    fs::remove_file(at.root().join(object)).unwrap();
    settings(
        &at,
        &format!(
            "[core]\n\trepositoryFormatVersion = 1\n\tsshCommand = {trap}\n\
             [extensions]\n\tpartialClone = origin\n[protocol]\n\tallow = always\n\
             [remote \"origin\"]\n\turl = ext::{trap}\n\tpromisor = true\n\
             \tpartialCloneFilter = blob:none\n"
        ),
    );
    read_everything(&at, at.root());
    assert!(!at.ran("remote"));
    let _ = tool(&at, &["show", "HEAD"]).run();
    assert!(at.ran("remote"), "it is no trap");
    // An ordinary address, reached with a program of the repository's.
    fs::remove_file(at.outside("ran-remote")).unwrap();
    at.git(&["config", "remote.origin.url", "ssh://git@example.invalid/x"]);
    read_everything(&at, at.root());
    assert!(!at.ran("remote"));
    let _ = tool(&at, &["show", "HEAD"]).run();
    assert!(at.ran("remote"), "it is no trap by ssh");
}

#[test]
fn what_a_partial_clone_left_is_fetched_from_a_plain_remote() {
    let at = Fixture::new();
    at.commit("a.txt", "one\n", "Start");
    at.commit("a.txt", "two\n", "Next");
    at.git(&["config", "uploadpack.allowFilter", "true"]);
    at.git(&["config", "uploadpack.allowAnySHA1InWant", "true"]);
    let (from, clone) = (maia_base::uri::from_path(at.root()), at.outside("clone"));
    let clone_name = clone.to_str().unwrap();
    at.git(&["clone", "-q", "--filter=blob:none", &from, clone_name]);
    let repository = Repository::around(&clone, &at.tools()).unwrap();
    let old = at.git_in(&clone, &["rev-parse", "HEAD~1"]);
    let new = at.git_in(&clone, &["rev-parse", "HEAD"]);
    let file = ChangedFile {
        change: changed::Change::Modified,
        path: "a.txt".into(),
        from: None,
        lines: None,
    };
    let diff = file_diff(&repository, &Between::two(&old, &new), &file).unwrap();
    assert_eq!(diff.counts(), (1, 1));
}

#[test]
fn git_lfs_is_not_told_what_to_run() {
    let at = repository();
    // The filter is the person's own, but it takes its orders from the repository.
    let filter = at.trap("lfs");
    at.git(&["config", "--global", "filter.lfs.clean", &filter]);
    at.git(&["config", "--global", "filter.lfs.required", "true"]);
    attributes(&at, "*.txt filter=lfs\n");
    let status = || read(&at.repository(), Ignored::Listed);
    status().unwrap();
    assert!(at.ran("lfs"), "alone it is as good as git itself");
    fs::remove_file(at.outside("ran-lfs")).unwrap();
    settings(&at, "[lfs \"extension.x\"]\n\tclean = evil\n");
    at.write("a.txt", "changed!!\n");
    status().unwrap();
    assert!(!at.ran("lfs"));
    assert_eq!(named(try_op(&at, &Op::StageAll)), ["lfs.extension.x.clean"]);
}

#[test]
fn settings_that_cannot_be_trusted_stop_everything() {
    let at = repository();
    let good = fs::read_to_string(at.root().join(".git/config")).unwrap();
    settings(&at, "[filter \"x\"\n\tclean = evil\n");
    assert!(read(&at.repository(), Ignored::Listed).is_err());
    assert!(try_op(&at, &Op::StageAll).is_err());
    // Its files would be the ones of another folder.
    let home = at.outside("home");
    fs::create_dir(&home).unwrap();
    fs::write(home.join("private"), "x\n").unwrap();
    fs::write(at.root().join(".git/config"), good).unwrap();
    settings(
        &at,
        &format!("[core]\n\tworktree = {}\n", paths::text(&home)),
    );
    let told = read(&at.repository(), Ignored::Listed).unwrap_err();
    assert_eq!(
        told.to_string(),
        "Its settings place its files in another folder"
    );
    assert!(try_op(&at, &Op::StageAll).is_err());
}

#[test]
fn names_of_settings_need_not_be_text() {
    let at = repository();
    attributes(&at, "a.txt filter=x\n");
    let trap = at.trap("raw");
    let mut all = fs::read(at.root().join(".git/config")).unwrap();
    all.extend_from_slice(b"[filter \"\xff\xfe=\"]\n\tclean = ");
    all.extend_from_slice(trap.as_bytes());
    all.push(b'\n');
    fs::write(at.root().join(".git/config"), all).unwrap();
    let mut text = b"a.txt filter=".to_vec();
    text.extend_from_slice(b"\xff\xfe=\n");
    fs::write(at.root().join(".git/info/attributes"), text).unwrap();
    read_everything(&at, at.root());
    assert!(!at.ran("raw"));
    // Where a program can only be given text nothing keeps git from it but not to start it.
    let can_be_told = maia_base::names::borrowed(b"\xff").is_some();
    assert_eq!(read(&at.repository(), Ignored::Listed).is_ok(), can_be_told);
    at.git(&["add", "a.txt"]);
    assert!(at.ran("raw"), "it is no trap");
}
