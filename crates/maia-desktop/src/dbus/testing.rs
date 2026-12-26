//! A message bus of a test's own, and helpers for tests of what speaks on it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Once;
use std::time::{Duration, Instant};

use maia_base::tool::{Running, Tools};

use super::Bus;
use super::message::{Message, Parsed};

/// An empty folder of a test's own.
pub(crate) fn folder(name: &str) -> PathBuf {
    static SWEPT: Once = Once::new();
    let all = std::env::temp_dir().join("maia-desktop-tests");
    // What earlier runs left goes when the next one begins.
    SWEPT.call_once(|| {
        for run in fs::read_dir(&all).into_iter().flatten().flatten() {
            if !Path::new("/proc").join(run.file_name()).exists() {
                let _ = fs::remove_dir_all(run.path());
            }
        }
    });
    let path = all.join(std::process::id().to_string()).join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

/// Writes `text` to `path`, making its folders.
pub(crate) fn put(path: &Path, text: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Waits until `done`, for a few seconds at most.
pub(crate) fn until(what: &str, mut done: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(begun.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A program in `folder` that writes its arguments to `calls` there, then runs `body`, in which
/// `$D` is the folder.
pub(crate) fn stand_in(folder: &Path, name: &str, body: &str) {
    let path = folder.join(name);
    let script = format!(
        "#!/bin/sh\nD=\"${{0%/*}}\"\n{{ printf %s {name}; for a; do printf ' %s' \"$a\"; done; echo; }} >> \"$D/calls\"\n{body}\n"
    );
    // A file that we wrote ourselves is refused as "busy" while the child of another test, just
    // born, still has it open. One that a program wrote is not.
    let text = folder.join(format!("{name}.text"));
    put(&text, script);
    let install = Tools::system().tool("install").unwrap().args(["-m", "755"]);
    assert!(install.arg(&text).arg(&path).run().unwrap().ok());
    fs::remove_file(text).unwrap();
}

/// The calls the stand-ins in `folder` got since this was last asked, a line each. The file
/// stays, for a stand-in may be writing to it right now.
pub(crate) fn calls(folder: &Path) -> Vec<String> {
    let said = fs::read_to_string(folder.join("calls")).unwrap_or_default();
    let place = folder.join("calls.seen");
    let seen = fs::read_to_string(&place).map_or(0, |seen| seen.parse().unwrap());
    let end = said.rfind('\n').map_or(0, |end| end + 1);
    fs::write(place, end.to_string()).unwrap();
    let new = said.get(seen..end).unwrap_or_default();
    new.lines().map(str::to_owned).collect()
}

/// A private bus. It ends with the test.
pub(crate) struct PrivateBus {
    pub(crate) address: String,
    _daemon: Running,
}

impl PrivateBus {
    /// `None` where `dbus-daemon` is not installed.
    pub(crate) fn start(folder: &Path) -> Option<Self> {
        let daemon = Tools::system().tool("dbus-daemon").ok()?;
        let address = format!("unix:path={}", folder.join("bus").display());
        let config = folder.join("bus.conf");
        let text = format!(
            "<busconfig><type>session</type><listen>{address}</listen><auth>EXTERNAL</auth>\
             <policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/>\
             <allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>"
        );
        put(&config, text);
        let mut option = std::ffi::OsString::from("--config-file=");
        option.push(&config);
        let daemon = daemon
            .arg(option)
            .arg("--nofork")
            .start(Stdio::null(), Stdio::null(), Stdio::null())
            .unwrap();
        until("the bus answers", || Bus::connect(&address).is_ok());
        Some(Self {
            address,
            _daemon: daemon,
        })
    }

    pub(crate) fn connect(&self) -> Bus {
        Bus::connect(&self.address).unwrap()
    }
}

/// The message that `bytes` are.
pub(crate) fn message(bytes: &[u8]) -> Message {
    match Message::parse(bytes) {
        Parsed::Whole(message, length) if length == bytes.len() => *message,
        _ => panic!("no message"),
    }
}
