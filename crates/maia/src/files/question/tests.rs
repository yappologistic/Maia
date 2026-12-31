use std::fs;

use maia_config::Command;
use maia_ops::{Task, Transfer};
use maia_ui::icons;

use super::*;
use crate::ask::Ask;
use crate::files::scenes;
use crate::tests::Stage;

const NAMES: [&str; 3] = ["Garden plan.pdf", "Letter to the council.txt", "Seeds.csv"];

struct Asked(Stage);

impl Asked {
    fn new(folders: bool) -> Self {
        let mut stage = Stage::new(&["Documents/a.txt"]);
        stage.window.update(|app, _| {
            if folders {
                scenes::question_folder(app);
            } else {
                scenes::question(app);
            }
        });
        stage.rest();
        assert!(stage.shows("“Garden plan.pdf” is already there"));
        Self(stage)
    }

    /// Waits until the question can have been read, and answers it with a key.
    fn answer(&mut self, keys: &str) {
        self.0.pause();
        self.0.press(keys);
    }

    fn there(&self, name: &str) -> PathBuf {
        let folder = self.0.folder.path().join("state/scenes/question/Allotment");
        folder.join(name)
    }

    /// The size of what is there under `name`, or nothing.
    fn size(&self, name: &str) -> Option<u64> {
        self.there(name).metadata().ok().map(|about| about.len())
    }

    fn sizes(&self) -> [Option<u64>; 3] {
        NAMES.map(|name| self.size(name))
    }
}

const OLD: [Option<u64>; 3] = [Some(1_200), Some(1_201), Some(1_202)];
const NEW: [Option<u64>; 3] = [Some(4_800), Some(4_801), Some(4_802)];

#[test]
fn each_answer_does_what_it_says_and_undo_takes_all_back() {
    let mut it = Asked::new(false);
    assert!(it.0.shows("The one coming becomes “Garden plan (1).pdf”"));
    it.answer("enter");
    assert!(it.0.shows("“Letter to the council.txt” is already there"));
    it.answer("s");
    it.answer("r");
    assert_eq!(it.sizes(), [OLD[0], OLD[1], NEW[2]]);
    assert_eq!(it.size("Garden plan (1).pdf"), NEW[0]);
    assert_eq!(it.0.trashed(), 1, "what was replaced is not in the trash");
    it.0.run(Command::Undo);
    assert_eq!(it.sizes(), OLD);
    assert_eq!(it.size("Garden plan (1).pdf"), None);
}

#[test]
fn both_files_show_what_is_on_them() {
    let photo = include_bytes!("../../../../maia-media/samples/grey.jpg");
    let mut stage = Stage::new(&["there/", "from/"]);
    for folder in ["from", "there"] {
        fs::write(stage.path(folder).join("beach.jpg"), photo).unwrap();
    }
    let task = Task::Copy(Transfer {
        otherwise: Conflict::Ask,
        ..Transfer::new(vec![stage.path("from/beach.jpg")], stage.path("there"))
    });
    stage.window.update(|app, _| app.start(task, None));
    stage.wait_until(|stage| stage.shows("“beach.jpg” is already there"));
    stage.wait_until(|stage| stage.count("picture/") == 2);
    stage.pause();
    stage.press("s");
    stage.rest();
    assert_eq!(stage.count("picture/"), 0);
}

#[test]
fn one_answer_is_enough_for_all() {
    let mut it = Asked::new(false);
    it.0.click("taken/all");
    it.0.pause();
    it.0.click("taken/replace");
    assert_eq!((it.sizes(), it.0.trashed()), (NEW, 3));
}

#[test]
fn only_what_is_newer_replaces() {
    let mut it = Asked::new(false);
    let old = SystemTime::now() + std::time::Duration::from_mins(150);
    let there = fs::File::options().write(true).open(it.there(NAMES[0]));
    there.unwrap().set_modified(old).unwrap();
    it.answer("n");
    it.answer("s");
    it.answer("s");
    assert_eq!(it.sizes(), OLD);
}

#[test]
fn another_name_is_typed_with_its_extension_kept() {
    let mut it = Asked::new(false);
    it.answer("f2");
    it.0.write("Beds/");
    it.0.press("enter");
    assert!(it.0.shows("can't have “/”"), "a wrong name was taken");
    it.0.window.key(KeyEvent {
        key: Key::Backspace,
        mods: rune::Mods::default(),
    });
    it.0.press("enter");
    it.0.click("taken/all");
    it.answer("s");
    assert_eq!(it.size("Beds.pdf"), NEW[0]);
    assert_eq!(it.sizes(), OLD);
}

#[test]
fn folders_are_merged_with_both_contents_kept() {
    let mut it = Asked::new(true);
    fs::write(it.there(NAMES[0]).join("b"), "mine").unwrap();
    it.answer("m");
    it.0.click("taken/all");
    it.answer("s");
    let inside = |name: &str| fs::read_to_string(it.there(NAMES[0]).join(name)).unwrap();
    assert_eq!(
        (inside("a").as_str(), inside("b").as_str()),
        ("new", "mine")
    );
}

#[test]
fn a_question_left_open_waits_on_the_card_of_its_job() {
    let mut it = Asked::new(false);
    it.0.press("escape");
    assert!(!it.0.shows("Keep Both") && it.0.shows("A question for you"));
    assert_eq!(it.sizes(), OLD);
    it.0.click("transfers");
    let id = it.0.app().jobs.running[0].job.id;
    it.0.click(&format!("job/{id}/answer"));
    it.0.click("taken/stop");
    for _ in 0..500 {
        it.0.window.frame(0.02);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(it.0.app().jobs.running.is_empty());
    assert_eq!((it.sizes(), it.0.trashed()), (OLD, 0));
}

/// The most common answers are on the card itself, and a double click gives only one of them.
#[test]
fn the_card_of_a_job_takes_an_answer() {
    let mut it = Asked::new(false);
    it.0.press("escape");
    it.0.click("transfers");
    assert!(it.0.shows("“Garden plan.pdf” is already in Allotment"));
    let id = it.0.app().jobs.running[0].job.id;
    let replace = it.0.at(&format!("job/{id}/Replace"));
    it.0.double_click(replace);
    it.0.rest();
    assert_eq!((it.sizes(), it.0.trashed()), ([NEW[0], OLD[1], OLD[2]], 1));
    it.0.pause();
    it.0.click(&format!("job/{id}/Skip"));
    it.0.pause();
    it.0.click(&format!("job/{id}/Keep Both"));
    it.0.rest();
    assert_eq!((it.sizes(), it.0.trashed()), ([NEW[0], OLD[1], OLD[2]], 1));
    assert_eq!(it.size("Seeds (1).csv"), NEW[2]);
}

#[test]
fn what_is_typed_as_it_comes_up_answers_nothing() {
    let mut it = Asked::new(false);
    for keys in ["r", "k", "s", "enter", "x", "f2"] {
        it.0.press(keys);
    }
    assert!(it.0.shows("“Garden plan.pdf” is already there"));
    assert_eq!((it.sizes(), it.0.trashed()), (OLD, 0));
    it.answer("r");
    assert!(it.0.shows("“Letter to the council.txt” is already there"));
    // The next one is not answered with it, by a key or by a second press at the same place.
    it.0.press("r");
    it.0.click("taken/replace");
    it.0.click("taken/replace");
    assert_eq!((it.sizes(), it.0.trashed()), ([NEW[0], OLD[1], OLD[2]], 1));
}

/// A window that was asked to copy `a.txt` over another while the person writes elsewhere.
fn copies_while(writes: impl FnOnce(&mut Stage)) -> Stage {
    let mut stage = Stage::new(&["a.txt", "into/a.txt", "bird.txt"]);
    writes(&mut stage);
    let (from, into) = (stage.path("a.txt"), stage.path("into"));
    stage.app().transfer(vec![from], into, false, Conflict::Ask);
    stage.comes_to("the job asks", |stage| stage.shows("A question for you"));
    stage
}

#[test]
fn it_does_not_take_the_keyboard_from_a_field() {
    let mut stage = copies_while(|stage| stage.run(Command::FocusFilter));
    assert!(stage.shows("A job has a question about “a.txt”"));
    assert!(!stage.shows("Keep Both"));
    stage.write("birds");
    stage.pause();
    assert!(!stage.shows("Keep Both"));
    assert_eq!(stage.app().tab().filter.text, "birds");
    assert_eq!(stage.app().jobs.running.len(), 1);
    // It comes up once nothing is typed any more.
    stage.press("escape");
    stage.sees("Keep Both");
    assert!(!stage.shows("A job has a question"));
    stage.pause();
    stage.press("s");
    stage.comes_to("the job is over", |stage| {
        stage.app().jobs.running.is_empty()
    });
}

#[test]
fn it_does_not_take_the_keyboard_from_the_terminal() {
    let mut stage = copies_while(|stage| {
        stage.terminal_prints("");
        stage.run(Command::TerminalPanel);
    });
    stage.write("rks");
    stage.pause();
    assert!(!stage.shows("Keep Both"));
    assert_eq!(stage.app().jobs.running.len(), 1);
    stage.run(Command::TerminalPanel);
    stage.sees("Keep Both");
}

#[test]
fn without_a_trash_a_question_says_that_what_is_replaced_is_gone() {
    let mut stage = Stage::without_trash(&["there/a.txt", "from/a.txt"]);
    fs::write(stage.path("from/a.txt"), "new").unwrap();
    let task = Task::Copy(Transfer {
        otherwise: Conflict::Ask,
        ..Transfer::new(vec![stage.path("from/a.txt")], stage.path("there"))
    });
    stage.window.update(|app, _| app.start(task, None));
    stage.wait_until(|stage| stage.shows("“a.txt” is already there"));
    assert!(stage.shows(GONE_FOR_GOOD) && !stage.shows("goes to"));
    // The card of the job answers too, and says the same.
    stage.press("escape");
    stage.run(Command::Transfers);
    assert!(stage.shows(GONE_FOR_GOOD));
    stage.pause();
    stage.click("job/1/Replace");
    stage.rest();
    let now = fs::read_to_string(stage.path("there/a.txt"));
    assert_eq!(now.unwrap(), "new");
}

#[test]
fn a_job_that_replaces_without_asking_asks_where_there_is_no_trash() {
    let mut stage = Stage::without_trash(&["a.txt", "b.txt"]);
    fs::write(stage.path("b.txt"), "earlier").unwrap();
    let old = fs::read_to_string(stage.path("a.txt")).unwrap();
    let put_back = Task::PutBack {
        version: stage.path("b.txt"),
        to: stage.path("a.txt"),
    };
    for (answer, now) in [("ask/no", old.as_str()), ("ask/0", "earlier")] {
        let task = put_back.clone();
        stage.window.update(|app, _| app.start(task, None));
        stage.wait_until(|stage| stage.shows("Restore a.txt?"));
        assert!(stage.shows(GONE_FOR_GOOD));
        assert_eq!(fs::read_to_string(stage.path("a.txt")).unwrap(), old);
        // A press that was on its way as it came up is no answer.
        stage.click(answer);
        assert!(stage.shows("Restore a.txt?"));
        assert_eq!(fs::read_to_string(stage.path("a.txt")).unwrap(), old);
        stage.pause();
        stage.click(answer);
        stage.rest();
        let is = fs::read_to_string(stage.path("a.txt")).unwrap();
        assert_eq!(is, now, "{:?}", stage.app().notices.all());
    }
}

/// The person is at something else when the job knows. It asks once they are done, and what they
/// open meanwhile loses it nothing.
#[test]
fn a_job_that_ends_while_a_dialog_is_open_asks_after_it() {
    let mut stage = Stage::without_trash(&["a.txt", "b.txt"]);
    fs::write(stage.path("b.txt"), "earlier").unwrap();
    let old = fs::read_to_string(stage.path("a.txt")).unwrap();
    let task = Task::PutBack {
        version: stage.path("b.txt"),
        to: stage.path("a.txt"),
    };
    stage.run(Command::SaveLayout);
    stage.window.update(|app, _| app.start(task, None));
    stage.rest();
    assert!(!stage.shows("Restore a.txt?"), "it takes no other's place");
    let failed = &stage.app().files.transfers.ended;
    assert!(failed.is_empty(), "it is to be asked, and has not failed");
    stage.run(Command::Options);
    assert!(!stage.shows("Restore a.txt?"));
    stage.press("escape");
    stage.sees("Restore a.txt?");
    assert_eq!(fs::read_to_string(stage.path("a.txt")).unwrap(), old);
    stage.pause();
    stage.click("ask/0");
    stage.rest();
    let now = fs::read_to_string(stage.path("a.txt")).unwrap();
    assert_eq!(now, "earlier");
}

/// It comes up where the one before it was, under the same finger. Its button is not the one that
/// has the keyboard, and is deaf to a press that was on its way.
#[test]
fn a_question_that_waited_is_not_answered_with_the_one_before_it() {
    for way in [
        "Return twice",
        "a click and Return",
        "two clicks",
        "Return later",
    ] {
        let mut stage = Stage::without_trash(&["a.txt", "b.txt"]);
        let old = fs::read_to_string(stage.path("a.txt")).unwrap();
        fs::write(stage.path("b.txt"), "earlier").unwrap();
        let first = Ask::new(&icons::TRASH_2, "First?", "It harms nobody.");
        let first = first.answer("Run", |_, _| {});
        let task = Task::PutBack {
            version: stage.path("b.txt"),
            to: stage.path("a.txt"),
        };
        stage.window.update(|app, _| {
            app.show(first);
            app.start(task, None);
        });
        stage.rest();
        assert!(stage.shows("First?"));
        match way {
            "a click and Return" => {
                stage.click("ask/0");
                stage.press("enter");
            }
            "two clicks" => {
                stage.click("ask/0");
                stage.click("ask/0");
            }
            _ => {
                stage.press("enter");
                stage.sees("Restore a.txt?");
                if way == "Return later" {
                    stage.pause();
                }
                stage.press("enter");
            }
        }
        stage.rest();
        let now = fs::read_to_string(stage.path("a.txt")).unwrap();
        assert_eq!(now, old, "{way}");
        // Nobody can have read it before, and nothing else says that nothing was done.
        let is_asked = stage.shows("Restore a.txt?");
        assert_eq!(is_asked, way != "Return later", "{way}");
    }
}
