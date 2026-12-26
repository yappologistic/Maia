//! `org.freedesktop.FileManager1` on the session bus: what browsers and other applications
//! call for "Show in folder".
//!
//! A running Maia answers it. While Maia is the default file manager, a service file has the
//! bus start `maia --fm1` for it when none runs: that has no window until a call asks to show
//! something, so a dock that only asks what the service offers does not open one.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maia_base::tool::Tool;
use maia_base::{uri, work};

use crate::place::Folders;
use crate::single::{Ask, Door, Request, clean_token, forward};
use crate::sys::linux::dbus::{Answer, Bus, Kind, Message, Object, Ownership, Value, service};

/// The name on the bus.
pub(crate) const NAME: &str = "org.freedesktop.FileManager1";
const PATH: &str = "/org/freedesktop/FileManager1";
const OBJECT: Object = Object {
    interfaces: r#" <interface name="org.freedesktop.FileManager1">
  <method name="ShowFolders"><arg type="as" name="URIs" direction="in"/><arg type="s" name="StartupId" direction="in"/></method>
  <method name="ShowItems"><arg type="as" name="URIs" direction="in"/><arg type="s" name="StartupId" direction="in"/></method>
  <method name="ShowItemProperties"><arg type="as" name="URIs" direction="in"/><arg type="s" name="StartupId" direction="in"/></method>
 </interface>"#,
};
/// How long the service without a window stays when nobody calls. Starting it again takes the
/// bus a few milliseconds.
const IDLE: Duration = Duration::from_secs(300);

/// The local paths of `file://` addresses and plain absolute paths. Others (`smb://…`) are
/// not on this computer, and anything else could be read as an option by a program.
pub(crate) fn paths<'a>(addresses: impl IntoIterator<Item = &'a str>) -> Vec<PathBuf> {
    let path = |address: &str| {
        if address.starts_with('/') {
            (!address.contains('\0')).then(|| PathBuf::from(address))
        } else {
            uri::to_path(address)
        }
    };
    addresses.into_iter().filter_map(path).collect()
}

/// What `call` asks of the window: `None` for another method, an error for wrong arguments.
fn request(call: &Message) -> Option<Result<Request, Answer>> {
    let of = match call.member.as_str() {
        "ShowFolders" => Ask::Open,
        "ShowItems" => Ask::Show,
        "ShowItemProperties" => Ask::Properties,
        _ => return None,
    };
    if call.path != PATH || !matches!(call.interface.as_str(), "" | NAME) {
        return None;
    }
    // Some leave the startup id out.
    let values = call.values().unwrap_or_default();
    let (Some(addresses @ Value::Array(kind, _)), token) = (values.first(), values.get(1)) else {
        return Some(Err(Answer::bad_arguments("Which files?")));
    };
    if kind != "s" {
        return Some(Err(Answer::bad_arguments("The files are not addresses")));
    }
    let paths = paths(addresses.items().iter().filter_map(Value::as_text));
    let token = token.and_then(Value::as_text).and_then(clean_token);
    Some(Ok(Request {
        ask: if paths.is_empty() {
            Ask::Focus
        } else {
            of(paths)
        },
        token,
    }))
}

/// Takes the name on the bus at `address` and hands what is asked to the window, on a thread of
/// its own, for as long as Maia runs. Does nothing when another file manager keeps the name.
pub(crate) fn serve(address: String, door: Door) {
    work::start("file manager", move || {
        let Ok(mut bus) = Bus::connect(&address) else {
            return;
        };
        if bus.own(NAME, Ownership::Kept) {
            answer_calls(&mut bus, None, |request| door.hand(request));
        }
    });
}

/// `maia --fm1`: what the bus starts for the name while no window is open. Blocks.
///
/// What needs no window it answers itself. The rest goes to the window over the socket of the
/// session, and when there is none, `open_window` starts one, which then takes the name over;
/// with that, or after five minutes without a call, this returns. False when there was no name
/// to have.
pub(crate) fn headless(
    address: &str,
    socket: &Path,
    mut open_window: impl FnMut(&Request),
) -> bool {
    let Ok(mut bus) = Bus::connect(address) else {
        return false;
    };
    if !bus.own(NAME, Ownership::UntilWanted) {
        return false;
    }
    answer_calls(&mut bus, Some(IDLE), |request| {
        if !forward(socket, &request) {
            open_window(&request);
        }
        true
    });
    true
}

/// Answers until the bus is gone, the name is taken away or nobody calls for `idle`. `take` is
/// handed what a call asks of a window, and says whether it was taken.
fn answer_calls(bus: &mut Bus, idle: Option<Duration>, mut take: impl FnMut(Request) -> bool) {
    let mut patience = idle;
    let mut leaving = false;
    loop {
        match bus.receive(patience) {
            Ok(Some(message)) => {
                if lost_name(&message) || one_call(bus, &message, &mut take).is_err() {
                    return;
                }
            }
            Ok(None) if !leaving => {
                // A call that is on its way while the name goes would be lost otherwise.
                bus.disown(NAME);
                leaving = true;
                patience = Some(Duration::ZERO);
            }
            Ok(None) | Err(_) => return,
        }
    }
}

fn lost_name(message: &Message) -> bool {
    message.kind == Kind::Signal
        && message.member == "NameLost"
        && message.sender == "org.freedesktop.DBus"
        && message.values().as_deref() == Some(&[Value::text(NAME)])
}

fn one_call(bus: &Bus, call: &Message, take: &mut impl FnMut(Request) -> bool) -> io::Result<()> {
    if call.kind != Kind::Call {
        return Ok(());
    }
    let answer = OBJECT.common(call).unwrap_or_else(|| match request(call) {
        Some(Ok(request)) if take(request.clone()) => Answer::Values(vec![]),
        Some(Ok(_)) => Answer::Refusal(
            "org.freedesktop.DBus.Error.Failed",
            "Maia is closing".into(),
        ),
        Some(Err(wrong)) => wrong,
        None => Answer::no_such_method(),
    });
    answer.send(&bus.voice(), call)
}

/// Starts a window of Maia's own for `request` when none was there to take it: with the paths
/// as a launch has them (files are shown in their folder), and properties asked for once it
/// listens. Blocks until then.
pub(crate) fn open_window(program: &Path, socket: &Path, request: &Request) {
    const TO_START: Duration = Duration::from_secs(10);
    let paths = match &request.ask {
        Ask::Open(paths) | Ask::Show(paths) | Ask::Properties(paths) => paths.as_slice(),
        Ask::Focus => &[],
    };
    let Ok(mut tool) = Tool::program(program) else {
        return;
    };
    if let Some(token) = &request.token {
        tool = tool
            .env("XDG_ACTIVATION_TOKEN", token)
            .env("DESKTOP_STARTUP_ID", token);
    }
    if tool.arg("--").args(paths).launch().is_err() || !matches!(request.ask, Ask::Properties(_)) {
        return;
    }
    let until = Instant::now() + TO_START;
    while Instant::now() < until && !forward(socket, request) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Has the bus start `program` for "Show in folder" when no window is open, or no longer with
/// `None`. Asks the bus at `address` to read its files again when something changed. Blocks.
pub(crate) fn set_service(
    folders: &Folders,
    address: Option<&str>,
    program: Option<&Path>,
) -> io::Result<()> {
    let changed = match program {
        Some(program) => service::put(folders, NAME, program, "--fm1")?,
        None => service::remove(folders, NAME)?,
    };
    if changed {
        service::reload(address);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::single::claim;
    use crate::sys::linux::dbus::testing::PrivateBus;
    use crate::sys::testing::{calls, stand_in};
    use crate::testing::{folder, until};
    use maia_base::Wake;
    use std::sync::mpsc::channel;

    fn show(member: &str, addresses: &[&str], token: &str) -> Message {
        let values = [Value::texts(addresses.iter().copied()), Value::text(token)];
        Message::call(NAME, PATH, NAME, member).with(&values)
    }

    #[test]
    fn only_paths_of_this_computer_are_taken() {
        let addresses = [
            "file:///tmp/a%20b",
            "/plain",
            "smb://nas/x",
            "--uninstall",
            "file://--uninstall",
            "relative",
        ];
        assert_eq!(
            paths(addresses),
            [PathBuf::from("/tmp/a b"), PathBuf::from("/plain")]
        );
    }

    #[test]
    fn a_running_window_answers_on_the_bus() {
        let at = folder("manager-serve");
        let Some(private) = PrivateBus::start(&at) else {
            return;
        };
        let (door, requests) = Door::new(Wake::none());
        serve(private.address.clone(), door);
        let mut client = private.connect();
        until("the name is taken", || client.has_owner(NAME));
        let wait = Duration::from_secs(5);
        let mut ask = |member, addresses: &[&str]| {
            client
                .call(&show(member, addresses, "token_1"), wait)
                .unwrap();
            requests.recv_timeout(wait).unwrap()
        };
        let request = ask("ShowItems", &["file:///tmp/a", "ftp://x"]);
        assert_eq!(request.ask, Ask::Show(vec!["/tmp/a".into()]));
        assert_eq!(request.token.as_deref(), Some("token_1"));
        assert_eq!(
            ask("ShowFolders", &["/b"]).ask,
            Ask::Open(vec!["/b".into()])
        );
        let properties = ask("ShowItemProperties", &["/b"]).ask;
        assert_eq!(properties, Ask::Properties(vec!["/b".into()]));
        assert_eq!(ask("ShowFolders", &["trash:///"]).ask, Ask::Focus);

        let object = |interface| (NAME, PATH, interface);
        let xml = client
            .ask(
                object("org.freedesktop.DBus.Introspectable"),
                "Introspect",
                &[],
            )
            .unwrap();
        assert!(xml[0].as_text().unwrap().contains("ShowItemProperties"));
        let all = client
            .ask(
                object("org.freedesktop.DBus.Properties"),
                "GetAll",
                &[Value::text(NAME)],
            )
            .unwrap();
        assert_eq!(all, [Value::options([])]);
        assert!(client.ask(object(NAME), "Nothing", &[]).is_err());
        assert!(client.ask(object(NAME), "ShowItems", &[]).is_err());
        assert!(
            client.ask((NAME, "/else", NAME), "ShowItems", &[]).is_err(),
            "another object"
        );
        drop(requests);
        let closing = client.call(&show("ShowItems", &["/x"], ""), wait);
        assert!(
            closing.is_err(),
            "nothing was shown, and the caller is told"
        );
    }

    #[test]
    fn without_a_window_one_is_opened_and_then_forwarded_to() {
        let at = folder("manager-headless");
        let Some(private) = PrivateBus::start(&at) else {
            return;
        };
        let socket = at.join("maia.sock");
        let (opened, windows) = channel();
        let (address, to) = (private.address.clone(), socket.clone());
        let service = work::start("headless", move || {
            headless(&address, &to, |request| {
                opened.send(request.clone()).unwrap();
            });
        });
        let mut client = private.connect();
        until("the name is taken", || client.has_owner(NAME));
        let wait = Duration::from_secs(5);
        client.call(&show("ShowItems", &["/x"], ""), wait).unwrap();
        let ask = windows.recv_timeout(wait).unwrap().ask;
        assert_eq!(ask, Ask::Show(vec!["/x".into()]));

        let (door, requests) = Door::new(Wake::none());
        claim(&socket).unwrap().unwrap().serve(door.clone());
        client.call(&show("ShowItems", &["/y"], ""), wait).unwrap();
        let ask = requests.recv_timeout(wait).unwrap().ask;
        assert_eq!(ask, Ask::Show(vec!["/y".into()]));
        assert!(windows.try_recv().is_err(), "the open window took it");
        // The window takes the name over, and the service goes.
        serve(private.address, door);
        service.unwrap().join().unwrap();
        client.call(&show("ShowItems", &["/z"], ""), wait).unwrap();
        requests.recv_timeout(wait).unwrap();
    }

    #[test]
    fn a_service_nobody_calls_leaves() {
        let at = folder("manager-idle");
        let Some(private) = PrivateBus::start(&at) else {
            return;
        };
        let mut bus = private.connect();
        assert!(bus.own(NAME, Ownership::UntilWanted));
        answer_calls(&mut bus, Some(Duration::from_millis(20)), |_| true);
        assert!(!private.connect().has_owner(NAME));
    }

    #[test]
    fn a_window_is_started_with_paths_and_never_options() {
        let at = folder("manager-window");
        stand_in(&at, "maia", r#"echo "$XDG_ACTIVATION_TOKEN" >> "$D/calls""#);
        let request = Request {
            ask: Ask::Show(vec!["/a b".into()]),
            token: Some("tok".into()),
        };
        let socket = at.join("none.sock");
        open_window(&at.join("maia"), &socket, &request);
        let mut said = Vec::new();
        until("it was started", || {
            said.extend(calls(&at));
            said.len() >= 2
        });
        assert_eq!(said, ["maia -- /a b", "tok"]);
        open_window(Path::new("maia"), &socket, &request);
    }
}
