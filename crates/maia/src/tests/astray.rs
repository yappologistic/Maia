//! Folders that go away while they are shown.

use maia_base::files::rename_new;
use maia_config::Command;

use super::Stage;
use crate::app::App;
use crate::tab::Moment;

fn paths(stage: &mut Stage) -> Vec<std::path::PathBuf> {
    let tabs = stage.app().panels.now().tabs().iter();
    tabs.map(|tab| tab.path.clone()).collect()
}

#[test]
fn a_tab_goes_to_the_nearest_folder_that_is_there() {
    let mut stage = Stage::new(&["in/deep/down/x.txt", "in/y.txt"]);
    stage.go("in/deep/down");
    std::fs::remove_dir_all(stage.path("in/deep")).unwrap();
    stage.comes_to("it is above", |stage| {
        stage.window.state.tab().path == stage.path("in")
    });
    assert!(stage.says("“down” is not there. This is the nearest folder"));
    assert_eq!(stage.names(), ["y.txt"]);
    // The way back leads past it, and there is no step to it.
    stage.run(Command::Back);
    assert_eq!(stage.window.state.tab().path, stage.path(""));
    assert!(!stage.app().can(Command::Back));
    stage.go("in/never/was");
    assert_eq!(stage.window.state.tab().path, stage.path("in"));
    // It is where it was, and no step back leads there.
    stage.run(Command::Home);
    stage.go("in");
    stage.go("in/never");
    stage.run(Command::Back);
    assert_ne!(stage.window.state.tab().path, stage.path("in"));
}

#[test]
fn tabs_behind_and_lists_of_all_below_go_too() {
    let mut stage = Stage::new(&["in/deep/x.txt", "y.txt"]);
    let (home, deep) = (stage.path(""), stage.path("in/deep"));
    let id = stage.app().panels.active();
    stage.app().new_tab(id, Moment::new(deep.clone()), false);
    stage.app().new_tab(id, Moment::new(deep), true);
    stage.rest();
    stage.run(Command::ToggleFlatten);
    assert_eq!(stage.names(), ["x.txt"]);
    let gone = vec![stage.path("in")];
    stage.app().trash(gone);
    stage.comes_to("all are at home", |stage| {
        paths(stage).iter().all(|path| *path == home)
    });
    assert!(!stage.app().tab().flat);
    assert_eq!(stage.names(), ["y.txt"]);
}

#[test]
fn a_drive_that_is_not_mounted_is_no_folder_that_went() {
    let mut stage = Stage::new(&[]);
    for place in [crate::place::COMPUTER, crate::place::GITHUB] {
        let id = stage.app().panels.active();
        stage.app().go(id, Moment::new(place.into()));
        stage.rest();
        assert_eq!(stage.app().tab().path, std::path::Path::new(place));
    }
}

#[test]
fn tabs_that_are_put_back_wait_for_a_drive_that_is_away() {
    let size = (1000.0, 700.0);
    let files = ["usb/photos/a.jpg", "usb/films/b.txt"];
    let mut stage = Stage::with(size, &files, |around, _| App::open(around, &[]));
    stage.go("usb/photos");
    stage.app().tab_mut().pinned = true;
    let id = stage.app().panels.active();
    let films = stage.path("usb/films");
    stage.app().new_tab(id, Moment::new(films.clone()), true);
    stage.rest();
    stage.app().finish();

    let (usb, away) = (stage.path("usb"), stage.folder.path().join("away"));
    rename_new(&usb, &away).unwrap();
    // The window opens again without it, and once more when it is there.
    let around = stage.app().engines.around.clone();
    *stage.app() = App::open(around.clone(), &[]);
    stage.rest();
    assert!(stage.shows("This folder is not there"));
    let expected = [stage.path("usb/photos"), films];
    assert_eq!(paths(&mut stage), expected);
    stage.app().finish();
    rename_new(&away, &usb).unwrap();
    *stage.app() = App::open(around, &[]);
    stage.rest();
    assert_eq!(paths(&mut stage), expected);
    assert_eq!(stage.names(), ["b.txt"]);

    // The one that is pinned stays while it is open, too, and comes back when asked.
    rename_new(&usb, &away).unwrap();
    stage.app().panels.now_mut().show(0);
    stage.run(Command::Refresh);
    assert!(stage.shows("This folder is not there"));
    rename_new(&away, &usb).unwrap();
    stage.click("look-again");
    assert_eq!(stage.names(), ["a.jpg"]);
}
