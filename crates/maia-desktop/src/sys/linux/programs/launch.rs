use std::borrow::Cow;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::tool::{Tool, Tools};
use maia_base::{say, uri};

use super::entry::Entry;
use super::exec::{Target, commands};
use super::terminal::{Terminal, held};
use super::{Application, Catalogue};
use crate::mime::Types;
use crate::place::{Folders, Session};
use crate::sys::linux::dbus::{Bus, Failure, Value};

/// The most copies started of an application that takes one file at a time.
const MOST_COPIES: usize = 32;

/// What opening a file would do, for `maia --which`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Described {
    /// Its type in words.
    pub label: String,
    /// Its MIME type.
    pub mime: String,
    /// The name of the application.
    pub application: String,
    /// The command that runs.
    pub command: Vec<OsString>,
}

/// A program that a desktop entry from elsewhere starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Foreign {
    /// What it calls itself.
    pub name: String,
    /// What runs.
    pub command: String,
    /// The entry as it was read, so that this runs and not what it says by then.
    pub application: Application,
}

/// Starts applications. What it starts outlives Maia. Its methods read files and may ask the
/// bus, so they are for a worker; an error is words for the person.
#[derive(Clone, Debug)]
pub struct Launcher {
    pub(super) catalogue: Arc<Catalogue>,
    pub(super) folders: Folders,
    session: Session,
    tools: Tools,
}

impl Launcher {
    /// One that looks in `catalogue`.
    pub fn new(
        catalogue: Arc<Catalogue>,
        folders: Folders,
        session: Session,
        tools: Tools,
    ) -> Self {
        Self {
            catalogue,
            folders,
            session,
            tools,
        }
    }

    /// Starts `application` with `files`, in `within` unless it wants another folder. `token`
    /// lets its window come forward, when the desktop gave one for this.
    pub fn launch(
        &self,
        application: &Application,
        files: &[PathBuf],
        within: Option<&Path>,
        token: Option<&str>,
    ) -> Result<(), String> {
        let targets: Vec<Target> = files.iter().cloned().map(Target::File).collect();
        self.start(application, &targets, within, token)
    }

    fn start(
        &self,
        application: &Application,
        targets: &[Target],
        within: Option<&Path>,
        token: Option<&str>,
    ) -> Result<(), String> {
        if application.on_bus && self.start_on_bus(application, targets, token) {
            return Ok(());
        }
        let commands = commands(application, targets);
        if commands.is_empty() {
            return Err(format!("{} says no program to start", application.name));
        }
        if commands.len() > MOST_COPIES {
            let count = say::number(targets.len() as u64);
            return Err(format!(
                "{} opens one file at a time: {count} are too many",
                application.name
            ));
        }
        let within = application.within.as_deref().or(within);
        let within = within
            .filter(|folder| folder.is_dir())
            .unwrap_or(&self.folders.home);
        for command in commands {
            if application.in_terminal {
                self.in_terminal(within, &command, token)?;
            } else {
                let (program, arguments) = command.split_first().unwrap_or((&TRUE, &[]));
                let tool = self.program(program)?.args(arguments);
                run(tool, within, token)?;
            }
        }
        Ok(())
    }

    /// Asks the application itself over the bus, which starts it when it does not run. False
    /// when it has to be started the usual way.
    fn start_on_bus(
        &self,
        application: &Application,
        targets: &[Target],
        token: Option<&str>,
    ) -> bool {
        let name = application.id.trim_end_matches(".desktop");
        let fits = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
        if !name.contains('.') || name.contains("..") || !name.bytes().all(fits) {
            return false;
        }
        let Some(Ok(mut bus)) = self.session.bus.as_deref().map(Bus::connect) else {
            return false;
        };
        let path = format!("/{}", name.replace('.', "/").replace('-', "_"));
        let object = (name, path.as_str(), "org.freedesktop.Application");
        let about = Value::options(token.into_iter().flat_map(|token| {
            ["activation-token", "desktop-startup-id"].map(|key| (key, Value::text(token)))
        }));
        let answer = if targets.is_empty() {
            bus.ask(object, "Activate", &[about])
        } else {
            let addresses = Value::texts(targets.iter().map(Target::address));
            bus.ask(object, "Open", &[addresses, about])
        };
        // One that takes long to answer has the files; starting it again would open them twice.
        !matches!(answer, Err(Failure::Refused { .. }))
    }

    fn program(&self, program: &OsString) -> Result<Tool, String> {
        let path = Path::new(program);
        if path.is_absolute() {
            return Tool::program(path).map_err(|error| say::error(&error));
        }
        let name = program.to_str().unwrap_or_default();
        let tool = self.tools.tool(name);
        tool.map_err(|error| say::error(&error))
    }

    /// Opens a file or folder with the application that is the default for it.
    pub fn open(&self, path: &Path, token: Option<&str>) -> Result<(), String> {
        if path
            .extension()
            .is_some_and(|extension| extension == "desktop")
            && path.is_file()
        {
            return self.open_entry(path, token);
        }
        let (types, applications) = (self.catalogue.types(), self.catalogue.applications());
        let mime = types.of_path(path);
        let target = Target::File(path.to_owned());
        match applications.default_for(mime, &types) {
            Some(application) => self.start(application, &[target], path.parent(), token),
            None => self.open_somehow(path.as_os_str().to_owned(), token),
        }
    }

    /// The program that the desktop entry at `path` starts, when it is not one of those that are
    /// installed: it can run anything while its icon and name say something else, so whoever opens
    /// it is asked first. It must be marked as executable too, or [`Launcher::open`] says why not.
    pub fn foreign(&self, path: &Path) -> Option<Foreign> {
        use std::os::unix::fs::PermissionsExt;
        let is_marked = |path: &Path| {
            path.metadata()
                .is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o100 != 0)
        };
        if path.extension()? != "desktop" || self.is_installed(path) || !is_marked(path) {
            return None;
        }
        let Some(Entry::Application(mut application)) = self.entry(path) else {
            return None;
        };
        // Over the bus something else could start than what the person is shown.
        application.on_bus = false;
        let command = commands(&application, &[]).into_iter().next()?;
        let words: Vec<_> = command.iter().map(|it| it.to_string_lossy()).collect();
        Some(Foreign {
            name: application.name.clone(),
            command: words.join(" "),
            application,
        })
    }

    fn is_installed(&self, path: &Path) -> bool {
        let mut data = self.folders.all_data();
        data.any(|data| path.starts_with(data.join("applications")))
    }

    fn entry(&self, path: &Path) -> Option<Entry> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Entry::read(path, &name, &self.session, &self.tools)
    }

    /// Starts what a desktop entry is about, for one that is installed.
    fn open_entry(&self, path: &Path, token: Option<&str>) -> Result<(), String> {
        match self.entry(path) {
            Some(Entry::Link(address)) if is_web(&address) => self.open_address(&address, token),
            Some(Entry::Link(_)) => Err("The link leads to no web page".into()),
            Some(Entry::Application(application)) if self.is_installed(path) => {
                self.start(&application, &[], path.parent(), token)
            }
            Some(Entry::Application(application)) => Err(format!(
                "This starts “{}”, which is not installed. If you trust it, make it executable and \
                 open it from its folder",
                application.name
            )),
            None => Err("This starts nothing that is installed".into()),
        }
    }

    /// Opens a web page, a mail to write or another address with the application for it.
    pub fn open_address(&self, address: &str, token: Option<&str>) -> Result<(), String> {
        let scheme = scheme(address).ok_or("This is no address")?;
        if let Some(path) = uri::to_path(address) {
            return self.open(&path, token);
        }
        let (types, applications) = (self.catalogue.types(), self.catalogue.applications());
        let mime = format!("x-scheme-handler/{scheme}");
        let target = Target::Address(address.to_owned());
        match applications.default_for(&mime, &types) {
            Some(application) => self.start(application, &[target], None, token),
            None => self.open_somehow(address.into(), token),
        }
    }

    /// Lets a tool of the desktop find what opens it: it knows of more than the lists say.
    fn open_somehow(&self, what: OsString, token: Option<&str>) -> Result<(), String> {
        let ways: [(&str, &[&str]); 4] = [
            ("xdg-open", &[]),
            ("gio", &["open"]),
            ("kde-open", &[]),
            ("exo-open", &[]),
        ];
        let way = ways.into_iter().find(|(name, _)| self.tools.have(name));
        let (name, arguments) = way.ok_or("No installed application opens this")?;
        let tool = self.program(&name.into())?.args(arguments).arg(what);
        run(tool, &self.folders.home, token)
    }

    /// What [`Launcher::open`] would do with `path`.
    pub fn describe(&self, path: &Path) -> Described {
        let (types, applications) = (self.catalogue.types(), self.catalogue.applications());
        let shape = Types::shape_of(path);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mime = types.of_path(path);
        let target = Target::File(path.to_owned());
        let (application, command) = match applications.default_for(mime, &types) {
            Some(application) => {
                let mut commands = commands(application, &[target]);
                (application.name.clone(), commands.pop().unwrap_or_default())
            }
            None => ("xdg-open".into(), vec!["xdg-open".into(), path.into()]),
        };
        Described {
            label: types.label(&name, shape).into_owned(),
            mime: mime.to_owned(),
            application,
            command,
        }
    }

    /// Opens a terminal in `folder`.
    pub fn open_terminal(&self, folder: &Path, token: Option<&str>) -> Result<(), String> {
        self.in_terminal(folder, &[], token)
    }

    /// What it starts programs with.
    pub(crate) fn tools(&self) -> &Tools {
        &self.tools
    }

    /// Where the person's files are.
    pub(crate) fn home(&self) -> &Path {
        &self.folders.home
    }

    /// The command of the application that writes mails, with no mail yet.
    pub(crate) fn mail_command(&self) -> Option<Vec<OsString>> {
        let (types, applications) = (self.catalogue.types(), self.catalogue.applications());
        let application = applications.default_for("x-scheme-handler/mailto", &types)?;
        commands(application, &[]).into_iter().next()
    }

    /// Runs `command` in a terminal opened in `folder`, which stays open when it is done.
    pub fn run_in_terminal(&self, folder: &Path, command: &[OsString]) -> Result<(), String> {
        self.in_terminal(folder, &held(command), None)
    }

    /// Runs `command` in a terminal opened in `folder`, which closes with it.
    pub(crate) fn open_in_terminal(
        &self,
        folder: &Path,
        command: &[OsString],
    ) -> Result<(), String> {
        self.in_terminal(folder, command, None)
    }

    /// Never asked for: `can::SHOW_IN_SYSTEM`.
    pub fn show_in_system(&self, _: &Path) -> Result<(), String> {
        Err("There is no telling which file manager that is".into())
    }

    /// Never asked for: `can::SYSTEM_PROPERTIES`.
    pub fn system_properties(&self, _: &[PathBuf]) -> Result<(), String> {
        Err("There is no such dialog".into())
    }

    /// Never asked for: `can::RUN_AS_ADMINISTRATOR`.
    pub fn run_as_administrator(&self, _: &Path) -> Result<(), String> {
        Err("There is no such question here".into())
    }

    /// Never asked for: [`Catalogue::applications`] are all there are.
    pub fn choose_program(&self, _: &Path) -> Result<(), String> {
        Err("There is no other list of programs".into())
    }

    fn in_terminal(
        &self,
        folder: &Path,
        command: &[OsString],
        token: Option<&str>,
    ) -> Result<(), String> {
        let terminal = Terminal::find(&self.tools, self.session.terminal.as_deref());
        let terminal = terminal.map_err(|error| say::error(&error))?;
        run(terminal.with(folder, command), folder, token)
    }

    /// Runs `command` in `folder` and lets it go.
    pub(crate) fn run_command(&self, folder: &Path, command: &[OsString]) -> Result<(), String> {
        let (program, arguments) = command.split_first().ok_or("There is nothing to run")?;
        run(self.program(program)?.args(arguments), folder, None)
    }

    /// Runs a program with files as its arguments, in the folder it is in.
    pub fn run_program(&self, program: &Path, files: &[PathBuf]) -> Result<(), String> {
        let tool = Tool::program(program).map_err(|error| say::error(&error))?;
        let within = program.parent().unwrap_or(&self.folders.home);
        run(tool.args(files), within, None)
    }
}

static TRUE: std::sync::LazyLock<OsString> = std::sync::LazyLock::new(|| "true".into());

/// Lets it go, with an environment that is its own business and not that of Maia's launch.
fn run(tool: Tool, within: &Path, token: Option<&str>) -> Result<(), String> {
    // What an AppImage leaves behind for the program in it: a shell takes ARGV0 for its own.
    let tool = ["ARGV0", "APPDIR", "APPIMAGE", "OWD"]
        .into_iter()
        .fold(tool.within(within), Tool::without_env);
    let tool = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .into_iter()
        .fold(tool, |tool, name| match token {
            Some(token) => tool.env(name, token),
            // The one Maia was started with is used up.
            None => tool.without_env(name),
        });
    tool.launch().map_err(|error| say::error(&error))
}

/// The scheme of an address, in lower case. Nothing that could be read as an option has one.
fn scheme(address: &str) -> Option<Cow<'_, str>> {
    let (scheme, rest) = address.split_once(':')?;
    let fits = |byte: u8| byte.is_ascii_alphanumeric() || b"+.-".contains(&byte);
    let fine = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.bytes().all(fits)
        && !rest.is_empty()
        && !address.contains(char::is_control);
    fine.then(|| scheme.to_ascii_lowercase().into())
}

fn is_web(address: &str) -> bool {
    matches!(
        scheme(address).as_deref(),
        Some("http" | "https" | "mailto")
    )
}
