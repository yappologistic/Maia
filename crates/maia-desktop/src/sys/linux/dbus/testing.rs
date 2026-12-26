//! A message bus of a test's own.

use std::path::Path;
use std::process::Stdio;

use maia_base::tool::{Running, Tools};

use super::Bus;
use super::message::{Message, Parsed};
use crate::testing::{put, until};

/// A private bus. It ends with the test.
pub(crate) struct PrivateBus {
    pub(crate) address: String,
    _daemon: Running,
}

impl PrivateBus {
    /// `None` where `dbus-daemon` is not installed.
    pub(crate) fn start(folder: &Path) -> Option<Self> {
        let daemon = maia_testkit::found("dbus-daemon", Tools::system().tool("dbus-daemon").ok())?;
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
