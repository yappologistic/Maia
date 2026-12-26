use std::net::{TcpListener, TcpStream, UdpSocket};

use super::*;

#[test]
fn ports_are_listed_with_who_listens() {
    let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    let (tcp_at, udp_at) = (tcp.local_addr().unwrap(), udp.local_addr().unwrap());
    let client = TcpStream::connect(tcp_at).unwrap();
    let client_at = client.local_addr().unwrap();
    let all = listening();
    let of = |number: u16, tcp: bool| {
        all.iter()
            .find(|socket| socket.port.number == number && socket.port.tcp == tcp)
    };
    let socket = of(tcp_at.port(), true).unwrap();
    assert_eq!(
        (socket.port.address, socket.port.text()),
        (tcp_at.ip(), "TCP · 127.0.0.1".into())
    );
    assert!(of(udp_at.port(), false).is_some());
    assert_eq!(
        of(client_at.port(), true),
        None,
        "a connection does not listen"
    );
    let own = std::process::id();
    let owners = owners(std::slice::from_ref(socket), &[own], &Cancel::new());
    assert_eq!(owners.get(&socket.number), Some(&vec![own]));
    // Maia's own are not listed; the same socket is, when it is another program's.
    let numbers = |pids: &[u32]| -> Vec<u16> {
        let rows = rows_of(pids, &Cancel::new()).into_iter();
        rows.filter_map(|row| Some(row.port?.number)).collect()
    };
    assert!(!numbers(&[]).contains(&tcp_at.port()));
    assert!(numbers(&[own]).contains(&tcp_at.port()));
}

#[test]
fn the_kernels_tables_are_read() {
    let line = |text: &str, tcp: bool| {
        Socket::from_line(text, tcp).map(|it| (it.port.number, it.port.address, it.uid))
    };
    let head = "  sl  local_address  remote_address  st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode";
    assert_eq!(line(head, true), None);
    let zeros = "00000000000000000000000000000000";
    let any = format!(
        "   0: {zeros}:1F90 {zeros}:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 52345 1 0000000000000000 100 0 0 10 0"
    );
    assert_eq!(
        line(&any, true),
        Some((8080, IpAddr::from(Ipv6Addr::UNSPECIFIED), 1000))
    );
    let connected = any.replace(" 0A ", " 01 ");
    assert_eq!(line(&connected, true), None);
    if cfg!(target_endian = "little") {
        let mapped = any.replacen(zeros, "0000000000000000FFFF00000100007F", 1);
        assert_eq!(
            line(&mapped, true),
            Some((8080, IpAddr::from([127, 0, 0, 1]), 1000))
        );
    }
    let server = "  981: 00000000:14E9 00000000:0000 07 00000000:00000000 00:00000000 00000000   975        0 9921 2 0000000000000000 0";
    assert_eq!(
        line(server, false),
        Some((5353, IpAddr::from([0, 0, 0, 0]), 975))
    );
    let asking = "  982: 0100A8C0:D2A1 0101A8C0:0035 01 00000000:00000000 00:00000000 00000000  1000        0 9922 2 0000000000000000 0";
    assert_eq!(line(asking, false), None);
    // One without a peer that is closing, and one with a peer.
    assert_eq!(line(&server.replace(" 07 ", " 01 "), false), None);
    assert_eq!(line(&asking.replace(" 01 ", " 07 "), false), None);
    assert_eq!(line("1: zz:zz é", false), None);
}
