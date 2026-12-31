//! Requests from outside and the window that asks for a file.

use maia_desktop::portal::{Choice, Ending, Filter, Mode, Pick, Rule};
use maia_desktop::single::{Ask, Request, launch, socket_path};
use maia_desktop::{portal, single};

use super::*;
use crate::places::picker::{NAME, name};

impl Stage {
    fn ask(&mut self, ask: Ask) {
        let request = Request { ask, token: None };
        self.window.update(|app, _| app.take_request(request));
        self.arrive();
    }

    /// Waits for what is looked at in the background.
    fn arrive(&mut self) {
        for _ in 0..200 {
            self.rest();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn tabs(&self) -> Vec<String> {
        let tabs = self.window.state.panels.now().tabs();
        tabs.iter().map(crate::tab::Tab::title).collect()
    }

    fn here(&self) -> PathBuf {
        self.window.state.tab().path.clone()
    }
}

#[test]
fn a_later_launch_opens_tabs_in_the_window() {
    let mut stage = Stage::new(&["a/x.txt", "a/y.txt", "b/"]);
    let folders = Folders {
        runtime: Some(stage.folder.path().into()),
        ..stage.app().engines.around.folders.clone()
    };
    let socket = socket_path(&folders, &stage.app().engines.around.session.clone());
    let nothing = Request::launch(Vec::new(), None);
    let single::Launch::First(listener) = launch(&socket, &nothing) else {
        panic!("nobody else is there");
    };
    stage.app().stand_by(Some(listener));
    let paths = vec![stage.path("b"), stage.path("a/y.txt")];
    let later = launch(&socket, &Request::launch(paths, None));
    assert!(matches!(later, single::Launch::Handed));
    stage.arrive();
    assert_eq!(stage.tabs().len(), 3);
    assert_eq!(stage.here(), stage.path("a"));
    assert_eq!(stage.chosen(), ["y.txt"]);
}

#[test]
fn an_event_of_the_system_opens_folders_and_chooses_files() {
    let mut stage = Stage::new(&["a/x.txt", "a/y.txt", "b/"]);
    let named = |stage: &mut Stage, names: &[&str]| {
        let paths = names.iter().map(|name| stage.path(name)).collect();
        stage.window.update(|app, _| app.asked_by_event(paths));
        stage.arrive();
    };
    named(&mut stage, &["b"]);
    assert_eq!((stage.tabs().len(), stage.here()), (2, stage.path("b")));
    named(&mut stage, &["a/y.txt"]);
    assert_eq!((stage.tabs().len(), stage.here()), (3, stage.path("a")));
    assert_eq!(stage.chosen(), ["y.txt"]);
    // What is on screen already is taken for the next ones.
    named(&mut stage, &["b"]);
    named(&mut stage, &["a/x.txt", "a/y.txt"]);
    assert_eq!((stage.tabs().len(), stage.here()), (3, stage.path("a")));
    assert_eq!(stage.chosen(), ["x.txt", "y.txt"]);
}

#[test]
fn show_in_folder_takes_the_tab_that_is_there() {
    let mut stage = Stage::new(&["a/x.txt", "a/y.txt", "a/z.txt"]);
    let both = vec![stage.path("a/x.txt"), stage.path("a/z.txt")];
    stage.ask(Ask::Show(both));
    assert_eq!((stage.tabs().len(), stage.here()), (2, stage.path("a")));
    assert_eq!(stage.chosen(), ["x.txt", "z.txt"]);
    // A download that has just landed.
    std::fs::write(stage.path("a/new.txt"), "").unwrap();
    stage.ask(Ask::Show(vec![stage.path("a/new.txt")]));
    assert_eq!(stage.tabs().len(), 2);
    assert_eq!(stage.chosen(), ["new.txt"]);
    stage.ask(Ask::Show(vec![stage.path("a/none")]));
    assert!(stage.shows("it is not there"));
}

/// A window that asks `pick`.
fn asking(pick: Pick, files: &[&str]) -> Stage {
    Stage::with((980.0, 640.0), files, |around, _| {
        App::to_pick(around, pick, None)
    })
}

fn pick(mode: Mode) -> Pick {
    Pick {
        mode,
        ..Pick::default()
    }
}

fn images() -> Vec<Filter> {
    let filter = |name: &str, glob: &str| Filter {
        name: name.into(),
        rules: vec![Rule::Glob(glob.into())],
    };
    vec![filter("Images", "*.png"), filter("All files", "*")]
}

fn answer(stage: &Stage) -> Option<&(portal::Answer, Option<PathBuf>)> {
    stage.window.state.picking.as_ref()?.answer()
}

fn answered(stage: &Stage) -> (Ending, Vec<String>) {
    let (answer, _) = answer(stage).expect("there is an answer");
    let names = answer.addresses.iter().map(|address| {
        let path = maia_base::uri::to_path(address).unwrap();
        path.file_name().unwrap().to_string_lossy().into_owned()
    });
    (answer.ending, names.collect())
}

#[test]
fn a_file_is_picked_through_the_filter() {
    let mut stage = asking(
        Pick {
            filters: images(),
            title: "Attach a Picture".into(),
            ..pick(Mode::Open)
        },
        &["a.png", "b.txt", "in/c.png"],
    );
    assert!(stage.shows("Attach a Picture"));
    assert_eq!(stage.names(), ["in", "a.png"], "folders can be walked into");
    stage.window.click("pick/go");
    assert!(answer(&stage).is_none(), "nothing is chosen yet");
    stage.run(Command::TypesFilter);
    stage.press("down");
    stage.press("down");
    stage.press("enter");
    assert_eq!(stage.names(), ["in", "a.png", "b.txt"]);
    let item = stage.item("b.txt");
    stage.click(&item);
    assert!(stage.shows("b.txt"));
    stage.window.click("pick/go");
    assert_eq!(answered(&stage), (Ending::Picked, vec!["b.txt".into()]));
    assert_eq!(answer(&stage).unwrap().0.filter, Some(1));
}

#[test]
fn enter_goes_into_folders_and_picks_files() {
    let mut stage = asking(pick(Mode::Open), &["in/c.png"]);
    stage.press("down");
    stage.press("enter");
    assert_eq!(stage.here(), stage.path("in"));
    assert!(answer(&stage).is_none());
    stage.press("down");
    stage.press("enter");
    assert_eq!(answered(&stage).1, ["c.png"]);
}

#[test]
fn enter_picks_the_first_file_and_the_button_waits_for_a_choice() {
    let mut stage = asking(pick(Mode::Open), &["a.txt", "b.txt"]);
    stage.window.click("pick/go");
    assert!(answer(&stage).is_none(), "nobody has chosen one");
    stage.press("enter");
    assert_eq!(answered(&stage).1, ["a.txt"]);
}

/// Nothing is opened in a window that asks, whichever way leads to the file.
#[test]
fn a_file_that_is_looked_for_is_picked() {
    for way in ["filter", "Go To", "the way", "the wheel"] {
        let mut stage = asking(pick(Mode::Open), &["a.txt", "in/letter.txt"]);
        match way {
            "filter" => {
                stage.run(Command::FocusFilter);
                stage.write("a.t");
                stage.press("enter");
            }
            "Go To" => {
                stage.press("ctrl p");
                let path = stage.path("in/letter.txt");
                stage.write(path.to_str().unwrap());
                stage.rest();
                stage.press("enter");
            }
            "the way" => {
                let (panel, folder) = (stage.app().panels.active(), stage.path("in"));
                stage
                    .window
                    .update(|app, _| app.look_below(panel, "way".into(), &folder, None));
                stage.sees("letter.txt");
                stage.press("enter");
            }
            _ => {
                let item = stage.item("a.txt");
                stage.middle_click(&item);
            }
        }
        stage.rest();
        let picked = match way {
            "filter" | "the wheel" => "a.txt",
            _ => "letter.txt",
        };
        assert!(answer(&stage).is_some(), "{way}");
        assert_eq!(
            answered(&stage),
            (Ending::Picked, vec![picked.into()]),
            "{way}"
        );
    }
}

/// The keyboard can be in the filter of a panel that is not in front.
#[test]
fn a_file_is_picked_from_the_panel_that_was_filtered() {
    let mut stage = asking(
        pick(Mode::Open),
        &["a.txt", "b.txt", "in/x.txt", "in/y.txt"],
    );
    let first = stage.app().panels.active();
    stage.run(Command::SplitRight);
    let second = stage.app().panels.active();
    assert_ne!(first, second);
    let within = crate::tab::Moment::new(stage.path("in"));
    stage.window.update(|app, _| app.go(second, within));
    stage.comes_to("the folder", |stage| stage.names() == ["x.txt", "y.txt"]);
    stage.run(Command::FocusFilter);
    stage.write("y");
    stage.rest();
    stage.app().panels.focus(first);
    stage.rest();
    stage.click(&crate::chrome::filter_key(second));
    stage.press("enter");
    let (answer, folder) = answer(&stage).expect("there is an answer");
    let picked = maia_base::uri::to_path(&answer.addresses[0]);
    assert_eq!(picked, Some(stage.path("in/y.txt")));
    assert_eq!(folder.as_ref(), Some(&stage.path("in")));
}

#[test]
fn a_file_that_the_filter_of_the_other_panel_found_is_saved_there() {
    let mut stage = asking(pick(Mode::Save), &["a.txt", "in/x.txt", "in/y.txt"]);
    let first = stage.app().panels.active();
    stage.run(Command::SplitRight);
    let second = stage.app().panels.active();
    let within = crate::tab::Moment::new(stage.path("in"));
    stage.window.update(|app, _| app.go(second, within));
    stage.comes_to("the folder", |stage| stage.names() == ["x.txt", "y.txt"]);
    stage.run(Command::FocusFilter);
    stage.write("y");
    stage.rest();
    stage.app().panels.focus(first);
    stage.rest();
    stage.click(&crate::chrome::filter_key(second));
    stage.press("enter");
    stage.sees("“y.txt” is already there");
    // Who says no and presses the button means the same file.
    stage.press("escape");
    stage.click("pick/go");
    assert!(answer(&stage).is_none() && stage.shows("“y.txt” is already there"));
    stage.window.click("replace/yes");
    let picked = &answer(&stage).expect("there is an answer").0.addresses[0];
    let picked = maia_base::uri::to_path(picked);
    assert_eq!(picked, Some(stage.path("in/y.txt")));
}

/// The question about `in/letter.txt` below the folder shown, which it names from that one on.
fn in_below(stage: &Stage) -> String {
    let home = stage.path("in");
    let home = home.parent().and_then(Path::file_name).unwrap();
    let way = Path::new(home).join("in");
    format!("“letter.txt” is already there, in “{}”", way.display())
}

#[test]
fn saving_over_a_file_of_a_flat_list_means_that_one() {
    let mut stage = asking(pick(Mode::Save), &["in/letter.txt", "letter.txt"]);
    stage.run(Command::ToggleFlatten);
    stage.comes_to("the flat list", |stage| stage.names().len() == 2);
    let below = stage.path("in/letter.txt");
    let found = stage.app().tab().listing.find([below.as_path()]);
    let row = found.first().copied().expect("it is listed");
    let row = crate::list::item_key(stage.app().tab(), row);
    stage.click(&row);
    stage.window.click("pick/go");
    let question = in_below(&stage);
    stage.sees(&question);
    stage.window.click("replace/yes");
    let picked = &answer(&stage).expect("there is an answer").0.addresses[0];
    assert_eq!(maia_base::uri::to_path(picked), Some(below));
}

/// The first of what a filter finds is opened without being chosen. The button means it still when
/// the question was answered with no.
#[test]
fn a_file_that_a_filter_found_in_a_flat_list_is_still_meant_after_no() {
    let mut stage = asking(pick(Mode::Save), &["in/letter.txt", "letter.txt", "x.txt"]);
    stage.run(Command::ToggleFlatten);
    stage.comes_to("the flat list", |stage| stage.names().len() == 3);
    let below = stage.path("in/letter.txt");
    let found = stage.app().tab().listing.find([below.as_path()]);
    let row = found.first().copied().expect("it is listed");
    let panel = stage.app().panels.active();
    stage
        .window
        .update(|app, tx| app.item_activated(panel, row, tx));
    let question = in_below(&stage);
    stage.sees(&question);
    stage.press("escape");
    stage.click("pick/go");
    stage.sees(&question);
    stage.window.click("replace/yes");
    let picked = &answer(&stage).expect("there is an answer").0.addresses[0];
    assert_eq!(maia_base::uri::to_path(picked), Some(below));
}

/// The folder at the foot of the window is that of the panel in front.
#[test]
fn a_folder_in_the_path_of_the_other_panel_is_the_one_saved_in() {
    for way in ["the path", "the list below it"] {
        let mut stage = asking(pick(Mode::Save), &["a.txt", "in/deep/b.txt"]);
        let first = stage.app().panels.active();
        stage.run(Command::SplitRight);
        let second = stage.app().panels.active();
        let within = crate::tab::Moment::new(stage.path("in/deep"));
        stage.window.update(|app, _| app.go(second, within));
        stage.comes_to("the folder", |stage| stage.names() == ["b.txt"]);
        stage.app().panels.focus(first);
        stage.rest();
        let to = stage.path("in");
        if way == "the path" {
            stage.click(&format!("crumb/{}", to.display()));
        } else {
            let above = stage.path("");
            stage
                .window
                .update(|app, _| app.look_below(second, "way".into(), &above, None));
            stage.sees("a.txt");
            stage.press("enter");
        }
        stage.rest();
        assert_eq!(stage.app().panels.active(), second, "{way}");
        assert_eq!(stage.here(), to, "{way}");
    }
}

/// A file is no answer there: its folder is shown, and what is there is not written over unasked.
#[test]
fn a_file_that_is_typed_in_go_to_is_no_folder_and_is_not_written_over() {
    let go = |stage: &mut Stage| {
        stage.press("ctrl p");
        let path = stage.path("in/letter.txt");
        stage.write(path.to_str().unwrap());
        stage.rest();
        stage.press("enter");
        stage.rest();
        assert!(answer(stage).is_none());
    };
    let folder = Pick {
        directory: true,
        ..pick(Mode::Open)
    };
    let mut stage = asking(folder, &["in/letter.txt"]);
    go(&mut stage);
    assert_eq!(stage.here(), stage.path("in"));
    let mut stage = asking(pick(Mode::Save), &["in/letter.txt"]);
    go(&mut stage);
    assert!(stage.shows("“letter.txt” is already there"));
    // Who says no goes on in that folder, where the name belongs.
    stage.press("escape");
    assert_eq!(stage.here(), stage.path("in"));
    stage.click("pick/go");
    assert!(answer(&stage).is_none() && stage.shows("“letter.txt” is already there"));
}

/// The way of a panel that is not in front can be used too, and only that panel goes anywhere.
#[test]
fn a_file_that_is_there_already_is_shown_in_the_panel_it_was_looked_for_in() {
    let mut stage = asking(pick(Mode::Save), &["a.txt", "in/letter.txt"]);
    let first = stage.app().panels.active();
    stage.run(Command::SplitRight);
    let second = stage.app().panels.active();
    stage.app().panels.focus(first);
    let folder = stage.path("in");
    stage
        .window
        .update(|app, _| app.look_below(second, "way".into(), &folder, None));
    stage.sees("letter.txt");
    stage.press("enter");
    stage.rest();
    assert!(stage.shows("“letter.txt” is already there"));
    let mut shown = |panel| stage.app().tab_of(panel).unwrap().path.clone();
    let (before, after) = (shown(first), shown(second));
    assert_eq!((before, after), (stage.path(""), folder));
    // Who says no goes on in that folder, also with the button.
    stage.press("escape");
    stage.click("pick/go");
    assert!(answer(&stage).is_none() && stage.shows("“letter.txt” is already there"));
    stage.window.click("replace/yes");
    let picked = &answer(&stage).expect("there is an answer").0.addresses[0];
    let picked = maia_base::uri::to_path(picked);
    assert_eq!(picked, Some(stage.path("in/letter.txt")));
}

/// No program finds it by such a path.
#[test]
fn a_file_in_an_archive_is_not_handed_over_from_a_column() {
    let mut stage = asking(pick(Mode::Open), &["top.txt", "in/letter.txt"]);
    if !stage.lend(&["bsdtar", "7z"]) {
        return;
    }
    let archive = stage.path("old.zip");
    assert!(stage.done_by("7z", &["a", "old.zip", "top.txt", "in"]));
    std::fs::remove_file(stage.path("top.txt")).unwrap();
    stage.run(Command::Refresh);
    stage.run(Command::ViewColumns);
    let panel = stage.app().panels.active();
    let within = crate::tab::Moment::new(archive.join("in"));
    stage.window.update(|app, _| app.go(panel, within));
    stage.comes_to("what is in it", |stage| stage.names() == ["letter.txt"]);
    let row = stage.window.elements().into_iter().find(|el| {
        el.role == "option"
            && el
                .label
                .as_deref()
                .is_some_and(|it| it.starts_with("top.txt"))
    });
    let [x, y, wide, high] = row.unwrap().rect;
    let (x, y) = (x + wide * 0.9, y + high * 0.5);
    stage.window.pointer_move(x, y);
    stage.window.button_down(x, y, PointerButton::Middle);
    stage.window.button_up(x, y, PointerButton::Middle);
    stage.rest();
    assert!(answer(&stage).is_none());
    assert!(stage.shows("Files inside an archive can't be handed over"));
}

#[test]
fn a_folder_is_picked_and_escape_picks_nothing() {
    let folder = || Pick {
        directory: true,
        ..pick(Mode::Open)
    };
    let mut stage = asking(folder(), &["in/", "x.txt"]);
    assert_eq!(stage.names(), ["in"], "files are no choice");
    stage.press("down");
    stage.press("enter");
    assert_eq!(answered(&stage).1, ["in"]);
    let mut stage = asking(folder(), &["in/"]);
    stage.press("escape");
    assert_eq!(answered(&stage), (Ending::Cancelled, vec![]));
    assert!(answer(&stage).unwrap().1.is_none());
}

#[test]
fn saving_asks_before_it_writes_over() {
    let save = Pick {
        current_name: "draft.txt".into(),
        choices: vec![Choice {
            id: "crlf".into(),
            label: "Windows line ends".into(),
            options: Vec::new(),
            chosen: String::new(),
        }],
        ..pick(Mode::Save)
    };
    let mut stage = asking(save, &["taken.txt"]);
    // The name is chosen up to its ending, so typing changes that part only.
    stage.write("notes");
    let typed = |stage: &Stage| {
        let picking = stage.window.state.picking.as_ref();
        name(picking.unwrap()).text == "notes.txt"
    };
    assert!(typed(&stage));
    stage.click("pick/question/0");
    let item = stage.item("taken.txt");
    stage.click(&item);
    assert!(!typed(&stage), "the name of the file that was chosen");
    stage.click("pick/go");
    assert!(stage.shows("is already there") && answer(&stage).is_none());
    assert!(stage.is_ringed("replace/no"));
    stage.press("enter");
    assert!(answer(&stage).is_none());
    stage.click("pick/go");
    stage.window.click("replace/yes");
    assert_eq!(answered(&stage).1, ["taken.txt"]);
    let choices = &answer(&stage).unwrap().0.choices;
    assert_eq!(choices, &[("crlf".to_owned(), "true".to_owned())]);
}

#[test]
fn return_in_the_name_saves_in_the_folder_shown() {
    let mut stage = asking(pick(Mode::Save), &["in/"]);
    stage.click(NAME);
    stage.write("in");
    stage.press("enter");
    assert_eq!(stage.here(), stage.path("in"), "a folder's name goes there");
    stage.write("a.txt");
    stage.press("enter");
    let (_, folder) = answer(&stage).unwrap();
    assert_eq!(folder.as_deref(), Some(stage.path("in").as_path()));
    assert_eq!(answered(&stage).1, ["a.txt"]);
}

#[test]
fn a_folder_is_made_with_the_button_and_saved_in() {
    let save = Pick {
        current_name: "draft.txt".into(),
        ..pick(Mode::Save)
    };
    let mut stage = asking(save, &["in/"]);
    let button = stage.called("button", "New Folder");
    stage.click(&button);
    stage.comes_to("its name is asked for", |stage| {
        stage.app().underway.rename.is_some()
    });
    stage.write("Lamps");
    stage.press("enter");
    stage.comes_to("it has its name", |stage| stage.is("Lamps"));
    // Return was for the name of the folder, and the one of the file is as it was.
    assert!(answer(&stage).is_none());
    let picking = stage.window.state.picking.as_ref();
    assert_eq!(name(picking.unwrap()).text, "draft.txt");
    let folder = stage.item("Lamps");
    stage.double_click(stage.at(&folder));
    assert_eq!(stage.here(), stage.path("Lamps"));
    stage.click("pick/go");
    let (_, folder) = answer(&stage).unwrap();
    assert_eq!(folder.as_deref(), Some(stage.path("Lamps").as_path()));
    assert_eq!(answered(&stage).1, ["draft.txt"]);
}

#[test]
fn the_answer_is_written_when_the_window_goes() {
    let mut stage = asking(pick(Mode::Open), &["a.txt"]);
    let (to, memory) = (stage.path("answer"), stage.path("folder"));
    let picking = stage.app().picking.as_mut().unwrap();
    picking.to = Some((std::fs::File::create(&to).unwrap(), memory.clone()));
    stage.press("down");
    stage.press("enter");
    let said = answer(&stage).unwrap().0.clone();
    stage.app().finish();
    assert_eq!(portal::Answer::decode(&std::fs::read(&to).unwrap()), said);
    let last = maia_desktop::picker::last_folder(&memory);
    assert_eq!(last, Some(stage.path("")));
    let session = stage.app().engines.around.state.clone();
    assert!(std::fs::read_dir(session).unwrap().next().is_none());
}
