//! Opening a file at a line in the person's editor. Each editor is told the line its own way,
//! and one that runs in a terminal gets one.

use std::ffi::{OsStr, OsString};
use std::path::Path;

use maia_base::tool::Tools;

use crate::mime::Launcher;

/// How an editor is told the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// `code -g file:line`
    Goto,
    /// `zed file:line`
    Colon,
    /// `nvim +line file`
    Plus,
    /// `kate --line line file`
    Option,
    /// By a command with `{file}` and `{line}` in it.
    Places,
    /// Not at all: Maia does not know this one.
    Unknown,
}

/// The name the setting has, the name in words, the programs it may be called, how it takes
/// the line and whether it runs in a terminal. The first installed is the one when nothing was
/// set: those with a window of their own come first.
type Known = (&'static str, &'static [&'static str], Line, bool);

const KNOWN: [Known; 29] = [
    (
        "VS Code",
        &["code", "code-insiders", "code-oss"],
        Line::Goto,
        false,
    ),
    ("VSCodium", &["codium", "vscodium"], Line::Goto, false),
    ("Cursor", &["cursor"], Line::Goto, false),
    ("Zed", &["zed", "zeditor", "zedit"], Line::Colon, false),
    (
        "Sublime Text",
        &["subl", "sublime_text"],
        Line::Colon,
        false,
    ),
    (
        "IntelliJ IDEA",
        &[
            "idea",
            "intellij-idea-ultimate-edition",
            "intellij-idea-community-edition",
        ],
        Line::Option,
        false,
    ),
    ("CLion", &["clion"], Line::Option, false),
    ("RustRover", &["rustrover"], Line::Option, false),
    (
        "PyCharm",
        &["pycharm", "pycharm-professional", "pycharm-community"],
        Line::Option,
        false,
    ),
    ("WebStorm", &["webstorm"], Line::Option, false),
    ("GoLand", &["goland"], Line::Option, false),
    ("PhpStorm", &["phpstorm"], Line::Option, false),
    ("Rider", &["rider"], Line::Option, false),
    ("Kate", &["kate"], Line::Option, false),
    ("KWrite", &["kwrite"], Line::Option, false),
    ("Text Editor", &["gnome-text-editor"], Line::Plus, false),
    ("gedit", &["gedit"], Line::Plus, false),
    ("xed", &["xed"], Line::Plus, false),
    ("Pluma", &["pluma"], Line::Plus, false),
    ("GVim", &["gvim"], Line::Plus, false),
    ("Emacs", &["emacs"], Line::Plus, false),
    ("Neovim", &["nvim"], Line::Plus, true),
    ("Vim", &["vim"], Line::Plus, true),
    ("Helix", &["hx", "helix"], Line::Colon, true),
    ("micro", &["micro"], Line::Plus, true),
    ("nano", &["nano"], Line::Plus, true),
    ("Kakoune", &["kak"], Line::Plus, true),
    ("Emacs", &["emacsclient"], Line::Plus, false),
    ("vi", &["vi"], Line::Plus, true),
];

/// The editor of the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editor {
    /// What to call it.
    pub label: String,
    /// The program, and the words the setting has after it.
    words: Vec<String>,
    line: Line,
    in_terminal: bool,
}

/// `$VISUAL` and `$EDITOR`, those that are set.
pub fn from_environment() -> Vec<String> {
    let values = ["VISUAL", "EDITOR"].into_iter().map(std::env::var);
    values.filter_map(Result::ok).collect()
}

impl Editor {
    /// The one that `setting` names, a program or a command with `{file}` and `{line}` in it.
    /// When it is empty, the first of `environment` that says anything, which a person means
    /// for a terminal unless Maia knows better; else the first one installed.
    pub fn find(setting: &str, environment: &[String], tools: &Tools) -> Option<Self> {
        Self::of(setting, false)
            .or_else(|| environment.iter().find_map(|value| Self::of(value, true)))
            .or_else(|| {
                let installed = |&&(label, programs, line, in_terminal): &&Known| {
                    let program = programs.iter().find(|program| tools.have(program))?;
                    Some(Self {
                        label: label.to_owned(),
                        words: vec![(*program).to_owned()],
                        line,
                        in_terminal,
                    })
                };
                KNOWN.iter().find_map(|known| installed(&known))
            })
    }

    fn of(command: &str, in_terminal: bool) -> Option<Self> {
        let words = words(command);
        let program = words.first()?;
        let name = program.rsplit('/').next().unwrap_or(program);
        let known = KNOWN
            .iter()
            .find(|(_, programs, ..)| programs.contains(&name));
        let (label, line, in_terminal) = match known {
            _ if words.iter().any(|word| word.contains("{file}")) => (name, Line::Places, false),
            Some(&(label, _, line, in_terminal)) => (label, line, in_terminal),
            None => (name, Line::Unknown, in_terminal),
        };
        Some(Self {
            label: label.to_owned(),
            line,
            in_terminal,
            words,
        })
    }

    /// What opens `file` at `line`, or at its top.
    fn command(&self, file: &Path, line: Option<u32>) -> Vec<OsString> {
        let mut command: Vec<OsString> = self.words.iter().map(OsString::from).collect();
        let plain = || file.as_os_str().to_owned();
        let with_line = |line: u32| {
            let mut file = plain();
            file.push(format!(":{line}"));
            file
        };
        match (self.line, line) {
            (Line::Places, _) => {
                let line = line.unwrap_or(1).to_string();
                let words = self.words.iter();
                return words
                    .map(|word| filled(word, file.as_os_str(), &line))
                    .collect();
            }
            (Line::Goto, Some(line)) => command.extend(["-g".into(), with_line(line)]),
            (Line::Colon, Some(line)) => command.push(with_line(line)),
            (Line::Plus, Some(line)) => command.extend([format!("+{line}").into(), plain()]),
            (Line::Option, Some(line)) => {
                command.extend(["--line".into(), line.to_string().into(), plain()]);
            }
            (Line::Unknown, _) | (_, None) => command.push(plain()),
        }
        command
    }

    /// Opens `file`, an absolute path, at `line`, or at its top.
    pub fn open(&self, launcher: &Launcher, file: &Path, line: Option<u32>) -> Result<(), String> {
        let folder = file.parent().filter(|folder| folder.is_dir());
        let folder = folder.unwrap_or(Path::new("/"));
        let command = self.command(file, line);
        if self.in_terminal {
            launcher.run_in_terminal(folder, &command)
        } else {
            launcher.run_command(folder, &command)
        }
    }
}

/// `word` with its places filled in, once: a file may be called `{line}`.
fn filled(word: &str, file: &OsStr, line: &str) -> OsString {
    let mut out = OsString::new();
    let mut rest = word;
    while let Some(at) = rest.find('{') {
        let (before, from) = rest.split_at(at);
        out.push(before);
        if let Some(after) = from.strip_prefix("{file}") {
            out.push(file);
            rest = after;
        } else if let Some(after) = from.strip_prefix("{line}") {
            out.push(line);
            rest = after;
        } else {
            out.push("{");
            rest = from.strip_prefix('{').unwrap_or_default();
        }
    }
    out.push(rest);
    out
}

/// The words of a command, with quotes around those that hold blanks.
fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in command.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            None if matches!(c, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::testing::stand_in;
    use crate::testing::folder;

    fn line(editor: &Editor, file: &str, line: Option<u32>) -> String {
        let words = editor.command(Path::new(file), line);
        let words: Vec<_> = words.iter().map(|word| word.to_string_lossy()).collect();
        words.join(" ")
    }

    #[test]
    fn each_editor_is_told_the_line_its_own_way() {
        let nothing = Tools::stand_ins(Path::new("/nowhere"));
        for (setting, expected, in_terminal) in [
            ("code", "code -g /p/main.rs:42", false),
            ("zeditor", "zeditor /p/main.rs:42", false),
            ("subl", "subl /p/main.rs:42", false),
            ("idea", "idea --line 42 /p/main.rs", false),
            ("kate", "kate --line 42 /p/main.rs", false),
            ("gedit", "gedit +42 /p/main.rs", false),
            ("nvim", "nvim +42 /p/main.rs", true),
            ("helix", "helix /p/main.rs:42", true),
            ("nano", "nano +42 /p/main.rs", true),
            (
                "/opt/bin/code --new-window",
                "/opt/bin/code --new-window -g /p/main.rs:42",
                false,
            ),
            (
                "flatpak run org.x.Ed --line={line} {file} {x}",
                "flatpak run org.x.Ed --line=42 /p/main.rs {x}",
                false,
            ),
            ("myedit", "myedit /p/main.rs", false),
        ] {
            let editor = Editor::find(setting, &[], &nothing).unwrap();
            assert_eq!(line(&editor, "/p/main.rs", Some(42)), expected);
            assert_eq!(editor.in_terminal, in_terminal, "{setting}");
        }
        let code = Editor::find("code", &[], &nothing).unwrap();
        assert_eq!(line(&code, "/p", None), "code /p");
        let places = Editor::find("ed {file} {line}", &[], &nothing).unwrap();
        assert_eq!(
            line(&places, "/{line}", None),
            "ed /{line} 1",
            "filled in once"
        );
        let quoted = Editor::find("'/opt/my editor/ed' -x", &[], &nothing).unwrap();
        assert_eq!(quoted.words, ["/opt/my editor/ed", "-x"]);
    }

    #[test]
    fn without_a_setting_the_environment_then_what_is_there() {
        let at = folder("editors");
        for name in ["nvim", "zeditor", "micro"] {
            stand_in(&at, name, "");
        }
        let tools = Tools::stand_ins(&at);
        let label = |environment: &[&str]| {
            let environment: Vec<String> = environment.iter().map(|&value| value.into()).collect();
            Editor::find(" ", &environment, &tools).unwrap().label
        };
        assert_eq!(label(&["hx", "nano"]), "Helix");
        assert_eq!(label(&["", "nano"]), "nano");
        assert_eq!(label(&[]), "Zed", "one with a window first");
        let odd = Editor::find("", &["ed -p x".into()], &tools).unwrap();
        assert!(odd.in_terminal);
        assert_eq!(line(&odd, "/f", Some(3)), "ed -p x /f");
        let nothing = Tools::stand_ins(Path::new("/nowhere"));
        assert_eq!(Editor::find("", &[], &nothing), None);
    }
}
