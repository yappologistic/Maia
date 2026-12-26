use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;

use maia_base::files;
use maia_base::work::Cancel;
use rustix::process::getuid;

use super::process::Process;
use super::{Row, once};
use crate::parallel;

/// A table of the kernel is read this far: some hundred thousand sockets.
const LONGEST: u64 = 16 << 20;

/// A port that something listens on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    /// TCP, not UDP.
    pub tcp: bool,
    /// The address it listens at; the unspecified one is every address.
    pub address: IpAddr,
    /// Its number.
    pub number: u16,
    /// Whose program listens.
    pub uid: u32,
    /// The kernel's number for the socket.
    pub(super) socket: u64,
}

impl Port {
    /// A port that is told and was not read from the kernel, whose program is known by itself.
    pub fn told(tcp: bool, address: IpAddr, number: u16, uid: u32) -> Self {
        Self {
            tcp,
            address,
            number,
            uid,
            socket: 0,
        }
    }
}

impl Port {
    /// "TCP · 127.0.0.1", "UDP · any address".
    pub fn text(&self) -> String {
        let kind = if self.tcp { "TCP" } else { "UDP" };
        if self.address.is_unspecified() {
            format!("{kind} · any address")
        } else {
            format!("{kind} · {}", self.address)
        }
    }

    /// Reads a line of a table; `None` for a socket that does not listen. UDP has no listening:
    /// a server's socket is one that is connected to nobody.
    pub(super) fn from_line(line: &str, tcp: bool) -> Option<Self> {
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
            tcp,
            address: address(at)?,
            number: u16::from_str_radix(number, 16).ok()?,
            uid,
            socket,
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

/// Every port listened on, by number.
pub(super) fn listening() -> Vec<Port> {
    let mut ports = Vec::new();
    for (table, tcp) in [
        ("tcp", true),
        ("tcp6", true),
        ("udp", false),
        ("udp6", false),
    ] {
        let table = Path::new("/proc/self/net").join(table);
        let text = files::read_start(&table, LONGEST).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        ports.extend(text.lines().filter_map(|line| Port::from_line(line, tcp)));
    }
    ports.sort_by_key(|port| (port.number, !port.tcp, port.address.is_ipv6()));
    ports
}

/// Which of `pids` have each socket.
pub(super) fn owners(ports: &[Port], pids: &[u32], cancel: &Cancel) -> HashMap<u64, Vec<u32>> {
    let wanted: HashSet<u64> = ports.iter().map(|port| port.socket).collect();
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
pub(super) fn rows(pids: &[u32], cancel: &Cancel) -> Vec<Row> {
    let ports = listening();
    let owners = owners(&ports, pids, cancel);
    let known: HashMap<u32, Process> = once(owners.values().flatten().copied())
        .into_iter()
        .filter_map(|pid| Some((pid, Process::read(pid)?)))
        .collect();
    let row = |port: Port| {
        // The workers of a server share its socket; the first of them started the others.
        let process = owners
            .get(&port.socket)
            .into_iter()
            .flatten()
            .filter_map(|pid| known.get(pid))
            .min_by_key(|process| process.start);
        // All of the person's own can be read, so a socket of theirs without one is Maia's.
        let own = process.is_none() && port.uid == getuid().as_raw();
        (!own).then(|| Row {
            process: process.cloned(),
            hold: None,
            port: Some(port),
        })
    };
    ports.into_iter().filter_map(row).collect()
}
