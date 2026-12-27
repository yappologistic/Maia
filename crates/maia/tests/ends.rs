//! The whole program, from its start to its end. What only `main` puts together is seen nowhere
//! else.

#![expect(
    clippy::unwrap_used,
    reason = "a test that cannot have what it needs has to stop there"
)]

use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

use maia_base::tool::{Running, Tool};
use maia_config::session::{Layout, Session};
use maia_testkit::{Screen, TempFolder, ask_to_end};

/// How long a slow computer may take for a step.
const PATIENCE: Duration = Duration::from_secs(60);
/// Between two moments at which it is ended.
const STEP: Duration = Duration::from_millis(50);

/// A Maia with a home and all other folders of its own.
struct Maia {
    folder: TempFolder,
    screen: Screen,
}

impl Maia {
    /// `None` where there is no screen for it.
    fn new() -> Option<Self> {
        let screen = Screen::open()?;
        let folder = TempFolder::new();
        for name in ["home", "config", "data", "state", "cache", "run", "ready"] {
            std::fs::create_dir(folder.path().join(name)).unwrap();
        }
        Some(Self { folder, screen })
    }

    fn at(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// Opens its window. Nothing of whoever runs the test is read or changed, and no Maia of
    /// theirs is asked.
    fn start(&self) -> Running {
        let mut maia = Tool::program(Path::new(env!("CARGO_BIN_EXE_maia"))).unwrap();
        for (variable, name) in [
            ("HOME", "home"),
            ("CFFIXED_USER_HOME", "home"),
            ("USERPROFILE", "home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_RUNTIME_DIR", "run"),
            ("RUNE_READY_DIR", "ready"),
        ] {
            maia = maia.env(variable, self.at(name));
        }
        let maia = self.screen.show(maia.env("MAIA_START", "1"));
        let maia = maia.without_env("DBUS_SESSION_BUS_ADDRESS");
        maia.start(Stdio::null(), Stdio::null(), Stdio::inherit())
            .unwrap()
    }

    /// Waits until something is in the folder `name`, and says what.
    fn comes_to(&self, name: &str, maia: &mut Running) -> PathBuf {
        let begun = Instant::now();
        loop {
            if let Some(found) = std::fs::read_dir(self.at(name)).unwrap().next() {
                return found.unwrap().path();
            }
            assert!(maia.child.try_wait().unwrap().is_none(), "it runs");
            assert!(begun.elapsed() < PATIENCE, "something is in {name}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn status_of(maia: &mut Running) -> ExitStatus {
    let asked = Instant::now();
    loop {
        if let Some(status) = maia.child.try_wait().unwrap() {
            return status;
        }
        assert!(asked.elapsed() < PATIENCE, "it ends");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn paths(layout: &Layout) -> Vec<PathBuf> {
    let tabs = layout.panels.iter().flat_map(|panel| &panel.tabs);
    tabs.map(|tab| tab.path.clone()).collect()
}

/// A logout, a shutdown and `kill` send a signal, which ends a program on the spot that does not
/// listen.
#[test]
fn a_signal_closes_the_window_and_the_session_is_kept() {
    let Some(place) = Maia::new() else {
        return;
    };
    let mut maia = place.start();
    // It writes there once the first picture is on the screen.
    place.comes_to("ready", &mut maia);
    let ours = place.comes_to("state", &mut maia);
    if !ask_to_end(&maia) {
        return;
    }
    let status = status_of(&mut maia);
    assert!(status.success(), "it closes the normal way: {status}");
    // One that was given no folder shows the home folder, and is how the person leaves things.
    let layout = Session::load(&ours).layout.expect("the window as it was");
    assert_eq!(paths(&layout), [place.at("home")]);

    // Whenever the next ones are ended, before there is a window too, what the last one left is
    // still there.
    let mut left = layout;
    let more = left.panels[0].tabs[0].clone();
    left.panels[0].tabs.push(more);
    let session = Session {
        layout: Some(left),
        ..Session::default()
    };
    session.save(&ours).unwrap();
    for step in 0.. {
        std::fs::remove_dir_all(place.at("ready")).unwrap();
        std::fs::create_dir(place.at("ready")).unwrap();
        let mut maia = place.start();
        std::thread::sleep(step * STEP);
        let is_drawn = std::fs::read_dir(place.at("ready")).unwrap().count() > 0;
        assert!(ask_to_end(&maia));
        let status = status_of(&mut maia);
        let layout = Session::load(&ours).layout.expect("the window as it was");
        let home = place.at("home");
        assert_eq!(
            paths(&layout),
            [home.clone(), home],
            "{status} in step {step}"
        );
        if is_drawn {
            break;
        }
    }
}
