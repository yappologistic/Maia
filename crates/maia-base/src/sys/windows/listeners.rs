//! What listens on the network, by the tables of the system.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, TCP_TABLE_OWNER_PID_LISTENER, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

/// A port with the program behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listener {
    /// TCP, not UDP.
    pub tcp: bool,
    /// The address it listens at; the unspecified one is every address.
    pub address: IpAddr,
    /// The number of the port.
    pub port: u16,
    /// That of the program.
    pub pid: u32,
}

/// All of them. UDP has no listening, so each of its sockets counts.
pub fn listeners() -> Vec<Listener> {
    // How many words a line has, and in which the address, the port and the program are: the
    // tables are all made of words of 32 bits.
    [
        (true, false, [6, 1, 2, 5]),
        (true, true, [14, 0, 5, 13]),
        (false, false, [3, 0, 1, 2]),
        (false, true, [7, 0, 5, 6]),
    ]
    .into_iter()
    .flat_map(|(tcp, six, [width, address, port, pid])| {
        let table = table(tcp, six);
        let count = table.first().map_or(0, |&count| count as usize);
        let rows = table.get(1..).unwrap_or_default().chunks_exact(width);
        let row = move |row: &[u32]| {
            Some(Listener {
                tcp,
                address: if six {
                    let words: &[u32; 4] = row.get(address..address + 4)?.try_into().ok()?;
                    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_ne_bytes()).collect();
                    Ipv6Addr::from(<[u8; 16]>::try_from(bytes).ok()?).into()
                } else {
                    Ipv4Addr::from(row.get(address)?.to_ne_bytes()).into()
                },
                // The first two bytes, the high one first.
                port: u16::from_be(*row.get(port)? as u16),
                pid: *row.get(pid)?,
            })
        };
        rows.take(count).filter_map(row).collect::<Vec<_>>()
    })
    .collect()
}

/// A table as the system writes it: how many lines, then the lines.
fn table(tcp: bool, six: bool) -> Vec<u32> {
    let family = if six { AF_INET6 } else { AF_INET };
    let family = u32::from(family.0);
    let mut room = vec![0_u32; 1024];
    // It may grow between two calls.
    for _ in 0..8 {
        let mut length = u32::try_from(size_of_val(&*room)).unwrap_or(u32::MAX);
        let to = Some(room.as_mut_ptr().cast());
        // SAFETY: the table is written into `room`, whose length in bytes is what is given.
        let answer = unsafe {
            if tcp {
                let kind = TCP_TABLE_OWNER_PID_LISTENER;
                GetExtendedTcpTable(to, &raw mut length, false, family, kind, 0)
            } else {
                GetExtendedUdpTable(to, &raw mut length, false, family, UDP_TABLE_OWNER_PID, 0)
            }
        };
        if answer == NO_ERROR.0 {
            return room;
        }
        if answer != ERROR_INSUFFICIENT_BUFFER.0 {
            break;
        }
        room.resize(length as usize / 4 + 64, 0);
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, TcpStream, UdpSocket};

    use super::*;

    #[test]
    fn what_listens_is_listed() {
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let six = TcpListener::bind("[::1]:0");
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(tcp.local_addr().unwrap()).unwrap();
        let all = listeners();
        let has = |tcp: bool, at: std::net::SocketAddr| {
            all.contains(&Listener {
                tcp,
                address: at.ip(),
                port: at.port(),
                pid: std::process::id(),
            })
        };
        assert!(has(true, tcp.local_addr().unwrap()));
        assert!(six.is_err() || has(true, six.unwrap().local_addr().unwrap()));
        assert!(has(false, udp.local_addr().unwrap()));
        assert!(!has(true, client.local_addr().unwrap()), "a connection");
    }
}
