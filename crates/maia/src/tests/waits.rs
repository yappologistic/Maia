//! What the window does while something does not answer: a share whose computer is off, a file that
//! takes minutes to read.

use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use maia_base::can;
use maia_base::work::Pool;
use maia_config::{Command, Saved, Session};
use maia_testkit::SilentDisk;

use super::{FRAME, Stage};
use crate::app::App;

/// Keeps all threads of `pool` busy until this is dropped.
struct Stuck(#[expect(dead_code, reason = "dropping it ends the wait")] Vec<Sender<()>>);

impl Stuck {
    /// More than any pool has threads.
    const ALL: usize = 32;

    fn on(pool: &Pool) -> Self {
        let wait = |_| {
            let (over, is_over) = channel::<()>();
            pool.run(move || {
                let _ = is_over.recv();
            });
            over
        };
        Self((0..Self::ALL).map(wait).collect())
    }
}

impl Stage {
    /// Draws until it is so, whatever else is still waited for.
    fn soon(&mut self, what: &str, is: impl Fn(&mut Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            self.window.frame(FRAME);
            if is(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("it never comes to this: {what}");
    }
}

fn session(stage: &Stage) -> Option<PathBuf> {
    let left = Session::load(&stage.folder.path().join("state"));
    Some(left.layout?.panels.first()?.tabs.first()?.path.clone())
}

#[test]
fn long_work_keeps_nothing_short_waiting() {
    let mut stage = Stage::new(&["docs/"]);
    let _stuck = Stuck::on(&stage.app().engines.long);
    let (id, docs) = (stage.app().panels.active(), stage.path("docs"));
    stage.app().go_or_show(id, docs.clone());
    stage.soon("the folder is shown", |stage| {
        stage.app().tab().path == docs
    });
}

#[test]
fn what_is_kept_is_written_whatever_else_waits() {
    let size = (1000.0, 700.0);
    let mut stage = Stage::with(size, &["docs/"], |around, _| App::open(around, &[]));
    let engines = &stage.app().engines;
    let _stuck = [Stuck::on(&engines.errands), Stuck::on(&engines.long)];
    let docs = stage.path("docs");
    let id = stage.app().panels.active();
    stage.app().go(id, crate::tab::Moment::new(docs.clone()));
    stage.app().saved.bookmarks = vec![docs.clone()];
    stage.app().keep_saved();
    let data = stage.folder.path().join("data");
    stage.soon("the bookmark is written", |_| {
        Saved::load(&data).bookmarks == [docs.clone()]
    });
    stage.soon("the session is written", |stage| {
        session(stage).as_ref() == Some(&docs)
    });
}

/// Lets the window go on for a while in which nothing that waits can come.
fn go_on(stage: &mut Stage) {
    for _ in 0..12 {
        stage.window.frame(FRAME);
    }
}

fn names(stage: &Stage, folder: &str) -> Vec<String> {
    let entries = std::fs::read_dir(stage.path(folder)).unwrap();
    let name = |entry: std::io::Result<std::fs::DirEntry>| {
        entry.unwrap().file_name().into_string().unwrap()
    };
    let mut names: Vec<String> = entries.map(name).collect();
    names.sort();
    names
}

#[test]
fn what_is_pasted_goes_where_it_was_pasted() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "one/", "two/"]);
    stage.select(&["a.txt"]);
    stage.press("ctrl x");
    stage.go("one");
    let stuck = Stuck::on(&stage.app().engines.errands);
    stage.strike("ctrl v");
    go_on(&mut stage);
    assert!(stage.app().underway.cut.is_empty() && stage.is("a.txt"));

    // By the time the disk answers something else is shown, chosen and cut.
    let (id, home) = (stage.app().panels.active(), stage.path(""));
    let home = home.components().collect::<PathBuf>();
    stage.app().go(id, crate::tab::Moment::new(home));
    stage.soon("the list", |stage| stage.app().tab().view.items.len() == 4);
    stage.select(&["b.txt"]);
    stage.strike("ctrl x");
    drop(stuck);
    stage.rest();
    assert_eq!(names(&stage, "one"), ["a.txt"]);
    assert!(names(&stage, "two").is_empty() && stage.is("b.txt"));
    assert_eq!(stage.chosen(), ["b.txt"]);
    assert_eq!(stage.app().underway.cut.len(), 1);
}

#[test]
fn a_paste_waits_for_those_before_it_only_when_they_meet() {
    let mut stage = Stage::new(&["a.txt", "from/b.txt", "to/", "other/", "dead/c.txt"]);
    let path = |name: &str| stage.path(name);
    let [a, b, to, other, dead] = ["a.txt", "from/b.txt", "to", "other", "dead"].map(path);
    let done = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let order = |stage: &mut Stage, source: PathBuf, into: PathBuf, name: &'static str| {
        let done = std::rc::Rc::clone(&done);
        let goes = move |_: &mut App| done.borrow_mut().push(name);
        stage
            .app()
            .bring_and(vec![source], into, crate::files::Way::Copy, goes);
    };
    let Some(disk) = SilentDisk::mount(&dead) else {
        return;
    };
    disk.is_not_waited_for("pasting", || {
        order(&mut stage, dead.join("c.txt"), to.clone(), "first");
        order(&mut stage, a.clone(), to.clone(), "second");
        order(&mut stage, b, other, "third");
        stage.soon("the one for another folder", |_| !done.borrow().is_empty());
        go_on(&mut stage);
        assert_eq!(*done.borrow(), ["third"]);
    });
    disk.take_away();
    stage.rest();
    assert_eq!(done.borrow().last(), Some(&"second"));
    assert_eq!(names(&stage, "other"), ["b.txt"]);
    assert!(names(&stage, "to").contains(&"a.txt".to_owned()));
}

#[test]
fn what_is_chosen_before_the_disk_answers_stays_chosen() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    stage.select(&["a.txt"]);
    let stuck = Stuck::on(&stage.app().engines.errands);
    stage
        .window
        .update(|app, tx| app.run(Command::Duplicate, tx));
    stage.select(&["b.txt"]);
    drop(stuck);
    stage.rest();
    assert!(stage.is("a (1).txt"));
    assert_eq!(stage.chosen(), ["b.txt"]);
}

#[test]
fn a_share_that_does_not_answer_keeps_no_window_from_opening() {
    let size = (1000.0, 700.0);
    Stage::with(size, &["dead/", "docs/a.txt"], |around, home| {
        let places = [home.join("dead"), home.join("docs/a.txt")];
        let Some(disk) = SilentDisk::mount(&places[0]) else {
            return App::open(around, &places);
        };
        let app = disk.is_not_waited_for("opening", || App::open(around, &places));
        let tabs = app.panels.now().tabs();
        let shown: Vec<_> = tabs.iter().map(|tab| tab.path.clone()).collect();
        assert_eq!(shown, [home.join("dead"), home.join("docs")]);
        assert_eq!(app.panels.now().front(), 0);
        app
    });
}

#[test]
fn a_share_that_does_not_answer_is_gone_to_without_a_wait() {
    let mut stage = Stage::new(&["dead/", "docs/"]);
    let (id, dead) = (stage.app().panels.active(), stage.path("dead"));
    let Some(disk) = SilentDisk::mount(&dead) else {
        return;
    };
    disk.is_not_waited_for("going there", || {
        stage.app().underway.typing_path = Some((id, rune::TextEdit::new("dead/in")));
        stage.window.update(|app, tx| app.path_done(id, tx));
        go_on(&mut stage);
        stage.app().go(id, crate::tab::Moment::new(dead));
        go_on(&mut stage);
    });
    disk.take_away();
    stage.rest();
}

#[test]
fn a_file_that_was_taken_for_a_folder_is_shown_in_its_own() {
    let mut stage = Stage::new(&["docs/a.txt", "docs/b.txt", "other/c.txt"]);
    let id = stage.app().panels.active();
    let stuck = Stuck::on(&stage.app().engines.errands);
    let places = [stage.path("docs/b.txt"), stage.path("other/c.txt")];
    stage.app().open_places(id, &places);
    assert_eq!(stage.app().tab().path, places[0]);
    drop(stuck);
    stage.rest();
    let tabs = stage.app().panels.now().tabs();
    let shown: Vec<_> = tabs.iter().map(|tab| tab.path.clone()).collect();
    assert_eq!(shown, [stage.path("docs"), stage.path("other")]);
    assert_eq!(stage.chosen(), ["b.txt"]);
    stage.app().travel(id, true, 1);
    stage.rest();
    assert_eq!(
        stage.window.state.tab().path,
        stage.folder.path().join("home")
    );
}

#[test]
fn a_path_leads_the_tab_it_was_typed_in_and_only_until_it_goes_elsewhere() {
    let mut stage = Stage::new(&["docs/a.txt", "other/", "third/"]);
    let id = stage.app().panels.active();
    let home = stage.folder.path().join("home");
    let to = |stage: &Stage, name: &str| crate::tab::Moment::new(stage.path(name));
    let type_path = |stage: &mut Stage, typed: &str| {
        let field = rune::TextEdit::new(typed);
        stage.app().underway.typing_path = Some((id, field));
        stage.window.update(|app, tx| app.path_done(id, tx));
    };
    // Another tab comes to the front meanwhile: the path is for the one it was typed in.
    let stuck = Stuck::on(&stage.app().engines.errands);
    type_path(&mut stage, "docs/a.txt");
    assert_eq!(stage.app().tab().path, home);
    let other = to(&stage, "other");
    stage.app().new_tab(id, other, true);
    drop(stuck);
    stage.rest();
    assert_eq!(stage.window.state.tab().path, stage.path("other"));
    let tabs = stage.window.state.panels.now().tabs();
    assert_eq!(tabs[0].path, stage.path("docs"));

    // It went elsewhere: nobody is taken from there.
    let stuck = Stuck::on(&stage.app().engines.errands);
    type_path(&mut stage, "../docs");
    let third = to(&stage, "third");
    stage.app().go(id, third);
    drop(stuck);
    stage.rest();
    assert_eq!(stage.window.state.tab().path, stage.path("third"));

    // Of two that were typed the last counts.
    let stuck = Stuck::on(&stage.app().engines.errands);
    let last = stage.path("other");
    type_path(&mut stage, "../docs");
    type_path(&mut stage, &last.to_string_lossy());
    drop(stuck);
    stage.rest();
    assert_eq!(stage.window.state.tab().path, last);
}

#[test]
fn what_was_copied_last_is_what_is_pasted() {
    let mut stage = Stage::new(&["in/a.txt", "b.txt"]);
    stage.go("in");
    stage.select(&["a.txt"]);
    let stuck = Stuck::on(&stage.app().engines.errands);
    let run = |stage: &mut Stage, command| stage.window.update(|app, tx| app.run(command, tx));
    run(&mut stage, Command::CopyPathRelative);
    run(&mut stage, Command::CopyPathRaw);
    drop(stuck);
    stage.rest();
    let whole = stage.path("in/a.txt");
    assert_eq!(stage.copied(), whole.to_string_lossy());
    stage.run(Command::CopyPathRelative);
    assert_ne!(stage.copied(), whole.to_string_lossy());
}

#[test]
fn a_smart_folder_on_a_share_that_does_not_answer_keeps_nobody_waiting() {
    let mut stage = Stage::new(&["dead/", "docs/a.txt"]);
    let id = stage.app().panels.active();
    let smart = |name: &str, root: PathBuf| maia_fs::smart::SmartFolder {
        name: name.into(),
        root,
        query: "type:text".into(),
        ..maia_fs::smart::SmartFolder::default()
    };
    let (dead, docs) = (stage.path("dead"), stage.path("docs"));
    let Some(disk) = SilentDisk::mount(&dead) else {
        return;
    };
    disk.is_not_waited_for("a smart folder", || {
        stage.app().open_smart(id, smart("far", dead.clone()));
        stage
            .app()
            .open_smart_apart(id, smart("far", dead.clone()), true);
        stage.app().open_smart(id, smart("near", docs.clone()));
        stage.soon("the last one", |stage| stage.app().tab().path == docs);
    });
    disk.take_away();
    stage.rest();
    assert!(
        stage
            .app()
            .panels
            .now()
            .tabs()
            .iter()
            .any(|tab| tab.path == docs)
    );
}

#[test]
fn the_shelf_and_bookmarks_take_what_is_on_a_share_that_does_not_answer() {
    let mut stage = Stage::new(&["dead/", "docs/", "a.txt"]);
    let dead = stage.path("dead");
    let Some(disk) = SilentDisk::mount(&dead) else {
        return;
    };
    disk.is_not_waited_for("putting things aside", || {
        stage.app().put_on_shelf(vec![dead.join("x"), dead.clone()]);
        stage.app().bookmark(vec![dead.join("x"), dead.clone()]);
        go_on(&mut stage);
        assert_eq!(stage.app().files.shelf.paths().len(), 2);
    });
    disk.take_away();
    stage.comes_to("the folder is marked", |stage| {
        stage.app().saved.bookmarks.contains(&dead)
    });
}

#[test]
fn names_are_given_without_asking_the_disk() {
    let mut stage = Stage::new(&["dead/", "photo.png"]);
    let dead = stage.path("dead");
    let Some(disk) = SilentDisk::mount(&dead) else {
        return;
    };
    disk.is_not_waited_for("the name of an archive", || {
        let sources = vec![dead.join("x.png")];
        let zip = maia_ops::archive::Format::Zip;
        stage.app().open_compress(sources, dead.clone(), zip);
        stage.soon("the dialog", |stage| stage.shows("Compress “x.png”"));
        stage.window.update(|app, _| app.close_dialog());
        go_on(&mut stage);
    });
}

/// A sheet that comes empty and grows a moment later makes the eye start twice.
#[test]
fn a_dialog_is_complete_in_its_first_picture() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.select(&["a.txt"]);
    // The types and programs of the desktop are read once, which takes longer than a moment.
    stage.press("alt enter");
    stage.sees("Text ·");
    stage.press("escape");
    stage.strike("alt enter");
    stage.window.frame(FRAME);
    assert!(stage.shows("Text ·"));
    for words in ["Permissions", "0644"] {
        assert_eq!(stage.shows(words), can::PERMISSIONS, "{words}");
    }
}
