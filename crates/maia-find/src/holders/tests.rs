use std::fs::File;
use std::net::{IpAddr, Ipv6Addr, TcpListener, TcpStream, UdpSocket};
use std::process::Stdio;

use maia_base::tool::{Running, Tool};

use super::*;
use crate::testing::{Tree, until};

const SOON: Duration = Duration::from_secs(5);

/// Runs a copy of `sleep` called `name`, in `folder`, with `input` open.
fn sleeper(tree: &Tree, name: &str, folder: &str, input: Stdio) -> Option<Running> {
    let sleep = ["/usr/bin/sleep", "/bin/sleep"]
        .iter()
        .find(|path| std::path::Path::new(path).exists())?;
    let program = tree.path("bin").join(name);
    std::fs::create_dir_all(tree.path("bin")).unwrap();
    std::fs::copy(sleep, &program).unwrap();
    // While another test starts a program, that has the copy open for writing for a moment.
    let mut input = Some(input);
    let running = until(|| {
        let ready = File::options().read(true).open(&program).is_ok();
        let tool = Tool::program(&program)
            .ok()?
            .arg("30")
            .within(&tree.path(folder));
        ready
            .then(|| {
                tool.start(
                    input.take().unwrap_or(Stdio::null()),
                    Stdio::null(),
                    Stdio::null(),
                )
            })
            .and_then(Result::ok)
    });
    until(|| Process::read(running.child.id()).filter(|process| process.name == name));
    Some(running)
}

fn holds(paths: &[PathBuf], pids: &[u32]) -> Vec<(u32, How, PathBuf)> {
    holding(paths, pids)
        .into_iter()
        .map(|(process, hold)| (process.pid, hold.how, hold.below))
        .collect()
}

fn holding(paths: &[PathBuf], pids: &[u32]) -> Vec<(Process, Hold)> {
    process::holding(paths, pids, &Cancel::new())
}

#[test]
fn programs_are_found_by_how_they_hold_a_path() {
    let tree = Tree::new("holders");
    tree.file("Photos/beach.jpg", "jpeg");
    tree.file("notes.txt", "words");
    tree.file("other.txt", "else");
    tree.link(tree.path("Photos"), "to photos");
    let notes = File::open(tree.path("notes.txt")).unwrap();
    let Some(one) = sleeper(&tree, "napper with a long name", "Photos", notes.into()) else {
        return;
    };
    let one = one.child.id();
    let pids = [one, std::process::id()];
    let of = |path: &str| holds(&[tree.path(path)], &pids);
    assert_eq!(of("Photos"), [(one, How::Inside, "".into())]);
    assert_eq!(of("to photos"), of("Photos"), "a link to it");
    assert_eq!(of("notes.txt"), [(one, How::Open, "".into())]);
    assert_eq!(
        of("bin"),
        [(one, How::Runs, "napper with a long name".into())]
    );
    assert_eq!(of("other.txt"), []);
    let (process, hold) = holding(&[tree.root().to_path_buf()], &pids).remove(0);
    assert_eq!(hold.text(), "working in Photos");
    assert!(process.is_mine());
    assert_eq!(
        (process.pid, &*process.name),
        (one, "napper with a long name")
    );
    assert!(process::all().contains(&one) && !process::all().contains(&std::process::id()));
}

#[test]
fn only_the_program_asked_about_is_stopped() {
    let tree = Tree::new("holders-stop");
    let Some(mut running) = sleeper(&tree, "napper", "", Stdio::null()) else {
        return;
    };
    let process = Process::read(running.child.id()).unwrap();
    let stale = Process {
        start: process.start + 1,
        ..process.clone()
    };
    assert!(stale.stop(true, SOON), "the one asked about is gone");
    assert!(process.is_alive(), "and the one with its number is let be");
    assert!(process.stop(false, SOON));
    assert!(!process.is_alive());
    running.child.wait().unwrap();
    assert!(process.stop(false, SOON));
    let own = Process::read(std::process::id()).unwrap();
    assert!(!own.stop(false, SOON));
}

#[test]
fn a_program_that_stays_is_made_to_end() {
    let tree = Tree::new("holders-stubborn");
    // Tells that it is ready with a file, and does not end when asked.
    let program = tree.program(
        "stay",
        "trap '' TERM; cd busy; touch ready; read line < ../pipe",
    );
    let pipe = tree.path("pipe");
    let mode = rustix::fs::Mode::from_raw_mode(0o600);
    rustix::fs::mknodat(rustix::fs::CWD, &pipe, rustix::fs::FileType::Fifo, mode, 0).unwrap();
    tree.folder("busy");
    let running = until(|| {
        let tool = Tool::program(&program).unwrap().within(tree.root());
        tool.start(Stdio::null(), Stdio::null(), Stdio::null()).ok()
    });
    until(|| tree.path("busy/ready").exists().then_some(()));
    let mut holders = Holders::start(What::Paths(vec![tree.path("busy")]), Wake::none());
    assert_eq!(holders.title(), "What's using “busy”");
    assert_eq!(holders.empty_note(), "Looking…");
    until(|| holders.poll().then_some(()));
    assert_eq!(holders.count(), 1);
    let process = holders.row(0).unwrap().process.clone().unwrap();
    assert_eq!(process.pid, running.child.id());
    holders.stop(&process, false);
    assert!(holders.is_stopping(&process));
    let outlasted = until(|| {
        holders.poll();
        holders.take_outlasted()
    });
    assert_eq!(outlasted, process);
    assert!(holders.is_stubborn(&process) && process.is_alive());
    assert!(holders.said().unwrap().ends_with("is still running"));
    holders.stop(&process, true);
    until(|| {
        holders.poll();
        (holders.said()?.starts_with("Stopped") && holders.count() == 0).then_some(())
    });
    assert!(!process.is_alive());
}

#[test]
fn ports_are_listed_with_who_listens() {
    let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    let (tcp_at, udp_at) = (tcp.local_addr().unwrap(), udp.local_addr().unwrap());
    let client = TcpStream::connect(tcp_at).unwrap();
    let client_at = client.local_addr().unwrap();
    let all = ports::listening();
    let of = |number: u16, tcp: bool| {
        all.iter()
            .find(|port| port.number == number && port.tcp == tcp)
    };
    let port = of(tcp_at.port(), true).unwrap();
    assert_eq!(
        (port.address, port.text()),
        (tcp_at.ip(), "TCP · 127.0.0.1".into())
    );
    assert!(of(udp_at.port(), false).is_some());
    assert_eq!(
        of(client_at.port(), true),
        None,
        "a connection does not listen"
    );
    let own = std::process::id();
    let owners = ports::owners(std::slice::from_ref(port), &[own], &Cancel::new());
    assert_eq!(owners.get(&port.socket), Some(&vec![own]));
    // Maia's own are not listed; the same socket is, when it is another program's.
    let numbers = |pids: &[u32]| -> Vec<u16> {
        let rows = ports::rows(pids, &Cancel::new()).into_iter();
        rows.filter_map(|row| Some(row.port?.number)).collect()
    };
    assert!(!numbers(&[]).contains(&tcp_at.port()));
    assert!(numbers(&[own]).contains(&tcp_at.port()));
}

#[test]
fn the_kernels_tables_are_read() {
    let line = |text: &str, tcp: bool| {
        Port::from_line(text, tcp).map(|port| (port.number, port.address, port.uid))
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

#[test]
fn rows_are_found_by_port_and_by_name() {
    let mut holders = Holders::start(What::Ports, Wake::none());
    until(|| holders.poll().then_some(()));
    let row = |number: u16, name: &str| Row {
        process: Some(Process {
            pid: 1,
            start: 1,
            name: name.into(),
            uid: 0,
        }),
        hold: None,
        port: Some(Port {
            tcp: true,
            address: [0, 0, 0, 0].into(),
            number,
            uid: 0,
            socket: 1,
        }),
    };
    holders.rows = vec![row(8080, "Web"), row(80, "nginx"), row(180, "web-old")];
    let mut found = |query: &str| -> Vec<u16> {
        holders.ask(query);
        (0..holders.count())
            .filter_map(|at| Some(holders.row(at)?.port.as_ref()?.number))
            .collect()
    };
    assert_eq!(found("80"), [8080, 80]);
    assert_eq!(found(" WEB"), [8080, 180]);
    assert_eq!(found("").len(), 3);
}
