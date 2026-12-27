//! The whole program, from its start to its end. What only `main` puts together is seen nowhere
//! else.

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use maia_base::tool::Tool;
use maia_config::session::Session;
use maia_testkit::{Screen, TempFolder, ask_to_end};

/// How long a slow computer may take for a step.
const PATIENCE: Duration = Duration::from_secs(60);

/// A logout, a shutdown and `kill` send a signal, which ends a program on the spot that does not
/// listen.
#[test]
fn a_signal_closes_the_window_and_the_session_is_kept() {
    let Some(screen) = Screen::open() else {
        return;
    };
    let folder = TempFolder::new();
    let at = |name: &str| folder.path().join(name);
    let mut maia = Tool::program(Path::new(env!("CARGO_BIN_EXE_maia"))).unwrap();
    // Nothing of whoever runs the test is read or changed, and no Maia of theirs is asked.
    for (variable, name) in [
        ("HOME", "home"),
        ("CFFIXED_USER_HOME", "home"),
        ("USERPROFILE", "home"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_RUNTIME_DIR", "run"),
    ] {
        std::fs::create_dir_all(at(name)).unwrap();
        maia = maia.env(variable, at(name));
    }
    let maia = screen.show(maia.env("MAIA_START", "1"));
    let maia = maia.without_env("DBUS_SESSION_BUS_ADDRESS");
    let mut maia = maia
        .start(Stdio::null(), Stdio::null(), Stdio::inherit())
        .unwrap();

    // It makes the folder for what it leaves when it begins to listen.
    let begun = Instant::now();
    while std::fs::read_dir(at("state")).unwrap().next().is_none() {
        assert!(maia.child.try_wait().unwrap().is_none(), "it runs");
        assert!(begun.elapsed() < PATIENCE, "it begins to listen");
        std::thread::sleep(Duration::from_millis(5));
    }
    // The window is there soon after.
    std::thread::sleep(Duration::from_millis(300));
    if !ask_to_end(&maia) {
        return;
    }
    let asked = Instant::now();
    let status = loop {
        if let Some(status) = maia.child.try_wait().unwrap() {
            break status;
        }
        assert!(asked.elapsed() < PATIENCE, "it ends");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(status.success(), "it closes the normal way: {status}");
    // One that was given no folder shows the home folder, and is how the person leaves things.
    let ours = std::fs::read_dir(at("state")).unwrap().next().unwrap();
    let session = Session::load(&ours.unwrap().path());
    let layout = session.layout.expect("the window as it was left");
    let tabs = layout.panels.iter().flat_map(|panel| &panel.tabs);
    let left: Vec<_> = tabs.map(|tab| tab.path.clone()).collect();
    assert_eq!(left, [at("home")]);
}
