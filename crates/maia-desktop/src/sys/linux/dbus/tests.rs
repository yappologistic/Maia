use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use maia_base::work::start;

use super::bus::{Bus, Failure, Ownership, session_address};
use super::message::{Kind, Message, Parsed};
use super::object::Answer;
use super::testing::PrivateBus;
use super::value::Value;
use crate::testing::{folder, put};

fn parse(bytes: &[u8]) -> Option<Message> {
    match Message::parse(bytes) {
        Parsed::Whole(message, length) if length == bytes.len() => Some(*message),
        _ => None,
    }
}

fn every_kind() -> Vec<Value> {
    vec![
        Value::Byte(7),
        Value::Bool(true),
        Value::Int16(-2),
        Value::Uint16(65000),
        Value::Int32(-70000),
        Value::Uint32(4_000_000_000),
        Value::Int64(i64::MIN),
        Value::Uint64(u64::MAX),
        Value::Double(0.25),
        Value::text("naïve 日本"),
        Value::ObjectPath("/a/b".into()),
        Value::Signature("a{sv}".into()),
        Value::Bytes(b"/tmp/\xff\0".to_vec()),
        Value::Array("(ss)".into(), vec![]),
        Value::Byte(1),
        Value::options([
            ("one", Value::Uint64(1)),
            ("two", Value::texts(["x", "yy", ""])),
        ]),
        Value::Struct(vec![Value::Byte(3), Value::Double(1.0)]),
        Value::variant(Value::variant(Value::Uint32(5))),
    ]
}

#[test]
fn every_value_comes_back_as_it_was_sent() {
    let sent = Message::call(":1.5", "/org/x", "org.x.Y", "Do").with(&every_kind());
    let got = parse(&sent.bytes(9).unwrap()).unwrap();
    assert_eq!(
        (got.serial, got.path.as_str(), got.member.as_str()),
        (9, "/org/x", "Do")
    );
    assert_eq!(
        (got.interface.as_str(), got.destination.as_str()),
        ("org.x.Y", ":1.5")
    );
    assert_eq!(got.signature, "ybnqiuxtdsogaya(ss)ya{sv}(yd)v");
    assert_eq!(got.values().unwrap(), every_kind());
    let answer = parse(&Message::answer(&got).bytes(2).unwrap()).unwrap();
    assert_eq!((answer.kind, answer.reply_to), (Kind::Return, Some(9)));
}

#[test]
fn what_no_message_can_hold_is_not_sent() {
    let call = |value| {
        Message::call("a.b", "/", "a.b", "C")
            .with(&[value])
            .bytes(1)
    };
    assert!(call(Value::text("a\0b")).is_none());
    assert!(call(Value::Struct(vec![])).is_none());
    assert!(call(Value::Array("s".into(), vec![Value::Byte(1)])).is_none());
    assert!(call(Value::Bytes(vec![0; 9 << 20])).is_none());
    assert!(call(Value::text("ab")).is_some());
}

#[test]
fn a_message_in_the_other_byte_order_is_understood() {
    // A big-endian signal: path "/a", interface "b.c", member "D", body u32 5.
    let mut bytes = vec![b'B', 4, 0, 1, 0, 0, 0, 4, 0, 0, 0, 3];
    let mut fields = Vec::new();
    for (code, kind, text) in [(1, b'o', "/a"), (2, b's', "b.c"), (3, b's', "D")] {
        fields.resize(usize::next_multiple_of(fields.len(), 8), 0);
        fields.extend([code, 1, kind, 0]);
        fields.extend((text.len() as u32).to_be_bytes());
        fields.extend(text.bytes());
        fields.push(0);
    }
    fields.resize(fields.len().next_multiple_of(8), 0);
    fields.extend([8, 1, b'g', 0, 1, b'u', 0]);
    bytes.extend((fields.len() as u32).to_be_bytes());
    bytes.extend(fields);
    bytes.resize(bytes.len().next_multiple_of(8), 0);
    bytes.extend(5_u32.to_be_bytes());
    let got = parse(&bytes).unwrap();
    assert_eq!((got.path.as_str(), got.member.as_str()), ("/a", "D"));
    assert_eq!(got.values().unwrap(), [Value::Uint32(5)]);
}

/// The body of a message whose signature and bytes are given.
fn read(signature: &str, body: &[u8]) -> Option<Vec<Value>> {
    super::value::Reader::new(body, 0, false).all(signature)
}

#[test]
fn malformed_values_are_refused() {
    assert_eq!(read("u", &[1, 0, 0, 0]).unwrap(), [Value::Uint32(1)]);
    let bad: [(&str, &[u8]); 16] = [
        ("u", &[1, 0, 0]),
        ("u", &[1, 0, 0, 0, 0]),
        ("b", &[2, 0, 0, 0]),
        ("yu", &[1, 1, 0, 0, 1, 0, 0, 0]),
        ("s", &[1, 0, 0, 0, b'a', b'b']),
        ("s", &[1, 0, 0, 0, 0xff, 0]),
        ("s", &[2, 0, 0, 0, b'a', 0, 0]),
        ("s", &[0xff, 0xff, 0xff, 0xff, 0]),
        ("au", &[3, 0, 0, 0, 1, 0, 0]),
        ("au", &[3, 0, 0, 0, 1, 0, 0, 0]),
        ("ay", &[0xff, 0xff, 0xff, 0xff]),
        ("v", &[2, b'y', b'y', 0, 1, 1]),
        ("v", &[1, b'(', 0]),
        ("()", &[]),
        ("{sv}", &[0; 16]),
        ("z", &[0]),
    ];
    for (signature, body) in bad {
        assert_eq!(read(signature, body), None, "{signature} {body:?}");
    }
    assert_eq!(read("a{vs}", &[0; 8]), None, "a key is a plain value");
}

#[test]
fn nesting_and_number_have_an_end() {
    let deep = |n: usize| [1, b'v', 0].repeat(n).into_iter().chain([1, b'y', 0, 1]);
    assert!(read("v", &deep(20).collect::<Vec<_>>()).is_some());
    assert!(read("v", &deep(300).collect::<Vec<_>>()).is_none());
    assert!(read(&"a".repeat(200), &[0; 4]).is_none());
    // Two million empty signatures fit the length of a message, not the memory they would take.
    let many = 2_u32 << 20;
    let mut body = many.to_le_bytes().to_vec();
    body.resize(4 + many as usize, 0);
    assert!(read("ag", &body).is_none());
}

#[test]
fn no_bytes_make_the_reader_fall_over() {
    let whole = Message::call(":1.5", "/org/x", "org.x.Y", "Do")
        .with(&every_kind())
        .bytes(9)
        .unwrap();
    for end in 0..whole.len() {
        assert!(matches!(
            Message::parse(whole.get(..end).unwrap()),
            Parsed::Partly
        ));
    }
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize
    };
    for _ in 0..40_000 {
        let mut bytes = whole.clone();
        for _ in 0..=random() % 6 {
            let at = random() % bytes.len();
            bytes[at] = [0, 1, 0xff, random() as u8][random() % 4];
        }
        if let Parsed::Whole(message, length) = Message::parse(&bytes) {
            assert!(length <= bytes.len());
            let _ = message.values();
        }
    }
}

#[test]
fn the_call_that_comes_before_the_answer_is_kept() {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    let early = Message::call(":1.1", "/x", "a.b", "Early").with(&[Value::text("now")]);
    let hello = parse(&Message::call("", "/", "", "x").bytes(1).unwrap()).unwrap();
    theirs.write_all(&early.bytes(70).unwrap()).unwrap();
    theirs
        .write_all(
            &Message::answer(&hello)
                .with(&[Value::Uint32(1)])
                .bytes(71)
                .unwrap(),
        )
        .unwrap();
    let mut bus = Bus::over(ours).unwrap();
    assert!(bus.own("a.b", Ownership::Kept));
    let kept = bus.receive(Some(Duration::ZERO)).unwrap().unwrap();
    assert_eq!((kept.member.as_str(), kept.serial), ("Early", 70));
    assert!(
        bus.receive(Some(Duration::from_millis(5)))
            .unwrap()
            .is_none()
    );
    drop(theirs);
    assert!(bus.receive(None).is_err(), "over is over");
}

#[test]
fn half_a_message_is_waited_for_and_not_lost() {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    let mut bus = Bus::over(ours).unwrap();
    let whole = Message::signal("/x", "a.b", "Tick").bytes(1).unwrap();
    let (first, second) = whole.split_at(20);
    theirs.write_all(first).unwrap();
    assert!(
        bus.receive(Some(Duration::from_millis(20)))
            .unwrap()
            .is_none()
    );
    theirs.write_all(second).unwrap();
    let got = bus.receive(Some(Duration::from_secs(5))).unwrap().unwrap();
    assert_eq!(got.member, "Tick");
}

#[test]
fn a_bus_that_says_nothing_is_given_up() {
    let at = folder("silent-bus");
    let listener = std::os::unix::net::UnixListener::bind(at.join("bus")).unwrap();
    let hold = start("silent", move || {
        let mut held = Vec::new();
        for stream in listener.incoming().take(1) {
            let mut stream = stream.unwrap();
            let _ = stream.read(&mut [0; 64]);
            // Any answer but the one that lets us in.
            stream.write_all(b"REJECTED EXTERNAL\r\n").unwrap();
            held.push(stream);
        }
    });
    let refused = Bus::connect(&format!("unix:path={}/bus", at.display())).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(Bus::connect("unix:path=/nowhere/at/all").is_err());
    assert!(Bus::connect("tcp:host=localhost,port=1").is_err());
    assert!(Bus::connect("").is_err());
    hold.unwrap().join().unwrap();
}

#[test]
fn the_bus_in_the_runtime_folder_is_found_without_its_variable() {
    let at = folder("runtime bus");
    assert_eq!(session_address(None, Some(&at)), None);
    put(&at.join("bus"), "");
    let found = session_address(None, Some(&at)).unwrap();
    assert!(found.starts_with("unix:path=%2F") && found.ends_with("runtime%20bus%2Fbus"));
    assert_eq!(
        session_address(Some("unix:path=/b"), Some(&at)).unwrap(),
        "unix:path=/b"
    );
}

#[test]
fn a_real_bus_gives_names_and_errors() {
    let at = folder("real-bus");
    let Some(private) = PrivateBus::start(&at) else {
        return;
    };
    let mut first =
        Bus::connect(&format!("tcp:host=x;unix:path=/none;{}", private.address)).unwrap();
    let mut second = private.connect();
    assert!(first.own("a.test", Ownership::UntilWanted));
    assert!(second.has_owner("a.test") && !second.has_owner("b.test"));
    assert!(second.own("a.test", Ownership::Kept), "let go when wanted");
    assert!(!first.own("a.test", Ownership::Kept), "and then kept");
    let lost = first
        .receive(Some(Duration::from_secs(5)))
        .unwrap()
        .unwrap();
    assert_eq!(lost.kind, Kind::Signal);
    let refused = first
        .ask(("no.such.name", "/", "a.b"), "C", &[])
        .unwrap_err();
    assert!(matches!(refused, Failure::Refused { name, .. } if name.ends_with("ServiceUnknown")));
    let silent = Message::call("a.test", "/", "a.b", "C");
    let late = first.call(&silent, Duration::from_millis(30)).unwrap_err();
    assert!(matches!(late, Failure::Lost(error) if error.kind() == std::io::ErrorKind::TimedOut));
}

#[test]
fn a_caller_that_wants_no_answer_gets_none() {
    let mut bytes = Message::call("a.b", "/a", "a.b", "Do").bytes(1).unwrap();
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    theirs.set_nonblocking(true).unwrap();
    let bus = Bus::over(ours).unwrap();
    let mut answer = || {
        let call = parse(&bytes).unwrap();
        Answer::Values(vec![]).send(&bus.voice(), &call).unwrap();
        bytes[2] |= 1;
        theirs.read(&mut [0; 512]).is_ok()
    };
    assert!(answer(), "the first wants one");
    assert!(!answer());
}
