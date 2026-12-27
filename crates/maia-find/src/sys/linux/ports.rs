//! Ports, by the kernel's tables of sockets and by which programs have them.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;

use maia_base::work::Cancel;
use maia_base::{files, people};
use rustix::process::getuid;

use super::programs;
use crate::holders::{Port, Process, Row};
use crate::parallel;

/// A table of the kernel is read this far: some hundred thousand sockets.
const LONGEST: u64 = 16 << 20;

/// A socket that listens.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Socket {
    /// The kernel's number for it.
    number: u64,
    /// Whose program listens.
    uid: u32,
    port: Port,
}

impl Socket {
    /// Reads a line of a table; `None` for a socket that does not listen. UDP has no listening:
    /// a server's socket is one that is connected to nobody.
    fn from_line(line: &str, tcp: bool) -> Option<Self> {
        let mut fields = line.split_whitespace().skip(1);
        let (local, remote, state) = (fields.next()?, fields.next()?, fields.next()?);
        let uid = fields.nth(3)?.parse().ok()?;
        let socket = fields.nth(1)?.parse().ok()?;
        let listens = if tcp {
            state == "0A"
        } else {
            state == "07" && remote.ends_with(":0000")
        };
        let (at, number) = local.split_once(':')?;
        (listens && socket != 0).then_some(Self {
            number: socket,
            uid,
            port: Port {
                tcp,
                address: address(at)?,
                number: u16::from_str_radix(number, 16).ok()?,
                owner: Some(people::name(people::users(), uid)),
            },
        })
    }
}

/// An address as the tables write it: words of 32 bits, each as the machine holds it.
fn address(hex: &str) -> Option<IpAddr> {
    let word = |at: usize| {
        let word = hex.get(at * 8..at * 8 + 8)?;
        u32::from_str_radix(word, 16).ok().map(u32::to_ne_bytes)
    };
    match hex.len() {
        8 => Some(Ipv4Addr::from(word(0)?).into()),
        32 => {
            let words = [word(0)?, word(1)?, word(2)?, word(3)?];
            let bytes: [u8; 16] = words.concat().try_into().ok()?;
            Some(Ipv6Addr::from(bytes).to_canonical())
        }
        _ => None,
    }
}

/// Every socket that listens, by the number of its port.
fn listening() -> Vec<Socket> {
    let mut sockets = Vec::new();
    for (table, tcp) in [
        ("tcp", true),
        ("tcp6", true),
        ("udp", false),
        ("udp6", false),
    ] {
        let table = Path::new("/proc/self/net").join(table);
        let text = files::read_start(&table, LONGEST).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        sockets.extend(text.lines().filter_map(|line| Socket::from_line(line, tcp)));
    }
    sockets.sort_by_key(|Socket { port, .. }| (port.number, !port.tcp, port.address.is_ipv6()));
    sockets
}

/// Which of `pids` have each socket.
fn owners(listening: &[Socket], pids: &[u32], cancel: &Cancel) -> HashMap<u64, Vec<u32>> {
    let wanted: HashSet<u64> = listening.iter().map(|socket| socket.number).collect();
    let sockets = |(): &mut (), at: usize| {
        let pid = *pids.get(at)?;
        let open = std::fs::read_dir(format!("/proc/{pid}/fd")).ok()?;
        let socket = |open: std::fs::DirEntry| {
            let to = std::fs::read_link(open.path()).ok()?;
            let number = to.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?;
            number.parse().ok().filter(|socket| wanted.contains(socket))
        };
        let sockets: Vec<u64> = open.flatten().filter_map(socket).collect();
        Some((pid, sockets))
    };
    let mut owners: HashMap<u64, Vec<u32>> = HashMap::new();
    for (pid, sockets) in parallel::map(pids.len(), 4, cancel, sockets)
        .into_iter()
        .flatten()
        .flatten()
    {
        for socket in sockets {
            owners.entry(socket).or_default().push(pid);
        }
    }
    owners
}

/// The ports with the programs behind them.
pub(crate) fn rows(cancel: &Cancel) -> Vec<Row> {
    rows_of(&programs::all(), cancel)
}

/// The same, where only `pids` are looked at.
fn rows_of(pids: &[u32], cancel: &Cancel) -> Vec<Row> {
    let sockets = listening();
    let owners = owners(&sockets, pids, cancel);
    let pids: HashSet<u32> = owners.values().flatten().copied().collect();
    let known: HashMap<u32, Process> = pids
        .into_iter()
        .filter_map(|pid| Some((pid, Process::read(pid)?)))
        .collect();
    let row = |socket: Socket| {
        // The workers of a server share its socket; the first of them started the others.
        let process = owners
            .get(&socket.number)
            .into_iter()
            .flatten()
            .filter_map(|pid| known.get(pid))
            .min_by_key(|process| process.start);
        // All of the person's own can be read, so a socket of theirs without one is Maia's.
        let own = process.is_none() && socket.uid == getuid().as_raw();
        (!own).then(|| Row {
            process: process.cloned(),
            hold: None,
            port: Some(socket.port),
        })
    };
    sockets.into_iter().filter_map(row).collect()
}

#[cfg(test)]
mod tests;
