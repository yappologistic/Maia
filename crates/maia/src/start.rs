//! What Maia was started for: a window, or something that is done in the terminal.

pub(crate) mod chores;
mod requests;

use std::ffi::{OsStr, OsString};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use maia_base::{can, say};
use maia_config::Settings;
use maia_desktop::join::Service;
use maia_desktop::single::{self, Launch, Listener, Request, clean_token};
use maia_desktop::{program, update};

use crate::engines::Surroundings;

pub use chores::Chore;
pub use requests::{Requests, gathered, shown};

/// How what `maia --help` prints begins.
const HELP: &str = "\
Maia, a file manager

Usage: maia [OPTIONS] [PATH...]

Folders open as tabs, in the window that is open when there is one. Files are
shown in their folder.

Options:
  --window PATH    Open a new window on PATH
";

/// The rest of it where Maia installs itself. It begins right after the quote, as a line that is
/// broken there would lose the spaces at its start.
const HELP_INSTALL: &str =
    "  --install        Install to ~/.local/bin and add Maia to the applications
  --uninstall      Take both away again; settings stay
";

/// Where folders that other programs open can open in Maia.
const HELP_FOLDERS: &str = "  --set-default    Open folders of other programs in Maia
  --unset-default  Give that back to what opened them before
";

/// Where Maia joins the desktop by itself.
const HELP_JOIN: &str =
    "  --set-picker     Have Maia ask which file to open or save, for other programs
  --unset-picker   Give that back to the desktop
";

const HELP_END: &str = "  --update         Get the latest version, if there is a newer one
  --which FILE...  Say which program opens each file
  -h, --help       Show this
  -V, --version    Show the version
  --               Everything after it is a path
";

/// All of it.
fn help() -> String {
    let here = |is_here, words| if is_here { words } else { "" };
    [
        HELP,
        here(can::JOIN, HELP_INSTALL),
        here(can::OPEN_FOLDERS, HELP_FOLDERS),
        here(can::JOIN, HELP_JOIN),
        HELP_END,
    ]
    .concat()
}

/// The version of this Maia.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the command line asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// A window on these places.
    Window {
        /// Folders, and files to show in theirs.
        places: Vec<PathBuf>,
        /// One of its own, though another is open.
        apart: bool,
    },
    /// Words to print.
    Help,
    /// The same.
    Version,
    /// Something that is done without a window.
    Chore(Chore),
    /// Which program opens each of these.
    Which(Vec<PathBuf>),
    /// The system's own dialog of what is known of these files. Maia starts this itself.
    SystemProperties(Vec<PathBuf>),
    /// To put a newer version in place while no other Maia runs. Maia starts this itself.
    FinishUpdate(Vec<OsString>),
    /// To stand by for other programs. The desktop starts this.
    Service(Service),
    /// To ask for a file: what is wanted comes in, and the answer goes out.
    Pick,
}

impl Start {
    /// Reads the command line `arguments`, given in the folder `here`.
    pub fn read(
        arguments: impl IntoIterator<Item = OsString>,
        here: &Path,
    ) -> Result<Self, String> {
        let mut arguments = arguments.into_iter();
        let (mut places, mut apart) = (Vec::new(), false);
        while let Some(argument) = arguments.next() {
            // The name of a file need not be text, and an option always is.
            let option = argument.to_str().filter(|text| text.starts_with('-'));
            let chore = match option {
                None => {
                    places.push(place(&argument, here));
                    continue;
                }
                Some("--") => {
                    places.extend(arguments.map(|path| place(&path, here)));
                    break;
                }
                Some("--window") => {
                    apart = true;
                    continue;
                }
                Some("-h" | "--help") => return Ok(Self::Help),
                Some("-V" | "--version") => return Ok(Self::Version),
                Some("--which") => {
                    let files = arguments.filter(|file| file != "--");
                    return Ok(Self::Which(files.map(|file| place(&file, here)).collect()));
                }
                Some(program::PROPERTIES) if can::SYSTEM_PROPERTIES => {
                    let files = arguments.filter(|file| file != "--");
                    let files = files.map(|file| here.join(file)).collect();
                    return Ok(Self::SystemProperties(files));
                }
                Some(update::FINISH) if can::UPDATE_ON_LEAVING => {
                    return Ok(Self::FinishUpdate(arguments.collect()));
                }
                Some("--pick") if can::JOIN => return Ok(Self::Pick),
                Some("--install") if can::JOIN => Chore::Install,
                Some("--uninstall") if can::JOIN => Chore::Uninstall,
                Some("--set-default") if can::OPEN_FOLDERS => Chore::SetDefault,
                Some("--unset-default") if can::OPEN_FOLDERS => Chore::UnsetDefault,
                Some("--set-picker") if can::JOIN => Chore::SetPicker,
                Some("--unset-picker") if can::JOIN => Chore::UnsetPicker,
                Some("--update") => Chore::Update,
                Some(other) => {
                    if let Some(service) = Service::of(other) {
                        return Ok(Self::Service(service));
                    }
                    return Err(format!(
                        "there is no option {other}; maia --help lists them"
                    ));
                }
            };
            return Ok(Self::Chore(chore));
        }
        Ok(Self::Window { places, apart })
    }

    /// Does it, and says how it went. Words go to `out`, which is the program's output.
    pub fn run(self, out: &mut impl Write) -> Result<(), String> {
        let around = Surroundings::real();
        let words = match self {
            Self::Window { places, apart } => {
                return match first(&around, &places, apart) {
                    First::Handed => Ok(()),
                    First::Window(listener) => crate::window(around, &places, listener),
                };
            }
            Self::Pick => return crate::places::picker::ask(around),
            Self::SystemProperties(files) => {
                return program::show_properties(&files).map_err(|why| say::error(&why));
            }
            Self::FinishUpdate(arguments) => return update::finish(&arguments),
            Self::Service(service) => {
                return service.run(&chores::program()?, &around.folders, &around.session);
            }
            Self::Help => help(),
            Self::Version => format!("maia {VERSION}\n"),
            Self::Which(files) => {
                let words = chores::which(&around, &files);
                // A script gets the names as they are.
                if std::io::stdout().is_terminal() {
                    chores::harmless(&words)
                } else {
                    words
                }
            }
            Self::Chore(chore) => chore.run(&around)? + "\n",
        };
        // Whoever reads it may have gone, as `head` does.
        let _ = out.write_all(words.as_bytes()).and_then(|()| out.flush());
        Ok(())
    }
}

/// An argument that is a path, or the address of a file as a desktop gives them.
fn place(argument: &OsStr, here: &Path) -> PathBuf {
    let path = argument.to_str().and_then(maia_base::uri::to_path);
    let written = || maia_base::paths::from_argument(argument.as_encoded_bytes());
    here.join(path.unwrap_or_else(written))
}

/// Whether a window opens, or one that is open took the places.
enum First {
    Window(Option<Listener>),
    Handed,
}

fn first(around: &Surroundings, places: &[PathBuf], apart: bool) -> First {
    if apart || !Settings::load(&around.config).single_instance {
        return First::Window(None);
    }
    let token = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .iter()
        .find_map(|name| clean_token(std::env::var(name).ok()?.as_str()));
    let request = Request::launch(places.to_vec(), token);
    match single::launch(
        &single::socket_path(&around.folders, &around.session),
        &request,
    ) {
        Launch::Handed => First::Handed,
        Launch::First(listener) => First::Window(Some(listener)),
        Launch::Alone => First::Window(None),
    }
}

/// Reads the command line and does what it says.
pub fn start() -> ExitCode {
    let here = std::env::current_dir().unwrap_or_else(|_| maia_base::paths::home());
    let start = Start::read(std::env::args_os().skip(1), &here);
    if !matches!(start, Ok(Start::Window { .. })) {
        maia_base::output::show();
    }
    match start.and_then(|start| start.run(&mut std::io::stdout().lock())) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            let _ = writeln!(std::io::stderr(), "maia: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(arguments: &[&str]) -> Result<Start, String> {
        let arguments = arguments.iter().map(OsString::from);
        Start::read(arguments, Path::new("/here"))
    }

    fn window(places: &[&str], apart: bool) -> Start {
        let places = places.iter().map(PathBuf::from).collect();
        Start::Window { places, apart }
    }

    #[test]
    fn every_option_in_the_help_stands_in_line_with_the_others() {
        let help = help();
        let (_, options) = help.split_once("Options:\n").unwrap();
        for line in options.lines() {
            assert!(line.starts_with("  ") && line.len() > 19, "{line:?}");
            assert_eq!(line.get(17..19), Some("  "), "{line:?}");
        }
    }

    #[test]
    fn paths_of_every_form_open_in_a_window() {
        let read = |arguments: &[&str]| read(arguments).unwrap();
        assert_eq!(read(&[]), window(&[], false));
        let spaced = std::env::temp_dir().join("d e");
        let address = maia_base::uri::from_path(&spaced);
        assert!(address.ends_with("d%20e"), "{address}");
        assert_eq!(
            read(&["/a", "b/c", &address, "."]),
            window(
                &["/a", "/here/b/c", spaced.to_str().unwrap(), "/here/."],
                false
            )
        );
        let Start::Window { places, .. } = read(&["b/c"]) else {
            panic!("a path is a place");
        };
        let below = Path::new("b").join("c");
        assert!(
            places[0]
                .to_str()
                .unwrap()
                .ends_with(below.to_str().unwrap()),
            "as the system writes it: {places:?}"
        );
        assert_eq!(read(&["--window", "/a"]), window(&["/a"], true));
        assert_eq!(read(&["--window"]), window(&[], true));
        assert_eq!(
            read(&["/a", "--", "--help", "-x"]),
            window(&["/a", "/here/--help", "/here/-x"], false)
        );
        let odd = maia_base::names::from_bytes(b"/\xed\xa0\x80".to_vec());
        assert_eq!(
            Start::read([odd.clone()], Path::new("/")),
            Ok(Start::Window {
                places: vec![odd.into()],
                apart: false
            })
        );
    }

    #[test]
    fn every_option_is_known_and_no_other() {
        for (option, start) in [
            ("--help", Start::Help),
            ("-h", Start::Help),
            ("--version", Start::Version),
            ("-V", Start::Version),
            ("--install", Start::Chore(Chore::Install)),
            ("--uninstall", Start::Chore(Chore::Uninstall)),
            ("--set-default", Start::Chore(Chore::SetDefault)),
            ("--unset-default", Start::Chore(Chore::UnsetDefault)),
            ("--set-picker", Start::Chore(Chore::SetPicker)),
            ("--unset-picker", Start::Chore(Chore::UnsetPicker)),
            ("--update", Start::Chore(Chore::Update)),
        ] {
            let everywhere = ["-h", "--help", "-V", "--version", "--update"];
            let folders = ["--set-default", "--unset-default"].contains(&option);
            let is_here = everywhere.contains(&option)
                || if folders {
                    can::OPEN_FOLDERS
                } else {
                    can::JOIN
                };
            assert_eq!(read(&[option]).ok(), is_here.then_some(start));
            assert_eq!(help().contains(option), is_here, "{option}");
        }
        // They stand below each other.
        let help = help();
        let (_, options) = help.split_once("Options:\n").unwrap();
        for line in options.lines() {
            assert!(line.starts_with("  -"), "{line}");
        }
        // What the desktop starts, and nobody types.
        for option in ["--portal", "--fm1", "--pick"] {
            let start = read(&[option]).ok();
            let is_known = matches!(start, Some(Start::Pick | Start::Service(_)));
            assert_eq!(is_known, can::JOIN, "{option}");
            assert!(!help.contains(option), "{option}");
        }
        assert_eq!(
            read(&["--which", "a", "/b"]),
            Ok(Start::Which(vec!["/here/a".into(), "/b".into()]))
        );
        assert!(read(&["--instal"]).unwrap_err().contains("--instal"));
    }
}
