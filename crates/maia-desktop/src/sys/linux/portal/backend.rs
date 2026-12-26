use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::tool::{Running, Tool};
use maia_base::work::{self, lock};
use maia_base::{crash, say};

use super::{INTERFACE, NAME, PATH};
use crate::portal::{Answer, Ending, Pick};
use crate::sys::linux::dbus::{self, Bus, Kind, Message, Object, Ownership};

const REQUEST: &str = "org.freedesktop.impl.portal.Request";
const OBJECT: Object = Object {
    interfaces: r#" <interface name="org.freedesktop.impl.portal.FileChooser">
  <method name="OpenFile"><arg type="o" name="handle" direction="in"/><arg type="s" name="app_id" direction="in"/><arg type="s" name="parent_window" direction="in"/><arg type="s" name="title" direction="in"/><arg type="a{sv}" name="options" direction="in"/><arg type="u" name="response" direction="out"/><arg type="a{sv}" name="results" direction="out"/></method>
  <method name="SaveFile"><arg type="o" name="handle" direction="in"/><arg type="s" name="app_id" direction="in"/><arg type="s" name="parent_window" direction="in"/><arg type="s" name="title" direction="in"/><arg type="a{sv}" name="options" direction="in"/><arg type="u" name="response" direction="out"/><arg type="a{sv}" name="results" direction="out"/></method>
  <method name="SaveFiles"><arg type="o" name="handle" direction="in"/><arg type="s" name="app_id" direction="in"/><arg type="s" name="parent_window" direction="in"/><arg type="s" name="title" direction="in"/><arg type="a{sv}" name="options" direction="in"/><arg type="u" name="response" direction="out"/><arg type="a{sv}" name="results" direction="out"/></method>
 </interface>"#,
};
/// The most dialogs open at once. Nobody answers more, and each is a window of its own.
const MOST_OPEN: usize = 12;
/// The longest answer read from a picker: as much as a message to the portal can hold.
const LONGEST_ANSWER: u64 = 8 << 20;
/// How long a picker may take to go after it answered.
const TO_LEAVE: Duration = Duration::from_secs(5);

/// A request in progress, for the application to close.
#[derive(Debug, Default)]
pub(crate) struct Stop(Mutex<Progress>);

#[derive(Debug, Default)]
enum Progress {
    #[default]
    Asked,
    Open(Running),
    /// It was closed. What picks sees to it that nothing is left open.
    Stopped,
}

impl Stop {
    /// Whether the application closed the request.
    pub(crate) fn stopped(&self) -> bool {
        matches!(*lock(&self.0), Progress::Stopped)
    }

    /// Ends the request; its picker goes away.
    fn stop(&self) {
        // The window it had is dropped here, which ends it.
        *lock(&self.0) = Progress::Stopped;
    }

    /// Gives the picker into its hands; one started for a request closed meanwhile ends here.
    fn opened(&self, picker: Running) {
        let mut progress = lock(&self.0);
        if !matches!(*progress, Progress::Stopped) {
            *progress = Progress::Open(picker);
        }
    }

    /// Waits until the picker is gone, for a moment only.
    fn gone(&self) {
        let until = Instant::now() + TO_LEAVE;
        while Instant::now() < until {
            let runs = match &mut *lock(&self.0) {
                Progress::Open(picker) => matches!(picker.child.try_wait(), Ok(None)),
                Progress::Asked | Progress::Stopped => false,
            };
            if !runs {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// `maia --portal`: takes the backend's name on the bus at `address` and answers it until the
/// bus goes away. `maia` is this program. False when there is no bus or the name is someone
/// else's.
pub(crate) fn run_backend(address: &str, maia: &Path) -> bool {
    let Ok(mut bus) = Bus::connect(address) else {
        return false;
    };
    if !bus.own(NAME, Ownership::Kept) {
        return false;
    }
    let maia = maia.to_owned();
    serve(bus, move |pick, stop| window(&maia, pick, stop));
    true
}

/// Answers calls on `bus` until it closes. `pick` answers a request, on a thread of its own,
/// and should end soon once its [`Stop`] says so.
pub(crate) fn serve(mut bus: Bus, pick: impl Fn(&Pick, &Stop) -> Answer + Send + Sync + 'static) {
    let pick = Arc::new(pick);
    let open: Arc<Mutex<HashMap<String, Arc<Stop>>>> = Arc::default();
    while let Ok(Some(call)) = bus.receive(None) {
        if call.kind != Kind::Call {
            continue;
        }
        let voice = bus.voice();
        let answer = match (call.interface.as_str(), call.member.as_str()) {
            (REQUEST, "Close") => {
                let stop = lock(&open).get(&call.path).cloned();
                if let Some(stop) = stop {
                    stop.stop();
                }
                dbus::Answer::Values(vec![])
            }
            (INTERFACE | "", _) if call.path == PATH => match Pick::from_call(&call) {
                Some((handle, request)) => {
                    if lock(&open).len() < MOST_OPEN {
                        let stop = Arc::new(Stop::default());
                        lock(&open).insert(handle.clone(), Arc::clone(&stop));
                        let (open, pick) = (Arc::clone(&open), Arc::clone(&pick));
                        let started = work::start("picker", move || {
                            let answer = pick(&request, &stop);
                            lock(&open).remove(&handle);
                            reply(&voice, &call, &request, answer, &stop);
                        });
                        if started.is_some() {
                            continue;
                        }
                        crash::log("no thread for a file dialog");
                        return;
                    }
                    dbus::Answer::Values(Answer::nothing(Ending::Ended).values(&request))
                }
                None => dbus::Answer::bad_arguments("This is no request for files"),
            },
            _ => OBJECT
                .common(&call)
                .unwrap_or_else(dbus::Answer::no_such_method),
        };
        if answer.send(&voice, &call).is_err() {
            return;
        }
    }
}

fn reply(voice: &dbus::Voice, call: &Message, request: &Pick, answer: Answer, stop: &Stop) {
    let answer = if stop.stopped() {
        Answer::nothing(Ending::Ended)
    } else {
        answer
    };
    if let Err(error) = dbus::Answer::Values(answer.values(request)).send(voice, call) {
        crash::log(&format!(
            "a file dialog's answer was lost: {}",
            say::error(&error)
        ));
    }
}

/// A picker window for `pick`: `maia --pick`, the request on its input, the answer on its
/// output. It goes with this process, and when the request is stopped.
pub(crate) fn window(maia: &Path, pick: &Pick, stop: &Stop) -> Answer {
    let started = program(maia).and_then(|maia| {
        let tool = Tool::program(&maia).ok()?.arg("--pick");
        tool.start(Stdio::piped(), Stdio::piped(), Stdio::inherit())
            .ok()
    });
    let Some(mut picker) = started else {
        crash::log("the file dialog did not start");
        return Answer::nothing(Ending::Ended);
    };
    let (input, output) = (picker.child.stdin.take(), picker.child.stdout.take());
    stop.opened(picker);
    if let Some(mut input) = input {
        // One that does not read its request does not answer it either.
        let _ = input.write_all(&pick.encode());
    }
    let mut said = Vec::new();
    if let Some(output) = output {
        // What was cut short says less, and the answer's own form tells.
        let _ = output.take(LONGEST_ANSWER).read_to_end(&mut said);
    }
    stop.gone();
    Answer::decode(&said)
}

/// The program to open a picker with: `maia`, or what is at its path since an update replaced
/// it (the kernel then calls the running one `<path> (deleted)`). The backend waits for days,
/// and an update meanwhile must not leave every application without a dialog.
pub(crate) fn program(maia: &Path) -> Option<PathBuf> {
    if maia.is_file() {
        return Some(maia.to_owned());
    }
    let bytes = maia.as_os_str().as_bytes().strip_suffix(b" (deleted)")?;
    let path = PathBuf::from(std::ffi::OsString::from_vec(bytes.to_vec()));
    path.is_file().then_some(path)
}
