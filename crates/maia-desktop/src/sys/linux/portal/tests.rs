use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::channel;
use std::time::Duration;

use maia_base::tool::{Tool, Tools};
use maia_base::work;

use super::backend::{Stop, program, serve, window};
use super::routing::{Version, missing, version_in};
use super::*;
use crate::place::{Folders, Session};
use crate::portal::{Answer, Choice, Ending, Filter, Mode, Pick, Rule};
use crate::sys::linux::dbus::testing::{PrivateBus, message};
use crate::sys::linux::dbus::{Bus, Kind, Message, Ownership, Value, service};
use crate::testing::{calls, folder, put, stand_in, until};

/// An `OpenFile` call as a real portal sent it, in hexadecimal.
const OPEN_CALL: &str = "\
    6c01000159020000220000009d00000001016f001f0000002f6f72672f667265656465736b746f702f706f72\
    74616c2f6465736b746f700002017300270000006f72672e667265656465736b746f702e696d706c2e706f72\
    74616c2e46696c6543686f6f7365720006017300040000003a312e320000000008016700096f737373617b73\
    767d000003017300080000004f70656e46696c65000000000000000007017300040000003a312e3100000000\
    310000002f6f72672f667265656465736b746f702f706f7274616c2f6465736b746f702f726571756573742f\
    315f332f6d6169613100000000000000000000000b0000007831313a33613030303037000e00000055706c6f\
    616420612070686f746f0000f10100000c0000006163636570745f6c6162656c00017300070000005f55706c\
    6f616400080000006d756c7469706c650001620001000000000000000700000066696c746572730009612873\
    61287573292900005a0000000000000006000000496d6167657300002b000000000000000e0000002a2e5b70\
    505d5b6e4e5d5b67475d0000010000000a000000696d6167652f6a70656700000000000003000000416c6c00\
    0a0000000000000000000000010000002a000000000000000e00000063757272656e745f66696c7465720008\
    28736128757329290000000006000000496d6167657300002b000000000000000e0000002a2e5b70505d5b6e\
    4e5d5b67475d0000010000000a000000696d6167652f6a7065670000000000000700000063686f6963657300\
    0b6128737361287373297329000000009200000008000000656e636f64696e670000000008000000456e636f\
    64696e6700000000300000000000000004000000757466380000000007000000556e69636f64650006000000\
    6c6174696e310000070000005765737465726e000400000075746638000000000000000002000000726f0000\
    0900000052656164206f6e6c7900000000000000000000000500000066616c7365000000000000000e000000\
    63757272656e745f666f6c646572000261790000050000002f746d7000";

/// The `Close` that followed it.
const CLOSE_CALL: &str = "\
    6c0100010000000024000000a500000001016f00310000002f6f72672f667265656465736b746f702f706f72\
    74616c2f6465736b746f702f726571756573742f315f332f6d61696131000000000000000201730023000000\
    6f72672e667265656465736b746f702e696d706c2e706f7274616c2e52657175657374000000000006017300\
    040000003a312e320000000008016700000000000301730005000000436c6f73650000000701730004000000\
    3a312e3100000000";

fn from_hex(text: &str) -> Vec<u8> {
    let digit = |at| u8::from_str_radix(text.get(at..at + 2).unwrap(), 16).unwrap();
    (0..text.len()).step_by(2).map(digit).collect()
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.into(), b.into())
}

/// Portals that differ in how they read `portals.conf`.
const OLD: Option<Version> = Some((1, 18, 4));
const NEW: Option<Version> = Some((1, 21, 1));

#[test]
fn a_real_request_is_read() {
    let call = message(&from_hex(OPEN_CALL));
    assert_eq!(
        (call.path.as_str(), call.interface.as_str()),
        (PATH, INTERFACE)
    );
    let (handle, pick) = Pick::from_call(&call).unwrap();
    assert_eq!(handle, "/org/freedesktop/portal/desktop/request/1_3/maia1");
    let images = Filter {
        name: "Images".into(),
        rules: vec![
            Rule::Glob("*.[pP][nN][gG]".into()),
            Rule::Type("image/jpeg".into()),
        ],
    };
    let all = Filter {
        name: "All".into(),
        rules: vec![Rule::Glob("*".into())],
    };
    let expected = Pick {
        mode: Mode::Open,
        title: "Upload a photo".into(),
        application: String::new(),
        parent: "x11:3a00007".into(),
        accept_label: "Upload".into(),
        multiple: true,
        filters: vec![images, all],
        current_filter: Some(0),
        choices: vec![
            Choice {
                id: "encoding".into(),
                label: "Encoding".into(),
                options: vec![pair("utf8", "Unicode"), pair("latin1", "Western")],
                chosen: "utf8".into(),
            },
            Choice {
                id: "ro".into(),
                label: "Read only".into(),
                options: vec![],
                chosen: "false".into(),
            },
        ],
        current_folder: Some("/tmp".into()),
        ..Pick::default()
    };
    assert_eq!(pick, expected);
    // Written again, the body is the portal's to the byte.
    let again = Message::call("a.b", PATH, INTERFACE, "OpenFile").with(&call.values().unwrap());
    assert_eq!(again.values(), call.values());
    assert_eq!(again.signature, call.signature);
    let close = message(&from_hex(CLOSE_CALL));
    assert_eq!((close.path, close.member.as_str()), (handle, "Close"));
}

fn call_with(member: &str, options: Value) -> Message {
    let handle = Value::ObjectPath("/r/1".into());
    let texts = ["app", "", "Save"].map(Value::text);
    let [app, parent, title] = texts;
    Message::call(NAME, PATH, INTERFACE, member).with(&[handle, app, parent, title, options])
}

#[test]
fn odd_requests_are_read_as_far_as_they_make_sense() {
    let documents = Value::Struct(vec![
        Value::text("Docs"),
        Value::Array(
            "(us)".into(),
            vec![Value::Struct(vec![Value::Uint32(0), Value::text("*.odt")])],
        ),
    ]);
    let call = call_with(
        "SaveFile",
        Value::options([
            ("current_filter", documents),
            ("current_name", Value::text("Untitled.odt")),
            ("current_file", Value::Bytes(b"/tmp/\xff.odt\0".to_vec())),
            ("current_folder", Value::Bytes(b"relative\0".to_vec())),
            ("multiple", Value::text("yes")),
            ("a number", Value::Int64(5)),
        ]),
    );
    let (_, pick) = Pick::from_call(&call).unwrap();
    assert_eq!(
        (pick.mode, pick.current_filter, pick.filters.len()),
        (Mode::Save, Some(0), 1)
    );
    assert_eq!(pick.current_name, "Untitled.odt");
    assert_eq!(pick.current_folder, None);
    assert!(!pick.multiple);
    // A name that is not UTF-8 comes through whole, to the picker too.
    let file = pick.current_file.clone().unwrap();
    assert_eq!(file.as_os_str().as_encoded_bytes(), b"/tmp/\xff.odt");
    assert_eq!(Pick::decode(&pick.encode()), pick);
    assert!(Pick::from_call(&call_with("Explode", Value::options([]))).is_none());
    let short = Message::call(NAME, PATH, INTERFACE, "OpenFile").with(&[Value::text("x")]);
    assert!(Pick::from_call(&short).is_none());
}

#[test]
fn request_and_answer_pass_between_backend_and_picker() {
    let (_, mut pick) = Pick::from_call(&message(&from_hex(OPEN_CALL))).unwrap();
    pick.mode = Mode::SaveFiles;
    pick.current_name = "naïve name.txt".into();
    pick.files = vec!["one.txt".into(), "two\nlines.txt".into()];
    pick.current_file = Some("/tmp/x y/z".into());
    pick.directory = true;
    pick.filters[1].rules.push(Rule::Other(9, "new".into()));
    assert_eq!(Pick::decode(&pick.encode()), pick);
    let answer = Answer {
        ending: Ending::Picked,
        addresses: vec!["file:///tmp/a%20b.png".into()],
        choices: vec![pair("encoding", "latin1")],
        filter: Some(1),
    };
    assert_eq!(Answer::decode(&answer.encode()), answer);
    for ending in [Ending::Cancelled, Ending::Ended] {
        let nothing = Answer::nothing(ending);
        assert_eq!(Answer::decode(&nothing.encode()), nothing);
    }
    let ended = Answer::nothing(Ending::Ended);
    assert_eq!(Answer::decode(b""), ended, "it crashed");
    assert_eq!(
        Answer::decode(b"uri\0file:///x\0"),
        ended,
        "no answer without its ending"
    );
    assert_eq!(
        Answer::decode(b"response\x001\0uri\0file:///x\0")
            .addresses
            .len(),
        0
    );
}

#[test]
fn the_reply_names_files_answers_and_filter() {
    let (_, mut pick) = Pick::from_call(&message(&from_hex(OPEN_CALL))).unwrap();
    let answer = Answer {
        ending: Ending::Picked,
        addresses: vec!["file:///a".into(), "file:///b".into()],
        choices: vec![pair("ro", "true")],
        filter: Some(0),
    };
    let values = answer.values(&pick);
    let named: Vec<_> = values[1].named().collect();
    assert_eq!(values[0], Value::Uint32(0));
    assert_eq!(
        named[0],
        ("uris", &Value::texts(["file:///a", "file:///b"]))
    );
    assert_eq!(named[1], ("writable", &Value::Bool(true)));
    let pairs = Value::Struct(vec![Value::text("ro"), Value::text("true")]);
    assert_eq!(
        named[2],
        ("choices", &Value::Array("(ss)".into(), vec![pairs]))
    );
    assert_eq!(named[3].0, "current_filter");
    assert_eq!(named[3].1.items()[0], Value::text("Images"));
    pick.mode = Mode::Save;
    assert!(
        answer.values(&pick)[1]
            .named()
            .all(|(name, _)| name != "writable")
    );
    let cancelled = Answer::nothing(Ending::Cancelled).values(&pick);
    assert_eq!(cancelled, [Value::Uint32(1), Value::options([])]);
}

#[test]
fn an_updated_program_is_found_at_its_path() {
    let at = folder("portal-program");
    let maia = at.join("maia");
    put(&maia, "new build");
    assert_eq!(program(&maia), Some(maia.clone()));
    let deleted = PathBuf::from(format!("{} (deleted)", maia.display()));
    assert_eq!(program(&deleted), Some(maia));
    assert_eq!(program(&at.join("gone (deleted)")), None);
}

#[test]
fn a_picker_is_asked_and_its_answer_read() {
    let at = folder("portal-window");
    let pick = Pick {
        title: "x".into(),
        ..Pick::default()
    };
    let maia = at.join("maia");
    stand_in(
        &at,
        "maia",
        r#"cat > "$D/request"; printf 'response\0000\000uri\000file:///a\000'"#,
    );
    let answer = window(&maia, &pick, &Stop::default());
    assert_eq!(answer.addresses, ["file:///a"]);
    assert_eq!(calls(&at), ["maia --pick"]);
    assert_eq!(fs::read(at.join("request")).unwrap(), pick.encode());
    let missing = window(&at.join("none"), &pick, &Stop::default());
    assert_eq!(missing, Answer::nothing(Ending::Ended));
    stand_in(&at, "maia", "exit 1");
    assert_eq!(window(&maia, &pick, &Stop::default()).ending, Ending::Ended);
}

fn on(folders: &Folders, desktop: &str, tools: &Tools) -> Routing {
    let session = Session {
        desktops: vec![desktop.into()],
        ..Session::bare()
    };
    let memory = folders.state.join("maia/previous-file-chooser.json");
    let system = folders.data_dirs[0].join("xdg-desktop-portal");
    let programs = folders.home.join("libexec");
    Routing::new(folders, &session, tools, memory).within(vec![system], programs)
}

#[test]
fn routing_is_put_in_and_taken_out_again() {
    let at = folder("portal-routing");
    let folders = Folders::below(&at);
    let system = folders.data_dirs[0].join("xdg-desktop-portal");
    put(
        &system.join("hyprland-portals.conf"),
        "[preferred]\ndefault=hyprland;gtk\n",
    );
    let routing = on(&folders, "Hyprland", &Tools::stand_ins(&at));
    let maia = Path::new("/opt/maia/bin/maia");
    let own = folders.config.join("xdg-desktop-portal");
    let line = "org.freedesktop.impl.portal.FileChooser=maia\n";
    let read = |name: &str| fs::read_to_string(own.join(name)).unwrap();

    // Nothing of the person's: a file for this desktop, copied from the desktop's.
    assert!(!routing.is_on() && !routing.has_traces());
    routing.turn_on(maia, OLD).unwrap();
    let copied = "[preferred]\ndefault=hyprland;gtk\n";
    assert_eq!(read("hyprland-portals.conf"), format!("{copied}{line}"));
    assert!(routing.portal_file().is_file() && routing.is_on());
    let started = fs::read_to_string(service::path(&folders, NAME)).unwrap();
    let words = format!(
        " /opt/maia/bin/maia {} --portal\n",
        routing.portal_file().display()
    );
    assert!(started.ends_with(&words), "{started}");
    routing.turn_on(maia, OLD).unwrap();
    routing.turn_off().unwrap();
    assert!(!own.join("hyprland-portals.conf").exists() && !routing.has_traces());

    // A file of the person's, with another dialog chosen: that one again after.
    let theirs = "[preferred]\n# mine\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser=kde\n";
    put(&own.join("portals.conf"), theirs);
    routing.turn_on(maia, OLD).unwrap();
    routing.turn_on(maia, OLD).unwrap();
    assert!(
        !own.join("hyprland-portals.conf").exists(),
        "the one that is read now"
    );
    let added = read("portals.conf") + "org.freedesktop.impl.portal.Print=gtk\n";
    put(&own.join("portals.conf"), &added);
    routing.turn_off().unwrap();
    let kept = format!("{theirs}org.freedesktop.impl.portal.Print=gtk\n");
    assert_eq!(read("portals.conf"), kept);

    // One that Maia made and the person changed since is theirs: only the line goes.
    fs::remove_file(own.join("portals.conf")).unwrap();
    routing.turn_on(maia, OLD).unwrap();
    let changed = read("hyprland-portals.conf") + "x=1\n";
    put(&own.join("hyprland-portals.conf"), &changed);
    routing.turn_off().unwrap();
    assert_eq!(read("hyprland-portals.conf"), format!("{copied}x=1\n"));

    // A portal that reads one file after another gets the line alone.
    fs::remove_file(own.join("hyprland-portals.conf")).unwrap();
    routing.turn_on(maia, NEW).unwrap();
    assert_eq!(
        read("hyprland-portals.conf"),
        format!("[preferred]\n{line}")
    );
    // Another copy of Maia started later puts its own place in, also where the files went with one
    // that was not there for a while.
    fs::remove_file(routing.portal_file()).unwrap();
    fs::remove_file(service::path(&folders, NAME)).unwrap();
    routing.refresh(Path::new("/new/maia"));
    assert!(routing.portal_file().is_file());
    let started = fs::read_to_string(service::path(&folders, NAME)).unwrap();
    assert!(started.contains(" /new/maia "), "{started}");

    // Another dialog was chosen since: that one stays.
    let theirs = "[preferred]\norg.freedesktop.impl.portal.FileChooser=kde\n";
    put(&own.join("hyprland-portals.conf"), theirs);
    routing.turn_off().unwrap();
    assert_eq!(read("hyprland-portals.conf"), theirs);
    assert!(!routing.has_traces());
}

#[test]
fn the_dialog_before_is_named_behind_maia() {
    let at = folder("portal-behind");
    let folders = Folders::below(&at);
    let routing = on(&folders, "sway", &Tools::stand_ins(&at));
    let conf = folders.config.join("xdg-desktop-portal/portals.conf");
    let says = |value: &str| {
        format!("[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser={value}\n")
    };
    let read = || fs::read_to_string(&conf).unwrap();
    let maia = Path::new("/m");
    for (theirs, version, ours) in [
        ("kde", NEW, "maia;kde"),
        ("kde;lxqt;", NEW, "maia;kde;lxqt;"),
        // This one would ask either of the two.
        ("kde", OLD, "maia"),
        ("kde", None, "maia"),
        // This would turn Maia off with the rest.
        ("none", NEW, "maia"),
    ] {
        put(&conf, says(theirs));
        for _ in 0..2 {
            routing.turn_on(maia, version).unwrap();
            assert_eq!(read(), says(ours));
        }
        routing.turn_off().unwrap();
        assert_eq!(read(), says(theirs));
    }

    // What an older portal needed, or Maia 0.8.0 wrote, is brought in step by a start.
    routing.turn_on(maia, NEW).unwrap();
    put(&conf, says("maia"));
    put(&folders.state.join("maia/previous-file-chooser.json"), {
        let file = conf.display();
        format!("{{\"file\":\"{file}\",\"made\":null,\"value\":\"kde\"}}")
    });
    let portal = |version: &str| {
        let answer = format!("echo xdg-desktop-portal {version}");
        stand_in(&folders.home.join("libexec"), "xdg-desktop-portal", &answer);
    };
    portal("1.18.4");
    routing.refresh(maia);
    assert_eq!(read(), says("maia"));
    portal("1.19.0");
    routing.refresh(maia);
    assert_eq!(read(), says("maia;kde"));
    // What the person makes of it stays.
    put(&conf, says("maia;lxqt"));
    routing.refresh(maia);
    routing.turn_on(maia, NEW).unwrap();
    assert_eq!(read(), says("maia;lxqt"));
    routing.turn_off().unwrap();
    assert_eq!(read(), says("lxqt"));

    // A file that Maia made as a copy goes, also with a line that was in what it copied.
    fs::remove_file(&conf).unwrap();
    let system = folders.data_dirs[0].join("xdg-desktop-portal/portals.conf");
    put(&system, says("kde"));
    let own = conf.with_file_name("sway-portals.conf");
    routing.turn_on(maia, Some((1, 20, 3))).unwrap();
    assert_eq!(fs::read_to_string(&own).unwrap(), says("maia;kde"));
    routing.turn_off().unwrap();
    assert!(!own.exists() && !routing.has_traces());
}

#[test]
fn what_cannot_be_read_is_not_written_over() {
    let at = folder("portal-unreadable");
    let folders = Folders::below(&at);
    let routing = on(&folders, "sway", &Tools::stand_ins(&at));
    let conf = folders.config.join("xdg-desktop-portal/portals.conf");
    put(&conf, b"[preferred]\ndefault=\xff\n");
    assert!(routing.turn_on(Path::new("/m"), OLD).is_err());
    assert_eq!(fs::read(&conf).unwrap(), b"[preferred]\ndefault=\xff\n");
}

#[test]
fn an_old_or_missing_portal_is_told() {
    assert_eq!(version_in("xdg-desktop-portal 1.18.4\n"), Some((1, 18, 4)));
    assert_eq!(version_in("xdg-desktop-portal 1.21"), Some((1, 21, 0)));
    assert_eq!(version_in(""), None);
    assert!(missing(None, true).is_some() && missing(Some((1, 18, 4)), false).is_some());
    assert!(missing(Some((1, 18, 4)), true).is_none());
    assert!(missing(Some((1, 20, 1)), false).is_none());
    let at = folder("portal-version");
    let folders = Folders::below(&at);
    let routing = on(&folders, "sway", &Tools::stand_ins(&at));
    let maia = Path::new("/m");
    assert!(
        routing
            .set(Some(maia))
            .unwrap()
            .starts_with("Needs xdg-desktop-portal")
    );
    let program = folders.home.join("libexec");
    stand_in(
        &program,
        "xdg-desktop-portal",
        "echo xdg-desktop-portal 1.21.1",
    );
    assert!(
        routing
            .set(Some(maia))
            .unwrap()
            .starts_with("Apps that use the portal now")
    );
    assert!(routing.set(None).unwrap().ends_with("dialog again"));
}

/// Answers by the title of the request: at once, or when it is stopped.
fn stand_in_picker(told: std::sync::mpsc::Sender<String>) -> impl Fn(&Pick, &Stop) -> Answer {
    let told = Mutex::new(told);
    move |pick, stop| {
        if pick.title == "wait" {
            until("it is stopped", || stop.stopped());
            work::lock(&told).send(pick.title.clone()).unwrap();
            return Answer::nothing(Ending::Picked);
        }
        let name = pick.current_name.replace(' ', "%20");
        Answer {
            ending: Ending::Picked,
            addresses: vec![format!("file:///tmp/{name}")],
            choices: vec![],
            filter: pick.current_filter,
        }
    }
}

#[test]
fn the_backend_answers_and_closes() {
    let at = folder("portal-bus");
    let Some(private) = PrivateBus::start(&at) else {
        return;
    };
    let mut backend = private.connect();
    assert!(backend.own(NAME, Ownership::Kept));
    let (told, stopped) = channel();
    work::start("backend", move || serve(backend, stand_in_picker(told)));
    let mut portal = private.connect();
    let wait = Duration::from_secs(10);
    let named = Value::options([("current_name", Value::text("a b.txt"))]);
    let values = portal.call(&call_with("SaveFile", named), wait).unwrap();
    assert_eq!(
        values[1].named().next().unwrap().1,
        &Value::texts(["file:///tmp/a%20b.txt"])
    );
    let properties = (NAME, PATH, "org.freedesktop.DBus.Properties");
    let all = portal
        .ask(properties, "GetAll", &[Value::text(INTERFACE)])
        .unwrap();
    assert_eq!(all, [Value::options([])]);
    assert!(
        portal
            .ask((NAME, PATH, INTERFACE), "OpenFile", &[])
            .is_err()
    );

    let handle = Value::ObjectPath("/r/wait".into());
    let [app, title] = ["", "wait"].map(Value::text);
    let waiting = Message::call(NAME, PATH, INTERFACE, "OpenFile").with(&[
        handle,
        app.clone(),
        app,
        title,
        Value::options([]),
    ]);
    let serial = portal.send(&waiting).unwrap();
    let request = "org.freedesktop.impl.portal.Request";
    portal
        .ask((NAME, "/r/none", request), "Close", &[])
        .unwrap();
    assert!(
        stopped.recv_timeout(Duration::from_millis(50)).is_err(),
        "not its handle"
    );
    portal
        .ask((NAME, "/r/wait", request), "Close", &[])
        .unwrap();
    assert_eq!(stopped.recv_timeout(wait).unwrap(), "wait");
    let answer = loop {
        let message = portal.receive(Some(wait)).unwrap().unwrap();
        if message.reply_to == Some(serial) {
            break message;
        }
    };
    assert_eq!(
        answer.values().unwrap()[0],
        Value::Uint32(2),
        "it ended some other way"
    );
}

/// The one installed here, on a bus and in folders of the test's own.
#[test]
fn the_real_portal_is_answered() {
    let places = ["/usr/libexec", "/usr/lib"].map(|at| Path::new(at).join("xdg-desktop-portal"));
    let there = places.into_iter().find(|path| path.is_file());
    let Some(program) = maia_testkit::found("xdg-desktop-portal", there) else {
        return;
    };
    let at = folder("portal-real");
    let Some(private) = PrivateBus::start(&at) else {
        return;
    };
    let mut backend = private.connect();
    assert!(backend.own(NAME, Ownership::Kept));
    let (told, _stopped) = channel();
    work::start("backend", move || serve(backend, stand_in_picker(told)));
    let portals = at.join("portals");
    let routing = on(&Folders::below(&at), "test", &Tools::stand_ins(&at));
    routing.turn_on(Path::new("/m"), NEW).unwrap();
    fs::create_dir_all(&portals).unwrap();
    fs::copy(routing.portal_file(), portals.join("maia.portal")).unwrap();
    let conf = format!("[preferred]\ndefault=none\n{INTERFACE}=maia\n");
    put(&portals.join("portals.conf"), conf);
    let null = std::process::Stdio::null;
    let _portal = Tool::program(&program)
        .unwrap()
        .env("DBUS_SESSION_BUS_ADDRESS", &private.address)
        .env("XDG_DESKTOP_PORTAL_DIR", &portals)
        .env("XDG_CURRENT_DESKTOP", "test")
        .env("HOME", &at)
        .env("XDG_RUNTIME_DIR", &at)
        .start(null(), null(), null())
        .unwrap();
    let mut client = private.connect();
    let desktop = "org.freedesktop.portal.Desktop";
    until("the portal is there", || client.has_owner(desktop));
    client
        .listen("type='signal',interface='org.freedesktop.portal.Request',member='Response'")
        .unwrap();
    let options = Value::options([("current_name", Value::text("page one.html"))]);
    let asked = [Value::text("x11:1c00003"), Value::text("Save"), options];
    let chooser = (desktop, PATH, "org.freedesktop.portal.FileChooser");
    client.ask(chooser, "SaveFile", &asked).unwrap();
    let response = loop {
        let message = client
            .receive(Some(Duration::from_secs(10)))
            .unwrap()
            .unwrap();
        if message.kind == Kind::Signal && message.member == "Response" {
            break message.values().unwrap();
        }
    };
    assert_eq!(response[0], Value::Uint32(0));
    let uris = response[1].named().find(|(name, _)| *name == "uris");
    assert_eq!(
        uris.unwrap().1,
        &Value::texts(["file:///tmp/page%20one.html"])
    );
}

#[test]
fn a_running_portal_is_started_again() {
    let at = folder("portal-restart");
    let Some(private) = PrivateBus::start(&at) else {
        return;
    };
    let folders = Folders::below(&at);
    let session = Session {
        bus: Some(private.address.clone()),
        ..Session::bare()
    };
    let programs = folders.home.join("libexec");
    stand_in(
        &programs,
        "xdg-desktop-portal",
        "echo xdg-desktop-portal 1.21.1",
    );
    let memory = at.join("memory");
    let routing =
        Routing::new(&folders, &session, &Tools::stand_ins(&at), memory).within(vec![], programs);
    let mut portal: Bus = private.connect();
    assert!(portal.own("org.freedesktop.portal.Desktop", Ownership::Kept));
    let maia = Some(Path::new("/m"));
    assert!(
        routing.set(maia).unwrap().contains("after the next login"),
        "no systemd"
    );
    stand_in(&at, "systemctl", "");
    assert!(
        routing
            .set(maia)
            .unwrap()
            .starts_with("Apps that use the portal now")
    );
    let restart = "systemctl --user restart xdg-desktop-portal.service";
    assert_eq!(calls(&at).last().unwrap(), restart);

    // Its files went while Maia was away, and the portal has forgotten it. After that a start has
    // nothing to tell it, also one of another copy: every restart ends what the portal does.
    fs::remove_file(routing.portal_file()).unwrap();
    fs::remove_file(service::path(&folders, NAME)).unwrap();
    let services = service::path(&folders, NAME);
    let services = services.parent().unwrap();
    fs::remove_dir(services).unwrap();
    put(services, "in the way");
    routing.refresh(Path::new("/m"));
    assert_eq!(calls(&at), [""; 0], "it cannot be started yet");
    fs::remove_file(services).unwrap();
    routing.refresh(Path::new("/m"));
    assert_eq!(calls(&at).last().unwrap(), restart);
    routing.refresh(Path::new("/m"));
    routing.refresh(Path::new("/new/m"));
    assert_eq!(calls(&at), [""; 0]);
}
