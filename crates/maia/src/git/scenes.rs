//! States of what is about git, for pictures and tests.

use std::io;
use std::path::{Path, PathBuf};

use maia_base::tool::Tools;
use maia_git::act::{Finished, Op, Pull, Refused};
use maia_git::{OwnProgram, Repository, Runs, Versions};

use super::branches::BranchMenu;
use super::changes::Deed;
use super::demo;
use super::history::Reset;
use super::naming::{At, Named};
use super::page::{Part, changes_mut, history_mut, reader_mut};
use crate::app::App;
use crate::list::STOPS;
use crate::scenes::Scene;
use crate::tab::Moment;

/// The states, by name.
pub const ALL: &[Scene] = &[
    ("git-list", list),
    ("git-list-dark", |app| dark(app, list)),
    ("git-tiles", tiles),
    ("git-names", names),
    ("git-tree", tree),
    ("git-branches", branches),
    ("git-branches-dark", |app| dark(app, branches)),
    ("git-branch-delete", branch_delete),
    ("git-branch-delete-dark", |app| dark(app, branch_delete)),
    ("git-name", name),
    ("git-name-tag", name_tag),
    ("git-reset", reset),
    ("git-discard", discard),
    ("git-skip", skip),
    ("git-skip-dark", |app| dark(app, skip)),
    ("git-programs", programs),
    ("git-programs-dark", |app| dark(app, programs)),
    ("git-diverged", diverged),
    ("git-history", history),
    ("git-history-dark", |app| dark(app, history)),
    ("git-commit", commit),
    ("git-commit-dark", |app| dark(app, commit)),
    ("git-merge", merge),
    ("git-side", side_by_side),
    ("git-large", large),
    ("git-picture", picture),
    ("git-as-of", as_of),
    ("git-search", search),
    ("git-search-nothing", search_nothing),
    ("git-file", file),
    ("git-compare", compare),
    ("git-changes", changes),
    ("git-changes-dark", |app| dark(app, changes)),
    ("git-change", change),
    ("git-conflict", conflict),
    ("git-conflict-dark", |app| dark(app, conflict)),
    ("git-clean", clean),
    ("git-github", github),
    ("git-github-dark", |app| dark(app, github)),
    ("git-github-none", github_none),
];

/// Shows the made-up repository, which `make` leaves in some state. Without git there is none,
/// and the scene shows an empty folder.
fn harbor(app: &mut App, make: fn(&Path, &Tools) -> io::Result<()>) {
    let root = app.engines.around.folders.home.join("Projects/harbor");
    if !root.join(".git").exists() {
        let made = make(&root, &app.engines.around.tools);
        // Tests of every scene have no git among their tools.
        if made.is_err() {
            let _ = std::fs::create_dir_all(&root);
        }
    }
    let id = app.panels.active();
    app.go(id, Moment::new(root));
    app.settle();
}

fn list(app: &mut App) {
    harbor(app, demo::changed);
}

fn tiles(app: &mut App) {
    list(app);
    app.set_zoom(STOPS[3]);
}

fn names(app: &mut App) {
    list(app);
    app.set_zoom(STOPS[2]);
}

fn tree(app: &mut App) {
    list(app);
    app.set_zoom(STOPS[1]);
    let mut folders: Vec<PathBuf> = app.tab().paths(app.tab().view.items.clone());
    folders.retain(|path| path.is_dir());
    for folder in folders {
        app.tab_mut().unfold(&folder, true);
    }
    app.tab_mut().show_only_changed(true);
    app.settle();
}

fn branches(app: &mut App) {
    list(app);
    app.open_branches(None);
    // The keyboard goes to what is there in the first picture, so they are in it on any computer.
    if let Some(menu) = app.dialog_as::<BranchMenu>() {
        menu.read_to_end();
    }
}

/// A branch is asked about before it goes.
fn branch_delete(app: &mut App) {
    branches(app);
    if let Some(menu) = app.dialog_as::<BranchMenu>() {
        menu.ask_delete("feature/tides", 0.0);
    }
}

fn open(app: &mut App, make: fn(&Path, &Tools) -> io::Result<()>, part: Part) {
    harbor(app, make);
    if app.tab().status().is_some() {
        app.toggle_git_page(part);
        app.settle();
    }
}

fn history(app: &mut App) {
    open(app, demo::changed, Part::History);
}

/// Opens the commit whose message begins with `words`, with the file `file` unfolded.
fn commit_called(app: &mut App, words: &str, file: Option<&str>) {
    history(app);
    let id = app.panels.active();
    let Some(history) = history_mut(app, id) else {
        return;
    };
    history.open_called(words);
    app.settle();
    if let (Some(reader), Some(file)) = (reader_mut(app, id), file) {
        reader.open_named(file);
    }
    app.settle();
}

fn commit(app: &mut App) {
    commit_called(app, "Give the tide", Some("tide.rs"));
}

fn merge(app: &mut App) {
    commit_called(app, "Merge", None);
}

fn side_by_side(app: &mut App) {
    app.settings.diff_side = true;
    commit(app);
}

fn large(app: &mut App) {
    side_by_side(app);
    let id = app.panels.active();
    if let Some(reader) = reader_mut(app, id) {
        reader.enlarge();
    }
}

fn picture(app: &mut App) {
    commit_called(app, "Draw", Some(".svg"));
}

fn as_of(app: &mut App) {
    commit(app);
    let id = app.panels.active();
    if let Some(reader) = reader_mut(app, id) {
        reader.look_back();
    }
    app.settle();
}

fn search_for(app: &mut App, words: &str) {
    history(app);
    let id = app.panels.active();
    if let Some(history) = history_mut(app, id) {
        history.type_search(words);
    }
    app.settle();
}

fn search(app: &mut App) {
    search_for(app, "tide");
}

fn search_nothing(app: &mut App) {
    search_for(app, "volcano");
}

fn file(app: &mut App) {
    list(app);
    if app.tab().status().is_some() {
        let path = app.tab().path.join("src/tide.rs");
        app.show_file_history(&path);
        app.settle();
    }
}

fn compare(app: &mut App) {
    list(app);
    if app.tab().status().is_some() {
        app.compare_in_history("main", "fix/lamp");
        app.settle();
    }
}

fn changes(app: &mut App) {
    open(app, demo::changed, Part::Changes);
}

/// The change of one file, as a narrow panel shows it, with lines picked.
fn change(app: &mut App) {
    changes(app);
    let id = app.panels.active();
    if let Some(changes) = changes_mut(app, id) {
        changes.go_to_named("src/tide.rs");
    }
    app.settle();
    if let Some(changes) = changes_mut(app, id) {
        changes.pick_some();
    }
}

fn conflict(app: &mut App) {
    open(app, demo::in_conflict, Part::Changes);
}

fn clean(app: &mut App) {
    open(app, demo::clean, Part::Changes);
}

/// The made-up repository, with a dialog over the list.
fn asked(app: &mut App, ask: impl FnOnce(&mut App, Repository)) {
    list(app);
    let repository = Repository::around(&app.tab().path, &app.engines.around.tools);
    if let Some(repository) = repository {
        ask(app, repository);
    }
}

fn commit_named(subject: &str) -> At {
    At {
        hash: "5cf2b1d3e4f5061728394a5b6c7d8e9f00112233".into(),
        subject: subject.into(),
    }
}

fn name(app: &mut App) {
    let from = "main".into();
    asked(app, |app, of| {
        app.show_naming(&of, Named::BranchHere { from });
    });
}

fn name_tag(app: &mut App) {
    let at = commit_named("Merge the tides");
    asked(app, |app, of| app.show_naming(&of, Named::Tag(at)));
}

fn reset(app: &mut App) {
    asked(app, |app, repository| {
        app.show(Reset {
            repository,
            branch: "main".into(),
            at: commit_named("Merge the tides"),
        });
    });
}

fn discard(app: &mut App) {
    changes(app);
    let id = app.panels.active();
    if app.tab().status().is_some() {
        app.do_with_changes(id, Deed::Discard(1));
    }
}

/// Leaving a commit out of a rebase that stopped at it.
fn skip(app: &mut App) {
    let stopped = |root: &Path, tools: &Tools| {
        demo::in_conflict(root, tools)?;
        demo::git(tools, root, &["merge", "--abort"], "")?;
        // That it stops there is a failure to git.
        let _ = demo::git(tools, root, &["rebase", "fix/lamp"], "");
        Ok(())
    };
    open(app, stopped, Part::Changes);
    let id = app.panels.active();
    if app.tab().status().is_some() {
        app.do_with_changes(id, Deed::Skip);
    }
}

/// What a change answers that needs the person's word.
fn refused(app: &mut App, op: Op, why: Refused) {
    asked(app, |app, repository| {
        app.ask_about(Finished {
            repository,
            op,
            title: "Couldn't do that".into(),
            result: Err(why),
        });
    });
}

fn programs(app: &mut App) {
    let program = |runs, setting: &str, command: &str| OwnProgram {
        runs,
        setting: setting.into(),
        command: command.into(),
        submodule: None,
        versions: Versions::default(),
    };
    let programs = vec![
        program(
            Runs::OnFiles,
            "filter.charts.clean",
            "tools/charts --strip %f",
        ),
        program(Runs::OnSigning, "gpg.program", "tools/sign"),
        program(Runs::OnHook, "pre-commit", ".git/hooks/pre-commit"),
    ];
    refused(app, Op::StageAll, Refused::OwnPrograms(programs));
}

fn diverged(app: &mut App) {
    refused(app, Op::Pull(Pull::ForwardOnly), Refused::Diverged);
}

/// The page of an invented person, from answers as they are kept.
fn github(app: &mut App) {
    if demo::person(&app.engines.around.ours.join("github")).is_err() {
        return;
    }
    github_none(app);
}

/// The same without `gh`, and with nothing kept from before.
fn github_none(app: &mut App) {
    let (ours, wake) = (app.engines.around.ours.clone(), app.engines.bell.wake());
    app.git.github.hold(&ours, wake);
    app.show_github();
    app.settle();
}

/// The same scene on a dark desk.
fn dark(app: &mut App, scene: fn(&mut App)) {
    app.desktop_is(true);
    scene(app);
}
