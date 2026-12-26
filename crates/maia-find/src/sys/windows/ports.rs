//! Ports, by the tables of the system, which name the programs too.

use maia_base::own::listeners::{Listener, listeners};
use maia_base::work::Cancel;

use super::programs::Running;
use crate::holders::{Port, Row};
use crate::sys::others::each_port_once;

/// The ports with the programs behind them.
pub(crate) fn rows(_: &Cancel) -> Vec<Row> {
    let running = Running::now();
    let row = |it: Listener| Row {
        process: running.get(it.pid),
        hold: None,
        port: Some(Port {
            tcp: it.tcp,
            address: it.address,
            number: it.port,
            owner: None,
        }),
    };
    let own = std::process::id();
    let others = listeners().into_iter().filter(|it| it.pid != own);
    each_port_once(others.map(row).collect())
}
