//! Starting things the way the shell of Windows does. It heeds the mark on files from the internet
//! and asks before it runs one of them.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::internet;
use maia_base::own::desktop;
use maia_base::tool::{Tool, Tools};

use crate::mime::Application;
use crate::place::Folders;
use crate::program::{self, Program};

/// Windows lists programs by what they open, and has a list of its own for the rest.
pub(crate) fn applications(_: &Folders) -> Vec<Application> {
    Vec::new()
}

/// The folder of `program`.
pub(crate) fn origin(program: &Path) -> String {
    program.parent().unwrap_or(program).display().to_string()
}

pub(crate) fn open(tools: &Tools, path: &Path) -> io::Result<()> {
    tools.reach_the_system()?;
    desktop::open(path)
}

/// Shows `path` in Explorer.
pub(crate) fn show(tools: &Tools, path: &Path) -> io::Result<()> {
    tools.reach_the_system()?;
    desktop::show(path)
}

/// Shows what Windows knows of `paths`, in a process of its own: other programs add to that dialog,
/// and their mistakes stay out of this one.
pub(crate) fn properties(tools: &Tools, paths: &[PathBuf]) -> io::Result<()> {
    tools.reach_the_system()?;
    // A command of Windows has 32,767 characters at most.
    let long: usize = paths.iter().map(|path| path.as_os_str().len() + 3).sum();
    if long > 32_000 {
        return Err(io::Error::other("These are too many at once"));
    }
    let maia = Program::running()?;
    let system = Path::new(maia.starts()).parent().unwrap_or(Path::new("."));
    Tool::program(maia.starts())?
        .arg(program::PROPERTIES)
        .arg("--")
        .args(paths)
        .within(system)
        .launch()
}

/// Starts the program at `path` with the rights of an administrator, when the person agrees.
pub(crate) fn run_as_administrator(tools: &Tools, path: &Path) -> io::Result<()> {
    tools.reach_the_system()?;
    desktop::run_as_administrator(path)
}

pub(crate) fn open_address(tools: &Tools, address: &str) -> io::Result<()> {
    tools.reach_the_system()?;
    desktop::open_address(address)
}

pub(crate) fn open_with(tools: &Tools, id: &str, files: &[PathBuf]) -> io::Result<()> {
    tools.reach_the_system()?;
    desktop::open_with(id, files)
}

pub(crate) fn choose_program(tools: &Tools, path: &Path) -> io::Result<()> {
    tools.reach_the_system()?;
    desktop::choose_program(path)
}

pub(crate) fn run(
    tools: &Tools,
    program: &Path,
    arguments: &[OsString],
    folder: &Path,
) -> io::Result<()> {
    match tools.reach_the_system() {
        Ok(()) => desktop::run(program, arguments, folder),
        // The shell could ask something of whoever runs a test.
        Err(_) => launch(program, arguments, folder),
    }
}

/// Runs a command of the person's, without a console. A program from the internet is run by the
/// shell all the same, for that asks.
pub(crate) fn start(
    tools: &Tools,
    program: &Path,
    arguments: &[OsString],
    folder: &Path,
) -> io::Result<()> {
    if internet::is_from_there(program) {
        return run(tools, program, arguments, folder);
    }
    launch(program, arguments, folder)
}

fn launch(program: &Path, arguments: &[OsString], folder: &Path) -> io::Result<()> {
    Tool::program(program)?
        .args(arguments)
        .within(folder)
        .launch()
}

/// Windows Terminal where it is, else the console with PowerShell in it.
pub(crate) fn open_terminal(tools: &Tools, folder: &Path) -> io::Result<()> {
    if let Some(terminal) = tools.find("wt") {
        // It takes the folder as a word of its own. One that ends in a backslash is a drive.
        let at = [OsString::from("-d"), folder.as_os_str().to_owned()];
        // `;` stands between two commands there.
        if !folder.as_os_str().as_encoded_bytes().contains(&b';') {
            return desktop::run(&terminal, &at, folder);
        }
    }
    desktop::run(&powershell(tools)?, &["-NoLogo".into()], folder)
}

/// Runs `command` in a console, which `stays` when it is done or not.
pub(crate) fn in_terminal(
    tools: &Tools,
    folder: &Path,
    command: &[OsString],
    stays: bool,
) -> io::Result<()> {
    let script = encoded(&script(command).ok_or(io::ErrorKind::InvalidInput)?);
    let stay = stays.then_some("-NoExit");
    let arguments = ["-NoLogo"].into_iter().chain(stay);
    let arguments = arguments.chain(["-EncodedCommand", &script]);
    let arguments: Vec<OsString> = arguments.map(OsString::from).collect();
    desktop::run(&powershell(tools)?, &arguments, folder)
}

fn powershell(tools: &Tools) -> io::Result<PathBuf> {
    let found = tools.find("pwsh").or_else(|| tools.find("powershell"));
    found.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "powershell is not installed"))
}

/// `command` for PowerShell. In single quotes nothing means anything but the quote itself, and
/// PowerShell takes the curly ones for quotes too.
fn script(command: &[OsString]) -> Option<String> {
    let mut script = String::from("&");
    for word in command {
        script.push_str(" '");
        for letter in word.to_str()?.chars() {
            script.push(letter);
            if matches!(letter, '\'' | '\u{2018}'..='\u{201b}') {
                script.push(letter);
            }
        }
        script.push('\'');
    }
    Some(script)
}

/// A script as `-EncodedCommand` takes it, so that no rule of a command line gets at it: base64 of
/// its letters in two bytes each.
fn encoded(script: &str) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for three in bytes.chunks(3) {
        let at = |place: usize| three.get(place).copied().map_or(0, u32::from);
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for place in 0..4 {
            let letter = LETTERS.get((bits >> (18 - 6 * place) & 63) as usize);
            let letter = letter.filter(|_| place <= three.len());
            out.push(letter.map_or('=', |&letter| char::from(letter)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn among_stand_ins_the_shell_is_not_asked() {
        let tools = Tools::stand_ins(Path::new("none"));
        let program = Path::new(r"C:\nobody\has\this.exe");
        let why = run(&tools, program, &[], Path::new(r"C:\")).unwrap_err();
        assert!(why.to_string().ends_with("is no program"), "{why}");
    }

    #[test]
    fn no_name_ends_the_quotes_around_it() {
        let command = ["code", "it's $(x).txt", "a\u{2019}b; `c"].map(OsString::from);
        assert_eq!(
            script(&command).unwrap(),
            "& 'code' 'it''s $(x).txt' 'a\u{2019}\u{2019}b; `c'"
        );
    }

    #[test]
    fn a_script_is_encoded_as_powershell_reads_it() {
        assert_eq!(encoded("dir"), "ZABpAHIA");
        assert_eq!(encoded("ls"), "bABzAA==");
        assert_eq!(encoded("a"), "YQA=");
        assert_eq!(encoded(""), "");
    }
}
