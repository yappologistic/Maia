//! Which program a new shell is, and how each kind of shell is told to go to a folder.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::names::shell_word;
use maia_base::tool::Tool;

use crate::sys;

/// Which program a new shell is, and what it starts with.
#[derive(Clone, Debug)]
pub struct Program {
    path: PathBuf,
    arguments: Vec<OsString>,
    /// Variables it is given besides ours.
    variables: Vec<(&'static str, OsString)>,
}

/// Shells that take the same command to go to a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// `sh` and all that understand its `cd`.
    Posix,
    /// `csh` and `tcsh`, which put a command from before in the place of a `!`, in quotes too.
    C,
    PowerShell,
    /// The one that Windows had from the start.
    Cmd,
}

impl Program {
    /// The program at an absolute path.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            arguments: Vec::new(),
            variables: Vec::new(),
        }
    }

    /// Adds arguments.
    #[must_use]
    pub fn args(mut self, arguments: impl IntoIterator<Item = impl Into<OsString>>) -> Self {
        self.arguments.extend(arguments.into_iter().map(Into::into));
        self
    }

    /// Adds a variable.
    #[must_use]
    pub fn env(mut self, name: &'static str, value: impl Into<OsString>) -> Self {
        self.variables.push((name, value.into()));
        self
    }

    /// The person's shell.
    pub fn shell() -> Self {
        sys::shell()
    }

    /// Ready to run in `folder`.
    pub(crate) fn tool(&self, folder: &Path) -> io::Result<Tool> {
        let tool = Tool::program(&self.path)?
            .args(&self.arguments)
            .within(folder);
        let variables = self.variables.iter();
        Ok(variables.fold(tool, |tool, (name, value)| tool.env(name, value)))
    }

    /// What `title` says besides the program itself. A console of Windows is called after the path
    /// of its shell, with the command that runs behind it and maybe a word for the administrator
    /// before it. That names no shell among others.
    pub(crate) fn title_beside_itself<'a>(&self, title: &'a str) -> &'a str {
        let itself = self.path.to_string_lossy().to_ascii_lowercase();
        let found = title.to_ascii_lowercase().find(&itself);
        let beside = found.and_then(|at| title.split_at_checked(at));
        match beside {
            Some((before, rest)) if before.is_empty() || before.ends_with(": ") => {
                let (_, command) = rest.split_at_checked(itself.len()).unwrap_or_default();
                command.trim_start_matches([' ', '-'])
            }
            _ => title,
        }
    }

    fn kind(&self) -> Kind {
        let name = self.path.file_stem().unwrap_or_default();
        match name.to_string_lossy().to_ascii_lowercase().as_str() {
            "pwsh" | "powershell" => Kind::PowerShell,
            "cmd" => Kind::Cmd,
            "csh" | "tcsh" => Kind::C,
            _ => Kind::Posix,
        }
    }

    /// What to type to send it to a folder: first the keys that take away what a program left
    /// unread at the prompt, and a space, which keeps the command out of the history where shells
    /// are told so. `None` for a folder whose name cannot be typed for certain.
    pub(crate) fn change_folder(&self, folder: &Path) -> Option<String> {
        /// Ctrl+E and Ctrl+U.
        const EMACS: &str = "\x05\x15";
        /// Ctrl+End and Ctrl+Home. Escape would do too, but what follows it makes another key of
        /// it.
        const WINDOWS: &str = "\x1b[1;5F\x1b[1;5H";
        let folder = folder
            .to_str()
            .filter(|folder| !folder.contains(char::is_control))?;
        Some(match self.kind() {
            Kind::C if folder.contains('!') => return None,
            Kind::Posix | Kind::C => format!("{EMACS} cd -- {}\r", shell_word(folder)),
            Kind::PowerShell => {
                let word = powershell_word(folder);
                format!("{WINDOWS} Set-Location -LiteralPath {word}\r")
            }
            Kind::Cmd if is_plain_for_cmd(folder) => {
                format!("{WINDOWS} cd /d \"{folder}\"\r")
            }
            Kind::Cmd => return None,
        })
    }
}

/// `text` in quotes, as one word of PowerShell. It takes the quotes of typesetters for plain ones,
/// and any of them twice for one that belongs to the word.
fn powershell_word(text: &str) -> String {
    let mut word = String::with_capacity(text.len() + 2);
    word.push('\'');
    for letter in text.chars() {
        if matches!(letter, '\'' | '\u{2018}'..='\u{201b}') {
            word.push(letter);
        }
        word.push(letter);
    }
    word.push('\'');
    word
}

/// Whether `folder` means itself between two quotes. Nothing keeps `cmd` from putting the value of
/// a variable in the place of its name between two `%`, and it cannot go to a share.
fn is_plain_for_cmd(folder: &str) -> bool {
    !folder.contains('"') && folder.matches('%').count() < 2 && !folder.starts_with(r"\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(shell: &str, folder: &str) -> Option<String> {
        Program::new(shell).change_folder(Path::new(folder))
    }

    #[test]
    fn a_title_that_only_names_the_shell_says_nothing() {
        let program = Program::new(r"C:\Windows\System32\cmd.exe");
        for (title, said) in [
            (r"C:\WINDOWS\system32\cmd.exe", ""),
            (r"Administrator: C:\Windows\System32\cmd.exe", ""),
            (r"C:\Windows\System32\cmd.exe - ping -n 9 x", "ping -n 9 x"),
            (
                r"notes on C:\Windows\System32\cmd.exe",
                r"notes on C:\Windows\System32\cmd.exe",
            ),
            ("vim a.txt", "vim a.txt"),
            ("", ""),
        ] {
            assert_eq!(program.title_beside_itself(title), said);
        }
    }

    #[test]
    fn a_folder_is_quoted_for_the_shell() {
        let sh = |folder| typed("/bin/zsh", folder);
        assert_eq!(
            sh("/tmp/a b; rm x").as_deref(),
            Some("\x05\x15 cd -- '/tmp/a b; rm x'\r")
        );
        assert_eq!(
            sh("/tmp/it's $HOME").as_deref(),
            Some("\x05\x15 cd -- '/tmp/it'\\''s $HOME'\r")
        );
        // Within quotes fish reads \' as a quote, which would let out what follows.
        assert_eq!(
            sh(r"/tmp/x\'; rm x; #").as_deref(),
            Some("\x05\x15 cd -- '/tmp/x'\\\\''\\''; rm x; #'\r")
        );
        assert_eq!(
            sh("/tmp/a\nrm x"),
            None,
            "a line break would run what follows"
        );
        assert_eq!(sh("/tmp/a\u{9b}x"), None);
        assert_eq!(typed("/bin/tcsh", "/tmp/a!!"), None, "the command before");
        assert_eq!(typed("/bin/tcsh", "/tmp/a"), sh("/tmp/a"));
    }

    #[test]
    fn a_folder_is_quoted_for_powershell() {
        for shell in ["pwsh.exe", "PowerShell.EXE", "/usr/bin/pwsh"] {
            let word = |folder: &str| {
                let typed = typed(shell, folder).unwrap();
                let begin = "\x1b[1;5F\x1b[1;5H Set-Location -LiteralPath ";
                let word = typed.strip_prefix(begin).unwrap();
                word.strip_suffix('\r').unwrap().to_owned()
            };
            assert_eq!(word(r"C:\a b [1]"), r"'C:\a b [1]'");
            assert_eq!(word("C:\\$(rm x) `; x"), "'C:\\$(rm x) `; x'");
            assert_eq!(word("C:\\it's"), "'C:\\it''s'");
            assert_eq!(
                word("C:\\a\u{2019}; rm x; \u{201b}"),
                "'C:\\a\u{2019}\u{2019}; rm x; \u{201b}\u{201b}'"
            );
        }
    }

    #[test]
    fn a_folder_is_quoted_for_cmd() {
        let cmd = |folder| typed("cmd.exe", folder);
        assert_eq!(
            cmd(r"D:\a & b ^ 100%").as_deref(),
            Some("\x1b[1;5F\x1b[1;5H cd /d \"D:\\a & b ^ 100%\"\r")
        );
        for folder in [r"C:\%PATH%", r"C:\100% & 5%", r"\\server\share", "C:\\\"&x"] {
            assert_eq!(cmd(folder), None, "{folder}");
        }
    }
}
