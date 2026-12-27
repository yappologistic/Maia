use std::path::{Path, PathBuf};

use maia_base::files::read_start;
use maia_base::tool::Tools;

use crate::place::Session;
use crate::sys::linux::keyfile;

/// Entries of real applications, with every translation, stay under 100 KB.
const LONGEST: u64 = 1 << 20;
const MAIN: &str = "Desktop Entry";

/// An application as its desktop entry describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Application {
    /// The name of its file, by which lists of defaults name it.
    pub id: String,
    /// Its name, in the language of the session.
    pub name: String,
    /// The command, with codes for the files. Empty when it is only started over the bus.
    pub exec: String,
    /// The folder it wants to run in.
    pub within: Option<PathBuf>,
    /// The types it opens.
    pub types: Vec<String>,
    /// It runs in a terminal.
    pub in_terminal: bool,
    /// Whether it belongs in a list of applications. One that does not can still be a default.
    pub listed: bool,
    /// The name of an icon in the theme, or a full path.
    pub icon: String,
    /// It can be started and given files over the bus.
    pub on_bus: bool,
    /// Where its entry is.
    pub file: PathBuf,
}

impl Application {
    /// What tells it from others of its name: a package and a Flatpak have ids of their own.
    pub(crate) fn origin(&self) -> String {
        self.id.trim_end_matches(".desktop").to_owned()
    }
}

/// What a desktop entry is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    Application(Application),
    /// A link to an address.
    Link(String),
}

impl Entry {
    /// Reads the entry in `file`. `None` when it is none, was deleted by the person
    /// (`Hidden`), or its program is not installed (`TryExec`).
    pub(crate) fn read(file: &Path, id: &str, session: &Session, tools: &Tools) -> Option<Self> {
        let bytes = read_start(file, LONGEST)?;
        let text = String::from_utf8_lossy(&bytes);
        let mut application = Self::parse(&text, id, session)?;
        if let Self::Application(application) = &mut application {
            application.file = file.into();
            let program = keyfile::get(&text, MAIN, "TryExec").map(plain);
            if program.is_some_and(|program| !program.is_empty() && !tools.have(&program)) {
                return None;
            }
        }
        Some(application)
    }

    pub(super) fn parse(text: &str, id: &str, session: &Session) -> Option<Self> {
        let mut found = Application {
            id: id.to_owned(),
            listed: true,
            ..Application::default()
        };
        let (mut kind, mut address, mut deleted) = ("", String::new(), false);
        // How well the name's language fits: the place in the session's list, the plain one last.
        let mut name_fits = usize::MAX;
        for (group, key, value) in keyfile::entries(text) {
            if group != MAIN {
                continue;
            }
            let yes = value == "true";
            let here = |names: &str| keyfile::list(names).iter().any(|name| session.is(name));
            match key {
                "Type" => kind = value,
                "Name" if name_fits == usize::MAX => found.name = plain(value),
                "Exec" => found.exec = plain(value),
                "Path" if !value.is_empty() => found.within = Some(plain(value).into()),
                "MimeType" => found.types = keyfile::list(value),
                "Terminal" => found.in_terminal = yes,
                "Icon" => found.icon = plain(value),
                "DBusActivatable" => found.on_bus = yes,
                "URL" | "URL[$e]" => address = plain(value),
                "Hidden" => deleted = yes,
                "NoDisplay" => found.listed &= !yes,
                "OnlyShowIn" => found.listed &= here(value),
                "NotShowIn" => found.listed &= !here(value),
                _ => {
                    let language = key
                        .strip_prefix("Name[")
                        .and_then(|key| key.strip_suffix(']'));
                    let fits = language.and_then(|language| {
                        session.languages.iter().position(|own| own == language)
                    });
                    if let Some(fits) = fits.filter(|fits| *fits < name_fits) {
                        name_fits = fits;
                        found.name = plain(value);
                    }
                }
            }
        }
        match kind {
            _ if deleted => None,
            "Application" if found.name.is_empty() => None,
            "Application" if found.exec.is_empty() && !found.on_bus => None,
            "Application" => Some(Self::Application(found)),
            "Link" if !address.is_empty() => Some(Self::Link(address)),
            _ => None,
        }
    }
}

/// A value with its escapes resolved.
fn plain(value: &str) -> String {
    if !value.contains('\\') {
        return value.to_owned();
    }
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            Some(other) => out.extend(['\\', other]),
        }
    }
    out
}
