//! The whole program, from its start to its end. What only `main` puts together is seen nowhere
//! else.

#![expect(
    clippy::unwrap_used,
    reason = "a test that cannot have what it needs has to stop there"
)]

use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

use maia_base::paths;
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

    /// Where it leaves its session. The folder of ours has another name on each system.
    fn state(&self) -> PathBuf {
        let ours = paths::state_dir();
        let ours = ours.strip_prefix(paths::state_home()).unwrap();
        self.at("state").join(ours)
    }

    /// Whether its first picture is on the screen. It writes a file then.
    fn is_drawn(&self) -> bool {
        std::fs::read_dir(self.at("ready")).unwrap().count() > 0
    }

    fn comes_to_be_drawn(&self, maia: &mut Running) {
        let begun = Instant::now();
        while !self.is_drawn() {
            assert!(maia.child.try_wait().unwrap().is_none(), "it runs");
            assert!(begun.elapsed() < PATIENCE, "it draws");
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

fn tabs(layout: &Layout) -> Vec<PathBuf> {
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
    place.comes_to_be_drawn(&mut maia);
    let ours = place.state();
    if !ask_to_end(&maia) {
        return;
    }
    let status = status_of(&mut maia);
    assert!(status.success(), "it closes the normal way: {status}");
    // One that was given no folder shows the home folder, and is how the person leaves things.
    let layout = Session::load(&ours).layout.expect("the window as it was");
    assert_eq!(tabs(&layout), [place.at("home")]);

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
        let is_drawn = place.is_drawn();
        assert!(ask_to_end(&maia));
        let status = status_of(&mut maia);
        let layout = Session::load(&ours).layout.expect("the window as it was");
        let home = place.at("home");
        assert_eq!(
            tabs(&layout),
            [home.clone(), home],
            "{status} in step {step}"
        );
        if is_drawn {
            break;
        }
    }
}
