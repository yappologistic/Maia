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
    stage.click("replace/no");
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
