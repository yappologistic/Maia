//! What is written down, when, and what several windows make of the same files.

use std::fs;
use std::path::{Path, PathBuf};

use maia_base::the_bin;
use maia_config::settings::CustomAction;
use maia_config::settings::RecentsStore;
use maia_config::{Command, Saved, Session, Settings};
use maia_fs::smart::SmartFolder;

use super::Stage;
use crate::app::App;
use crate::engines::Surroundings;

const SIZE: (f32, f32) = (1000.0, 700.0);

/// A window that nobody gave a folder, as Maia opens from the desktop.
fn plain(files: &[&str]) -> Stage {
    Stage::with(SIZE, files, |around, _| App::open(around, &[]))
}

fn saved(stage: &Stage) -> Saved {
    Saved::load(&stage.folder.path().join("data"))
}

fn session(stage: &Stage) -> Option<PathBuf> {
    let left = Session::load(&stage.folder.path().join("state"));
    let layout = left.layout?;
    Some(layout.panels.first()?.tabs.first()?.path.clone())
}

/// Draws for so many seconds.
fn wait(stage: &mut Stage, seconds: f64) {
    let frames = (0..).take_while(|at| f64::from(*at) * super::FRAME < seconds);
    for _ in frames {
        stage.window.frame(super::FRAME);
    }
}

/// Another window on the same files, with nothing on screen.
fn another(of: &mut Stage, places: &[PathBuf]) -> App {
    let around: &Surroundings = &of.app().engines.around;
    App::open(around.clone(), places)
}

#[test]
fn what_another_window_wrote_is_seen_here_and_stays() {
    let mut stage = Stage::new(&["mine/", "theirs/", "both/"]);
    let paths = ["mine", "theirs", "both"].map(|name| stage.path(name));
    let [mine, theirs, both] = paths.clone();
    stage.app().saved.bookmarks = vec![both.clone()];
    stage.app().keep_saved();
    stage.comes_to("it is written", |stage| {
        saved(stage).bookmarks.contains(&stage.path("both"))
    });

    let mut other = another(&mut stage, std::slice::from_ref(&theirs));
    other.saved.bookmarks = vec![both, theirs.clone()];
    other.saved.tags.push("holiday".into());
    other.settings.show_hidden = true;
    other.keep_saved();
    other.keep_settings();
    // This window has one of its own that is not written yet.
    stage.app().saved.bookmarks.push(mine);
    stage.app().keep_saved();
    other.finish();
    stage.comes_to("it is here", |stage| {
        let app = &stage.window.state;
        app.saved.tags == ["holiday"] && app.settings.show_hidden && app.rules.show_hidden
    });
    let all = |saved: &Saved| paths.iter().all(|path| saved.bookmarks.contains(path));
    assert!(all(&stage.window.state.saved));
    stage.comes_to("all of it is written", |stage| all(&saved(stage)));
    assert_eq!(saved(&stage).tags, ["holiday"]);
    assert!(Settings::load(&stage.folder.path().join("config")).show_hidden);
}

#[test]
fn a_window_that_closes_keeps_what_was_written_since_it_opened() {
    let mut stage = Stage::new(&["a/", "b/"]);
    let (a, b) = (stage.path("a"), stage.path("b"));
    let mut other = another(&mut stage, std::slice::from_ref(&a));
    other.saved.bookmarks.push(a.clone());
    other.keep_saved();
    other.finish();
    let app = stage.app();
    app.saved.bookmarks.push(b.clone());
    app.keep_saved();
    app.finish();
    let kept = saved(&stage).bookmarks;
    assert!(kept.contains(&a) && kept.contains(&b), "{kept:?}");
}

#[test]
fn what_is_opened_is_written_only_when_it_may_be() {
    let mut stage = Stage::new(&["in/", "a.txt"]);
    let has_history = |stage: &mut Stage| saved(stage).has_history();
    stage.go("in");
    stage.comes_to("it is written", has_history);

    // From now on it is known until Maia quits, and gone from the disk at once.
    stage.app().settings.recents_store = RecentsStore::Session;
    stage.app().keep_settings();
    stage.comes_to("it is gone", move |stage| !has_history(stage));
    assert!(stage.app().saved.has_history(), "here it is known");
    stage.go("");
    let seen = stage.path("in");
    stage.app().saved.bookmarks.push(seen.clone());
    stage.app().keep_saved();
    stage.comes_to("the rest is written", |stage| {
        saved(stage).bookmarks == [stage.path("in")]
    });
    assert!(!saved(&stage).has_history());
    assert!(stage.app().saved.visits.contains_key(&seen));
    stage.app().finish();
    assert!(!saved(&stage).has_history());

    stage.app().settings.recents_store = RecentsStore::Off;
    stage.app().keep_settings();
    stage.app().keep_saved();
    stage.comes_to("nothing is known", |stage| {
        !stage.window.state.saved.has_history()
    });
}

#[test]
fn the_window_is_written_while_it_is_open() {
    let mut stage = plain(&["in/deep/"]);
    stage.go("in");
    wait(&mut stage, 1.0);
    assert_eq!(session(&stage), None, "not with every step");
    stage.comes_to("it is written", |stage| {
        session(stage) == Some(stage.path("in"))
    });
    // One that stays as it is writes nothing, and does not wake for it.
    let file = stage.folder.path().join("state").join(Session::FILE);
    fs::remove_file(&file).unwrap();
    wait(&mut stage, 8.0);
    assert!(!file.exists());
    assert_eq!(stage.app().poll_keep(1e6), (false, None));
    stage.go("in/deep");
    stage.comes_to("it is written again", |stage| {
        session(stage) == Some(stage.path("in/deep"))
    });
}

#[test]
fn a_window_opened_for_a_folder_is_not_how_things_are_left() {
    let mut stage = plain(&["home/", "asked/"]);
    stage.go("home");
    stage.app().finish();
    let home = stage.path("home");
    assert_eq!(session(&stage).as_deref(), Some(home.as_path()));
    let asked = stage.path("asked");
    let mut other = another(&mut stage, &[asked]);
    for at in 0..20 {
        other.poll_keep(f64::from(at));
    }
    other.finish();
    assert_eq!(session(&stage).as_deref(), Some(home.as_path()));
    let again = another(&mut stage, &[]);
    assert_eq!(again.tab().path, home);
}

#[test]
fn windows_undo_what_they_did_and_know_what_others_took_back() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    let home = stage.path("");
    stage.select(&["a.txt"]);
    stage.run(Command::Trash);
    stage.app().jobs.finish();

    let mut other = another(&mut stage, std::slice::from_ref(&home));
    let labels = |app: &App| -> Vec<String> {
        let rows = maia_ops::undo::rows(&app.jobs.stack).into_iter();
        rows.map(|row| row.label).collect()
    };
    let until = |app: &mut App, is: &dyn Fn(&App) -> bool| {
        for _ in 0..2_000 {
            app.poll_jobs(false);
            if is(app) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("it never comes to that: {:?}", labels(app));
    };
    until(&mut other, &|app| labels(app).len() == 1);
    let to = vec![(stage.path("b.txt"), "c.txt".into())];
    other.start(maia_ops::Task::Rename(to), None);
    until(&mut other, &|app| labels(app).len() == 2);

    // Taken back here, it is not to be had there, nor offered by a button that is still up.
    other.notices.offer(
        concat!("Moved a.txt to ", the_bin!()),
        "Undo",
        Command::Undo,
    );
    stage.run(Command::Undo);
    assert!(stage.is("a.txt"));
    stage.app().jobs.finish();
    other.jobs.look();
    until(&mut other, &|app| labels(app) == ["Rename b.txt to c.txt"]);
    assert!(other.notices.all().iter().all(|it| it.offer.is_none()));
    other.jobs.finish();
    let mut next = another(&mut stage, &[home]);
    until(&mut next, &|app| labels(app).len() == 2);
    assert_eq!(
        labels(&next),
        [
            concat!("Move a.txt to ", the_bin!()),
            "Rename b.txt to c.txt"
        ]
    );
    assert!(next.jobs.stack.next_redo().is_some());
}

#[test]
fn the_undo_of_another_window_is_seen_while_this_one_is_open() {
    let mut stage = Stage::new(&["a.txt"]);
    let home = stage.path("");
    stage.select(&["a.txt"]);
    stage.run(Command::Trash);
    stage.app().jobs.finish();
    let mut other = another(&mut stage, &[home]);
    // The folder is there only since the list was written.
    stage.app().rewatch();
    while other.jobs.stack.next_undo().is_none() {
        other.poll_jobs(false);
    }
    other.jobs.stack.undo().unwrap();
    other.jobs.finish();
    stage.comes_to("it can't be undone here", |stage| {
        stage.window.state.jobs.stack.next_undo().is_none()
    });
}

fn action(name: &str) -> CustomAction {
    CustomAction {
        name: name.into(),
        command: name.to_lowercase(),
        ..CustomAction::default()
    }
}

/// The editor of three actions at the second one, and a window beside it.
fn edits_two_of_three() -> (Stage, App) {
    let mut stage = Stage::new(&["a.txt"]);
    stage.app().settings.custom_actions = ["One", "Two", "Three"].map(action).into();
    stage.app().keep_settings();
    let config = stage.folder.path().join("config");
    stage.comes_to("it is written", |_| {
        Settings::load(&config).custom_actions.len() == 3
    });
    let home = stage.path("");
    let other = another(&mut stage, &[home]);
    stage.run(Command::CustomActions);
    stage.click("actions/one/1");
    stage.click("actions/command");
    stage.press("end");
    (stage, other)
}

/// What the actions are called and what they run.
fn actions(stage: &Stage) -> Vec<(&str, &str)> {
    let all = stage.window.state.settings.custom_actions.iter();
    all.map(|it| (it.name.as_str(), it.command.as_str()))
        .collect()
}

#[test]
fn the_action_that_is_edited_is_followed_when_another_window_takes_one_out() {
    let (mut stage, mut other) = edits_two_of_three();
    other.settings.custom_actions.remove(0);
    other.keep_settings();
    other.finish();
    stage.comes_to("it is here", |stage| actions(stage).len() == 2);
    stage.write(" -v");
    assert_eq!(actions(&stage), [("Two", "two -v"), ("Three", "three")]);
    stage.click("actions/delete");
    assert_eq!(actions(&stage), [("Three", "three")]);
    stage.click("actions/back");
    assert_eq!(actions(&stage), [("Two", "two -v"), ("Three", "three")]);
    assert!(!stage.shows("Undo delete"), "it is back once");
}

#[test]
fn nothing_is_written_to_another_action_when_the_edited_one_went() {
    let (mut stage, mut other) = edits_two_of_three();
    other.settings.custom_actions.remove(1);
    other.keep_settings();
    other.finish();
    stage.comes_to("it is here", |stage| actions(stage).len() == 2);
    // The one that is shown now says what it has.
    stage.click("actions/command");
    stage.press("end");
    stage.write("!");
    assert_eq!(actions(&stage), [("One", "one"), ("Three", "three!")]);
}

#[test]
fn smart_folders_of_two_windows_stay_two() {
    let mut stage = Stage::new(&["a/", "b/"]);
    let (home, a, b) = (stage.path(""), stage.path("a"), stage.path("b"));
    let mut other = another(&mut stage, &[home]);
    let made = |name: &str, root: PathBuf| SmartFolder {
        name: name.into(),
        root,
        ..SmartFolder::default()
    };
    stage.app().keep_smart(made("Mine", a));
    other.keep_smart(made("Theirs", b));
    other.finish();
    stage.comes_to("both are here", |stage| {
        stage.window.state.saved.smart.len() == 2
    });
    let app = stage.app();
    let shown = app.tab().smart.clone().unwrap();
    let known = app.saved.smart.iter().find(|it| it.id == shown.id);
    assert_eq!(known.unwrap().name, "Mine");
}

#[test]
fn one_file_is_known_to_be_written_when_the_other_could_not_be() {
    let mut stage = Stage::new(&["a/"]);
    let data = stage.folder.path().join("data");
    // A file where the folder belongs.
    fs::remove_dir_all(&data).unwrap();
    fs::write(&data, "").unwrap();
    let config = stage.folder.path().join("config");
    let is_shown = move || Settings::load(&config).show_hidden;
    let bookmark = stage.path("a");
    stage.app().settings.show_hidden = true;
    stage.app().keep_settings();
    stage.app().saved.bookmarks.push(bookmark.clone());
    stage.app().keep_saved();
    stage.comes_to("it is said", |stage| {
        let said = stage.window.state.notices.all();
        said.iter()
            .any(|it| it.words.contains("could not be written"))
    });
    assert!(is_shown());
    // Put back to what it was before.
    fs::remove_file(&data).unwrap();
    fs::create_dir(&data).unwrap();
    stage.app().settings.show_hidden = false;
    stage.app().keep_settings();
    stage.comes_to("it is written", |_| !is_shown());
    assert!(!stage.app().settings.show_hidden);
    stage.comes_to("the other too", |stage| {
        saved(stage).bookmarks.contains(&bookmark)
    });
}

#[test]
fn damaged_settings_of_which_no_copy_can_be_kept_are_left_alone() {
    let mut stage = Stage::new(&["a/"]);
    let file = stage.folder.path().join("config").join(Settings::FILE);
    fs::create_dir_all(file.with_extension("json.bak")).unwrap();
    fs::write(&file, "{ mine, half written").unwrap();
    stage.app().settings.show_hidden = true;
    for _ in 0..3 {
        let own = CustomAction::default();
        stage.app().settings.custom_actions.push(own);
        stage.app().keep_settings();
        wait(&mut stage, 2.0);
        stage.comes_to("it is said", |stage| stage.app().notices.complaints() > 0);
        stage.rest();
    }
    assert!(stage.app().settings.show_hidden, "it goes on without");
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text, "{ mine, half written");
    let app = stage.app();
    assert!(
        app.notices
            .all()
            .iter()
            .any(|it| it.words.contains("damaged"))
    );
    let said: Vec<_> = app.notices.all().iter().map(|it| &it.words).collect();
    assert_eq!(app.notices.complaints(), 1, "{said:?}");
    // A copy can be kept again.
    fs::remove_dir(file.with_extension("json.bak")).unwrap();
    app.keep_settings();
    let config = stage.folder.path().join("config");
    stage.comes_to("it is written", |_| Settings::load(&config).show_hidden);
    let kept = fs::read_to_string(file.with_extension("json.bak")).unwrap();
    assert_eq!(kept, "{ mine, half written");
}

#[test]
fn who_loses_damaged_settings_is_told_where_they_are() {
    let mut stage = plain(&["a.txt"]);
    let [config, _] = stage.app().kept_in();
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join(Settings::FILE), "{ mine, half").unwrap();
    let app = another(&mut stage, &[]);
    let said = app.notices.all().iter().map(|it| it.words.as_str());
    let kept = format!("{}.bak", Settings::FILE);
    assert!(said.into_iter().any(|words| words.ends_with(&kept)));
}

#[test]
fn what_another_window_no_longer_writes_down_is_still_known_here() {
    let mut stage = Stage::new(&["in/"]);
    stage.go("in");
    stage.comes_to("it is written", |stage| saved(stage).has_history());
    let home = stage.path("");
    let mut other = another(&mut stage, &[home]);
    other.settings.recents_store = RecentsStore::Session;
    other.keep_settings();
    other.finish();
    assert!(!saved(&stage).has_history());
    stage.comes_to("it is chosen here too", |stage| {
        stage.window.state.settings.recents_store == RecentsStore::Session
    });
    wait(&mut stage, 2.0);
    let seen = stage.path("in");
    assert!(stage.app().saved.visits.contains_key(&seen));
}

#[test]
fn the_settings_of_the_version_before_are_kept_once() {
    let mut stage = plain(&["a.txt"]);
    let [config, data] = stage.app().kept_in();
    let old = [
        (
            config.join("config.json"),
            r#"{"version":2,"theme":"Nord"}"#,
        ),
        (data.join("userdata.json"), r#"{"seen_version":"0.7.0"}"#),
    ];
    for (file, text) in &old {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let mut app = another(&mut stage, &[]);
    app.greet();
    app.settings.theme = "Day".into();
    app.keep_settings();
    app.finish();
    let mut next = another(&mut stage, &[]);
    next.greet();
    next.settings.theme = "Night".into();
    next.keep_settings();
    next.finish();
    let aside = |file: &Path| PathBuf::from(format!("{}.before-0.8.0", file.display()));
    let [(settings, text), (remembered, _)] = old;
    assert_eq!(fs::read_to_string(aside(&settings)).unwrap(), text);
    assert_ne!(fs::read_to_string(settings).unwrap(), text);
    // That version reads this one, and a copy would keep what a person has cleared since.
    assert!(!aside(&remembered).exists());
}
