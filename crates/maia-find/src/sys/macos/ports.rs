//! Ports, as `lsof` tells them. It says nothing of those that other people's programs listen on.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use maia_base::work::Cancel;

use super::lsof::{self, Open};
use super::programs;
use crate::holders::{Port, Row};
use crate::sys::others::each_port_once;

/// The ports with the programs behind them.
pub(crate) fn rows(cancel: &Cancel) -> Vec<Row> {
    let open = lsof::list(&["-iTCP", "-sTCP:LISTEN", "-iUDP"], cancel);
    let row = |open: Open| {
        let port = port(&open)?;
        (open.pid != std::process::id()).then(|| Row {
            process: programs::read(open.pid),
            hold: None,
            port: Some(port),
        })
    };
    each_port_once(open.into_iter().filter_map(row).collect())
}

/// `None` for a socket that does not listen. UDP has no listening: a server's socket is one that
/// is connected to nobody.
fn port(open: &Open) -> Option<Port> {
    let tcp = open.protocol == "TCP";
    let name = std::str::from_utf8(&open.name).ok()?;
    let (at, number) = name.rsplit_once(':')?;
    let is_server = if tcp {
        open.listens
    } else {
        open.protocol == "UDP" && !name.contains("->")
    };
    let address = match at {
        "*" if open.kind == "IPv6" => Ipv6Addr::UNSPECIFIED.into(),
        "*" => Ipv4Addr::UNSPECIFIED.into(),
        at => {
            let at = at.trim_start_matches('[').trim_end_matches(']');
            // What comes after `%` is the network it is an address on.
            let at = at.split_once('%').map_or(at, |(at, _)| at);
            at.parse::<IpAddr>().ok()?
        }
    };
    is_server.then_some(Port {
        tcp,
        address,
        number: number.parse().ok()?,
        owner: None,
    })
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, TcpStream, UdpSocket};

    use super::*;

    #[test]
    fn a_name_is_an_address_and_a_port() {
        let told = |kind: &str, protocol: &str, listens: bool, name: &str| {
            let port = port(&Open {
                kind: kind.into(),
                protocol: protocol.into(),
                listens,
                name: name.into(),
                ..Open::default()
            });
            port.map(|port| (port.text(), port.number))
        };
        let any = Some(("TCP · any address".into(), 8080));
        assert_eq!(told("IPv4", "TCP", true, "*:8080"), any);
        assert_eq!(told("IPv6", "TCP", true, "*:8080"), any);
        let own = Some(("TCP · ::1".into(), 631));
        assert_eq!(told("IPv6", "TCP", true, "[::1]:631"), own);
        assert_eq!(told("IPv4", "TCP", false, "127.0.0.1:50000"), None);
        let near = Some(("UDP · fe80::1".into(), 123));
        assert_eq!(told("IPv6", "UDP", false, "[fe80::1%lo0]:123"), near);
        let asking = "192.168.1.2:50000->192.168.1.1:53";
        assert_eq!(told("IPv4", "UDP", false, asking), None);
        assert_eq!(told("IPv4", "UDP", false, "*:*"), None);
    }

    #[test]
    fn what_listens_is_listed() {
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(tcp.local_addr().unwrap()).unwrap();
        let args = ["-iTCP", "-sTCP:LISTEN", "-iUDP"];
        let own = std::process::id();
        let open = lsof::list(&args, &Cancel::new()).into_iter();
        let ports: Vec<Port> = open
            .filter(|open| open.pid == own)
            .filter_map(|open| port(&open))
            .collect();
        let has = |tcp: bool, number: u16| {
            let mut ports = ports.iter();
            ports.any(|port| port.tcp == tcp && port.number == number)
        };
        assert!(has(true, tcp.local_addr().unwrap().port()), "{ports:?}");
        assert!(has(false, udp.local_addr().unwrap().port()), "{ports:?}");
        assert!(!has(true, client.local_addr().unwrap().port()));
    }
}
