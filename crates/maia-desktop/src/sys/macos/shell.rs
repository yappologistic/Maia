//! Starting things with `open`, which does what the Finder does: what came from the internet is
//! looked at, and the person asked, before it runs.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use maia_base::internet;
use maia_base::own::desktop::opening::is_package;
use maia_base::tool::{Tool, Tools};

use crate::mime::Application;
use crate::place::Folders;
use crate::sys::finder::FINDER;

/// `open` answers when the application has the file, which a first start makes slow.
const PATIENCE: Duration = Duration::from_secs(60);

/// What is in the folders of applications.
pub(crate) fn applications(folders: &Folders) -> Vec<Application> {
    let mut places: Vec<PathBuf> = [
        "/Applications",
        "/Applications/Utilities",
        "/System/Applications",
        "/System/Applications/Utilities",
    ]
    .map(PathBuf::from)
    .into();
    places.push(folders.home.join("Applications"));
    let entries = places.iter().flat_map(fs::read_dir).flatten().flatten();
    let mut found: Vec<Application> = entries.filter_map(|it| application(&it.path())).collect();
    found.sort_by_cached_key(|it| it.name.to_lowercase());
    found
}

/// Where the application in `bundle` is: the one that it is a part of, or its folder.
pub(crate) fn origin(bundle: &Path) -> String {
    let around = bundle.parent().unwrap_or(bundle);
    let is_application = |it: &&Path| it.extension().is_some_and(|it| it == "app");
    let whole = around.ancestors().filter(is_application).last();
    let whole = whole.and_then(Path::file_stem).map(Path::new);
    whole.unwrap_or(around).display().to_string()
}

fn application(bundle: &Path) -> Option<Application> {
    bundle.extension().filter(|it| *it == "app")?;
    Some(Application {
        id: bundle.to_str()?.to_owned(),
        name: bundle.file_stem()?.to_str()?.to_owned(),
        listed: true,
        ..Application::default()
    })
}

/// Never asked for: `can::SHOW_IN_SYSTEM`.
pub(crate) fn show(_: &Tools, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Never asked for: `can::SYSTEM_PROPERTIES`.
pub(crate) fn properties(_: &Tools, _: &[PathBuf]) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Never asked for: `can::RUN_AS_ADMINISTRATOR`.
pub(crate) fn run_as_administrator(_: &Tools, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Opens `path` with what is for it. A folder goes to the Finder, whoever has folders by now: that
/// may be Maia, and what it hands on, such as the Trash, would come back to it without end.
pub(crate) fn open(tools: &Tools, path: &Path) -> io::Result<()> {
    let open = tools.tool("open")?;
    if path.is_dir() && !is_package(path) {
        return say(open.args(["-b", FINDER]).arg(path));
    }
    say(open.arg(path))
}

pub(crate) fn open_address(tools: &Tools, address: &str) -> io::Result<()> {
    // `-u` takes nothing but an address, so none is ever read as an option or a file.
    let is_known = ["http:", "https:", "mailto:"].iter().any(|scheme| {
        address
            .get(..scheme.len())
            .is_some_and(|it| it.eq_ignore_ascii_case(scheme))
    });
    if !is_known || address.contains(char::is_control) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "This is no address of a page",
        ));
    }
    say(tools.tool("open")?.arg("-u").arg(address))
}

pub(crate) fn open_with(tools: &Tools, id: &str, files: &[PathBuf]) -> io::Result<()> {
    say(tools.tool("open")?.args(["-a", id]).args(files))
}

/// Never asked for: `can::LIST_OF_PROGRAMS` is false, and Maia lists the applications itself.
pub(crate) fn choose_program(_: &Tools, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Runs `program`. One from the internet that macOS has not looked at yet is only ever opened.
pub(crate) fn run(
    tools: &Tools,
    program: &Path,
    arguments: &[OsString],
    folder: &Path,
) -> io::Result<()> {
    if program.extension() == Some(OsStr::new("app")) {
        return say(tools.tool("open")?.arg("-a").arg(program).args(arguments));
    }
    if arguments.is_empty() && internet::is_from_there(program) {
        return open(tools, program);
    }
    start(tools, program, arguments, folder)
}

/// Runs a command of the person's.
pub(crate) fn start(
    _: &Tools,
    program: &Path,
    arguments: &[OsString],
    folder: &Path,
) -> io::Result<()> {
    if !internet::is_from_there(program) {
        return Tool::program(program)?
            .args(arguments)
            .within(folder)
            .launch();
    }
    let why = "It came from the internet. Open it alone first, so that macOS can look at it";
    Err(io::Error::new(io::ErrorKind::PermissionDenied, why))
}

pub(crate) fn open_terminal(tools: &Tools, folder: &Path) -> io::Result<()> {
    open_with(tools, "Terminal", &[folder.to_owned()])
}

/// Runs `command` in Terminal, whose window `stays` when it is done or not. It takes a script to
/// run, and that one is gone as soon as it runs.
pub(crate) fn in_terminal(
    tools: &Tools,
    folder: &Path,
    command: &[OsString],
    stays: bool,
) -> io::Result<()> {
    static MADE: AtomicU32 = AtomicU32::new(0);
    let number = MADE.fetch_add(1, Ordering::Relaxed);
    // The temporary folder is this person's alone.
    let name = format!("maia-{}-{number}.command", std::process::id());
    let file = std::env::temp_dir().join(name);
    let mut new = fs::OpenOptions::new();
    let mut new = new.write(true).create_new(true).mode(0o700).open(&file)?;
    new.write_all(&script(folder, command, stays))?;
    drop(new);
    open_with(tools, "Terminal", &[file])
}

/// What the shell is to do.
fn script(folder: &Path, command: &[OsString], stays: bool) -> Vec<u8> {
    let after: &[u8] = if stays {
        b"\nexec \"${SHELL:-/bin/zsh}\"\n"
    } else {
        b"\n"
    };
    let command: Vec<Vec<u8>> = command.iter().map(|word| quoted(word)).collect();
    let folder = quoted(folder.as_os_str());
    [
        b"#!/bin/sh\nrm -f -- \"$0\"\ncd ",
        folder.as_slice(),
        b" || exit\n",
        &command.join(&b' '),
        after,
    ]
    .concat()
}

/// `word` in single quotes, where nothing means anything but the quote itself.
fn quoted(word: &OsStr) -> Vec<u8> {
    let mut out = vec![b'\''];
    for &byte in word.as_encoded_bytes() {
        match byte {
            b'\'' => out.extend_from_slice(br"'\''"),
            _ => out.push(byte),
        }
    }
    out.push(b'\'');
    out
}

/// Runs it, and gives its complaint when it has one.
fn say(tool: Tool) -> io::Result<()> {
    tool.timeout(PATIENCE).run()?.or_complaint().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{calls, folder, stand_in};

    #[test]
    fn a_folder_that_maia_has_opened_never_comes_back_to_it() {
        let at = folder("open-folders");
        stand_in(&at, "open", "");
        let tools = Tools::stand_ins(&at);
        let (plain, file) = (at.join("Trash"), at.join("a.txt"));
        fs::create_dir(&plain).unwrap();
        fs::write(&file, "").unwrap();
        // Folders may open in Maia by now, so whoever is to have this one is named.
        open(&tools, &plain).unwrap();
        let finder = format!("open -b com.apple.finder {}", plain.display());
        assert_eq!(calls(&at), [finder]);
        // What is no folder for people opens as ever.
        let application = Path::new("/System/Applications/TextEdit.app");
        for path in [file.as_path(), application] {
            open(&tools, path).unwrap();
            assert_eq!(calls(&at), [format!("open {}", path.display())]);
        }
    }

    #[test]
    fn a_part_of_an_application_comes_from_it() {
        let of = |path: &str| origin(Path::new(path));
        let part = "/Applications/Xcode_16.2.app/Contents/Applications/Instruments.app";
        assert_eq!(of(part), "Xcode_16.2");
        assert_eq!(of("/Applications/Mail.app"), "/Applications");
    }

    #[test]
    fn no_name_ends_the_quotes_around_it() {
        let command = ["echo", "it's $(x)"].map(OsString::from);
        let script = script(Path::new("/a b/c'd"), &command, false);
        assert_eq!(
            String::from_utf8(script).unwrap(),
            "#!/bin/sh\nrm -f -- \"$0\"\ncd '/a b/c'\\''d' || exit\n'echo' 'it'\\''s $(x)'\n"
        );
    }

    #[test]
    fn only_pages_and_mails_are_addresses() {
        let tools = Tools::stand_ins(Path::new("none"));
        for address in ["file:///x", "-a", "x-apple.systempreferences:y", ""] {
            let why = open_address(&tools, address).unwrap_err();
            assert_eq!(why.kind(), io::ErrorKind::InvalidInput, "{address}");
        }
    }
}
