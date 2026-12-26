//! Commands of the person's own for the menu.
//!
//! A command is written for the shell, with `%f`, `%F`, `%d` and `%n` where paths and names go.
//! Those never become part of the script: it gets them as its arguments, so nothing in a name
//! is ever run, whatever quotes the person put around the places.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::mime::Launcher;

/// The longest script made. The kernel takes no argument longer than 128 KB.
const LONGEST: usize = 100_000;

/// Whether an action for `extensions` (with commas between them; none for any) is offered for
/// a file with `extension`, given without its dot and in lower case.
pub fn is_for(extensions: &str, extension: &str) -> bool {
    let mut wanted = extensions
        .split(',')
        .map(|one| one.trim().trim_start_matches('.'))
        .filter(|one| !one.is_empty())
        .peekable();
    wanted.peek().is_none() || wanted.any(|one| one.eq_ignore_ascii_case(extension))
}

/// Runs `command` in `folder` for `files` and lets it go. `%f` is the first path, `%F` every
/// path, `%d` the folder and `%n` every name; `%%f` is a plain `%f`.
pub fn run(
    launcher: &Launcher,
    command: &str,
    in_terminal: bool,
    folder: &Path,
    files: &[PathBuf],
) -> Result<(), String> {
    let command = filled(command, folder, files)?;
    if in_terminal {
        launcher.run_in_terminal(folder, &command)
    } else {
        launcher.run_command(folder, &command)
    }
}

/// Where in a script a place is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quotes {
    None,
    Single,
    Double,
    /// In `$(…)`, or in brackets inside of it.
    Brackets,
    Backquotes,
}

/// What the shell is started with for `command`.
fn filled(command: &str, folder: &Path, files: &[PathBuf]) -> Result<Vec<OsString>, String> {
    let has = |what: &str| command.contains(what);
    let names = if has("%n") { files } else { &[] };
    let mut script = String::new();
    if has("%d") {
        script.push_str("maia_folder=$1; shift\n");
    }
    let every = if names.is_empty() {
        "\"$@\"".to_owned()
    } else {
        numbered(1, files.len())
    };
    let first = files.first().map_or("", |_| "\"${1}\"");
    let every = if files.is_empty() { "" } else { &every };
    let names = numbered(files.len() + 1, names.len());
    fill(command, &mut script, |place| match place {
        'f' => Some(first),
        'F' => Some(every),
        'd' => Some("\"${maia_folder}\""),
        'n' => Some(&names),
        _ => None,
    })?;
    if script.len() > LONGEST {
        return Err("That is too much for one command".into());
    }
    let mut out: Vec<OsString> = ["sh", "-c"].map(OsString::from).into();
    out.extend([script.into(), "sh".into()]);
    out.extend(has("%d").then(|| folder.as_os_str().to_owned()));
    out.extend(files.iter().map(|file| file.clone().into_os_string()));
    if has("%n") {
        out.extend(files.iter().filter_map(|file| file.file_name()).map(name));
    }
    Ok(out)
}

/// A name that no program takes for an option.
fn name(name: &OsStr) -> OsString {
    let mut out = OsString::new();
    if name.as_encoded_bytes().first() == Some(&b'-') {
        out.push("./");
    }
    out.push(name);
    out
}

fn numbered(from: usize, count: usize) -> String {
    let each: Vec<String> = (from..from + count)
        .map(|at| format!("\"${{{at}}}\""))
        .collect();
    each.join(" ")
}

/// Writes `command` to `script` with its places replaced by what `value` has for them, which
/// is in double quotes. Keeps track of the quotes only to fit it in: a mistake there would
/// split a path in words, never run one.
fn fill<'a>(
    command: &str,
    script: &mut String,
    value: impl Fn(char) -> Option<&'a str>,
) -> Result<(), String> {
    let mut within = vec![Quotes::None];
    // Whether the quotes that are open hold a script of their own, as in `sh -c '…'`.
    let mut is_script = false;
    let mut chars = command.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let quotes = within.last().copied().unwrap_or(Quotes::None);
        let next = chars.peek().map(|&(_, next)| next);
        let place = next.filter(|_| c == '%').and_then(&value);
        if let Some(value) = place {
            if is_script {
                return Err(
                    "%f and the like don't go in a script in quotes: write \"$1\" there, and %f after it"
                        .into(),
                );
            }
            chars.next();
            match quotes {
                Quotes::Double if value.is_empty() => {}
                Quotes::Double => {
                    let inner = value.strip_prefix('"').unwrap_or(value);
                    script.push_str(inner.strip_suffix('"').unwrap_or(inner));
                }
                Quotes::Single => script.extend(["'", value, "'"]),
                _ => script.push_str(value),
            }
            continue;
        }
        script.push(c);
        match (quotes, c) {
            (_, '%') if next == Some('%') => {
                let after = command.get(at + 2..).and_then(|rest| rest.chars().next());
                if after.is_some_and(|after| value(after).is_some()) {
                    // The first is there; the second goes, and the letter is one like any other.
                    chars.next();
                    script.extend(chars.next().map(|(_, letter)| letter));
                }
            }
            (Quotes::Single, '\'')
            | (Quotes::Double, '"')
            | (Quotes::Backquotes, '`')
            | (Quotes::Brackets, ')') => {
                within.pop();
            }
            (Quotes::Single, _) => {}
            (_, '\\') => script.extend(chars.next().map(|(_, c)| c)),
            (_, '`') => within.push(Quotes::Backquotes),
            (_, '$') if next == Some('(') => {
                script.extend(chars.next().map(|(_, c)| c));
                within.push(Quotes::Brackets);
            }
            (Quotes::Brackets, '(') => within.push(Quotes::Brackets),
            (Quotes::Double, _) => {}
            (_, '\'' | '"') => {
                is_script |= takes_script(command.get(..at).unwrap_or_default());
                within.push(if c == '"' {
                    Quotes::Double
                } else {
                    Quotes::Single
                });
            }
            _ => {}
        }
        if within.len() == 1 {
            is_script = false;
        }
    }
    Ok(())
}

/// Whether what follows `before` is a script for another shell or interpreter: a path put in
/// it would be read as part of that script.
fn takes_script(before: &str) -> bool {
    let last = before.split_whitespace().next_back().unwrap_or_default();
    let option = last.strip_prefix('-').is_some_and(|letters| {
        letters.ends_with('c') && letters.bytes().all(|byte| byte.is_ascii_alphabetic())
    });
    before.ends_with(char::is_whitespace) && (option || last == "eval")
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_base::tool::{Tool, Tools};

    /// What the shell makes of `command`: each argument in brackets.
    fn said(command: &str, files: &[&str]) -> String {
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        let words = filled(command, Path::new("/d ir"), &files).unwrap();
        let (sh, rest) = words.split_first().unwrap();
        let sh = Tools::system().tool(sh.to_str().unwrap()).unwrap();
        // The script calls `show`, which is given to the shell in front of it.
        let show = "show() { for a; do printf '[%s]' \"$a\"; done; }\n";
        let script = format!("{show}{}", rest[1].to_str().unwrap());
        let run = |tool: Tool| tool.arg("-c").arg(script).args(&rest[2..]).run().unwrap();
        let answer = run(sh);
        assert!(answer.ok(), "{command}: {}", answer.complaint);
        answer.text()
    }

    #[test]
    fn nothing_in_a_name_is_run() {
        let bad = [
            "/t/a b.txt",
            "/t/$(echo x)`echo y`",
            "/t/';echo z;'\"",
            "/t/%d %F",
            "/t/new\nline",
        ];
        let whole = format!("[{}]", bad.join("]["));
        for command in ["show %F", "show \"%F\"", "show '%F'"] {
            assert_eq!(said(command, &bad), whole, "{command}");
        }
        for path in bad {
            for command in [
                "show %f",
                "show \"%f\"",
                "show '%f'",
                "show \"$(printf %s \"%f\")\"",
                "show \"$(printf %s '%f')\"",
                "x=%f; show \"$x\"",
            ] {
                assert_eq!(said(command, &[path]), format!("[{path}]"), "{command}");
            }
        }
        assert_eq!(
            said("show %f %f.bak '<%f>'", &["/a 'b"]),
            "[/a 'b][/a 'b.bak][</a 'b>]"
        );
    }

    #[test]
    fn every_place_gets_its_own() {
        let files = ["/x/one 1", "/x/-rf"];
        assert_eq!(said("show %d", &files), "[/d ir]");
        assert_eq!(said("show %n", &files), "[one 1][./-rf]");
        assert_eq!(
            said("show %F %d %n %f", &files),
            "[/x/one 1][/x/-rf][/d ir][one 1][./-rf][/x/one 1]"
        );
        assert_eq!(said("show %f \"%F\" x", &[]), "[]".to_string() + "[x]");
        assert_eq!(
            said("show a%%d 100% %s '%%F'", &files),
            "[a%d][100%][%s][%F]"
        );
        assert_eq!(said("show it\\'s %f", &files), "[it's][/x/one 1]");
        let many: Vec<String> = (0..12).map(|at| format!("/{at}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(
            said("show %n %F", &many).ends_with("[/10][/11]"),
            "past ${{9}}"
        );
    }

    #[test]
    fn a_script_in_a_script_takes_no_paths() {
        let filled = |command| filled(command, Path::new("/"), &["/a".into()]);
        for command in [
            "sh -c 'cp %f x'",
            "bash -lc \"echo %F\"",
            "python3 -c 'print(\"%f\")'",
            "eval \"echo %n\"",
        ] {
            assert!(filled(command).unwrap_err().contains("$1"), "{command}");
        }
        assert!(filled("sh -c 'cp \"$1\" x' sh %f").is_ok());
        assert!(filled("tar -cf 'x' '%f'").is_ok());
    }

    #[test]
    fn actions_are_offered_by_extension() {
        assert!(is_for("", "txt") && is_for(" , ", ""));
        assert!(is_for("sh, .PY ,AppImage", "py") && is_for("AppImage", "appimage"));
        assert!(!is_for("sh,py", "txt") && !is_for("sh", ""));
    }
}
