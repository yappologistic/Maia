use std::ffi::OsString;
use std::io;
use std::path::Path;

use maia_base::tool::{Tool, Tools};

/// Terminals looked for, in this order: what the person or the distribution set up as theirs,
/// then those people install themselves, then those that come with a desktop.
const KNOWN: [&str; 26] = [
    "xdg-terminal-exec",
    "x-terminal-emulator",
    "kitty",
    "alacritty",
    "foot",
    "wezterm",
    "ghostty",
    "konsole",
    "ptyxis",
    "gnome-terminal",
    "kgx",
    "xfce4-terminal",
    "mate-terminal",
    "cosmic-term",
    "lxterminal",
    "qterminal",
    "deepin-terminal",
    "terminology",
    "tilix",
    "terminator",
    "sakura",
    "contour",
    "rio",
    "urxvt",
    "st",
    "xterm",
];

/// A terminal that is installed, with the options the person gave for it.
#[derive(Debug)]
pub(super) struct Terminal {
    tool: Tool,
    name: String,
}

impl Terminal {
    /// The one the person prefers, else the first known one there is.
    pub(super) fn find(tools: &Tools, preferred: Option<&str>) -> io::Result<Self> {
        let mut words = preferred.unwrap_or_default().split_whitespace();
        if let Some(program) = words.next()
            && let Ok(tool) = tools.tool(program)
        {
            let name = program.rsplit('/').next().unwrap_or(program).to_owned();
            return Ok(Self {
                tool: tool.args(words),
                name,
            });
        }
        let name = KNOWN.iter().find(|name| tools.have(name));
        let name = name
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No terminal is installed"))?;
        Ok(Self {
            tool: tools.tool(name)?,
            name: (*name).to_owned(),
        })
    }

    /// Ready to open in `folder`, with `command` running in it unless that is empty.
    pub(super) fn with(self, folder: &Path, command: &[OsString]) -> Tool {
        let arguments = arguments(&self.name, folder, command);
        self.tool.args(arguments).within(folder)
    }
}

/// What the terminal called `name` is given. Each takes the folder and the program its own way,
/// and some do not start in the folder they are started from; the rest take `-e`.
fn arguments(name: &str, folder: &Path, command: &[OsString]) -> Vec<OsString> {
    let joined = |option: &str| {
        let mut option = OsString::from(option);
        option.push("=");
        option.push(folder);
        vec![option]
    };
    let apart = |option: &str| vec![option.into(), folder.as_os_str().to_owned()];
    let (mut arguments, before_command): (Vec<OsString>, Option<&str>) = match name {
        "xdg-terminal-exec" => (vec![], None),
        "kitty" => (apart("--directory"), None),
        "foot" | "footclient" => (joined("--working-directory"), None),
        "wezterm" => (
            vec!["start".into(), "--cwd".into(), folder.into()],
            Some("--"),
        ),
        "gnome-terminal" | "kgx" => (joined("--working-directory"), Some("--")),
        "ptyxis" => (
            [vec!["--new-window".into()], joined("--working-directory")].concat(),
            Some("--"),
        ),
        "xfce4-terminal" | "mate-terminal" | "terminator" => {
            (joined("--working-directory"), Some("-x"))
        }
        "konsole" => (apart("--workdir"), Some("-e")),
        "alacritty" => (apart("--working-directory"), Some("-e")),
        "ghostty" | "tilix" | "lxterminal" => (joined("--working-directory"), Some("-e")),
        _ => (vec![], Some("-e")),
    };
    if !command.is_empty() {
        arguments.extend(before_command.map(OsString::from));
        arguments.extend_from_slice(command);
    }
    arguments
}

/// `command` wrapped so that the terminal stays open when it ends: it says how it ended, then
/// the person's shell runs in the same folder, where the output can still be read.
pub fn held(command: &[OsString]) -> Vec<OsString> {
    let script = r#""$@"; s=$?; printf '\n[exit %d]\n' "$s"; exec "${SHELL:-/bin/sh}""#;
    let mut held: Vec<OsString> = ["sh", "-c", script, "sh"].map(OsString::from).into();
    held.extend_from_slice(command);
    held
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::testing::stand_in;
    use crate::testing::folder;

    #[test]
    fn each_terminal_takes_folder_and_program_its_own_way() {
        let command: Vec<OsString> = vec!["top".into(), "-d 1".into()];
        let line = |name: &str, command: &[OsString]| {
            let words = arguments(name, Path::new("/a b"), command);
            let words: Vec<_> = words.iter().map(|word| word.to_string_lossy()).collect();
            words.join("|")
        };
        for (name, expected) in [
            ("kitty", "--directory|/a b|top|-d 1"),
            ("foot", "--working-directory=/a b|top|-d 1"),
            ("wezterm", "start|--cwd|/a b|--|top|-d 1"),
            ("gnome-terminal", "--working-directory=/a b|--|top|-d 1"),
            ("xfce4-terminal", "--working-directory=/a b|-x|top|-d 1"),
            ("konsole", "--workdir|/a b|-e|top|-d 1"),
            ("alacritty", "--working-directory|/a b|-e|top|-d 1"),
            ("xterm", "-e|top|-d 1"),
        ] {
            assert_eq!(line(name, &command), expected);
        }
        assert_eq!(line("konsole", &[]), "--workdir|/a b");
        assert_eq!(line("xterm", &[]), "");
    }

    #[test]
    fn the_preferred_terminal_comes_first_when_it_is_there() {
        let at = folder("terminals");
        let tools = Tools::stand_ins(&at);
        assert!(Terminal::find(&tools, Some("mine")).is_err());
        stand_in(&at, "xterm", "");
        stand_in(&at, "konsole", "");
        stand_in(&at, "mine", "");
        let name = |preferred| Terminal::find(&tools, preferred).unwrap().name;
        assert_eq!(name(None), "konsole");
        assert_eq!(name(Some("mine --big")), "mine");
        assert_eq!(name(Some("gone")), "konsole");
        assert_eq!(name(Some("./mine")), "konsole", "never by a relative path");
        assert_eq!(name(Some(at.join("mine").to_str().unwrap())), "mine");
    }
}
