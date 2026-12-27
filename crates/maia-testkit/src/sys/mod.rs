//! Programs for tests, and what only one system has. How a script becomes a program differs.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(target_os = "linux"))]
mod others;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use maia_base::tool::{Running, Tools};

use crate::needs::{JUNCTIONS, MARKS, PIPES, SIGNALS, found, has};

#[cfg(target_os = "linux")]
pub use linux::{Screen, SilentDisk};
#[cfg(not(target_os = "linux"))]
pub use others::{Screen, SilentDisk};
#[cfg(unix)]
pub(crate) use unix::real_path;
#[cfg(unix)]
use unix::{
    IS_THERE, end_signal, hide_dotted, letter_alone, link_program, make_junction, make_link,
    make_pipe, mark, write_program, write_script,
};
#[cfg(unix)]
pub use unix::{command_lines, is_private, only_ours, shell};
#[cfg(windows)]
pub(crate) use windows::real_path;
#[cfg(windows)]
use windows::{
    IS_THERE, end_signal, hide_dotted, letter_alone, link_program, make_junction, make_link,
    make_pipe, mark, write_program, write_script,
};
#[cfg(windows)]
pub use windows::{command_lines, is_private, only_ours, shell};

/// Makes a program called `name` in `folder` that does what `script` says to the shell, for
/// [`Tools::stand_ins`], and says where it is. In the script `$0` is a path in `folder` too, and
/// `$1` the first argument. One that was made before under that name is replaced.
pub fn stand_in(folder: &Path, name: &str, script: &str) -> PathBuf {
    std::fs::create_dir_all(folder).expect("a folder for programs");
    write_program(folder, name, script)
}

/// Makes a script called `name` in `folder` that a shell runs, or whoever knows scripts by their
/// first line: what git takes for a hook. For Maia itself a program is a [`stand_in`].
pub fn script(folder: &Path, name: &str, script: &str) -> PathBuf {
    std::fs::create_dir_all(folder).expect("a folder for scripts");
    write_script(folder, name, script)
}

/// Puts the program `name` of the system into `folder`, among stand-ins. False when the system
/// has none: there is nothing to test with it then.
pub fn lend(folder: &Path, name: &str) -> bool {
    lend_with(folder, name, &[])
}

/// As [`lend`], with variables that the program finds set.
pub fn lend_with(folder: &Path, name: &str, variables: &[(&str, &OsStr)]) -> bool {
    let Some(real) = found(name, Tools::system().find(name)) else {
        return false;
    };
    std::fs::create_dir_all(folder).expect("a folder for programs");
    link_program(folder, name, &real, variables);
    true
}

/// Makes a link at `at` that leads to `to`, in place of one that is there. False when the system
/// does not let this person make any: Windows asks for a right that not everybody has.
pub fn link(to: impl AsRef<Path>, at: &Path) -> bool {
    has("links", make_link(to.as_ref(), at))
}

/// Has the empty name `at` lead to the folder `to` the way Windows does for anybody, which is no
/// link and yet leads elsewhere. False on other systems.
pub fn junction(to: &Path, at: &Path) -> bool {
    has(JUNCTIONS, make_junction(to, at))
}

/// Has the system hide what is at `at`. Its name begins with a dot, which is all it takes on Linux
/// and macOS; Windows wants a mark too.
pub fn hide(at: &Path) {
    hide_dotted(at);
}

/// Marks the file `at` as one that came from the internet, as a browser does. False on a system
/// that does not tell them apart.
pub fn from_the_internet(at: &Path) -> bool {
    has(MARKS, mark(at))
}

/// Makes a named pipe, which whoever opens it the usual way waits for. False on a system that has
/// none among its files.
pub fn pipe(at: &Path) -> bool {
    has(PIPES, make_pipe(at))
}

/// Has a program end the way the system does at the end of a session. False on a system that has no
/// signal for it.
pub fn ask_to_end(running: &Running) -> bool {
    has(SIGNALS, end_signal(running.child.id()))
}

/// A name with something that is no text between `before` and `after`. The disks of macOS take no
/// such name.
pub fn no_text(before: &str, after: &str) -> OsString {
    let mut name = OsString::from(before);
    name.push(letter_alone());
    name.push(after);
    name
}

/// Whether the program is still there whose number a script gave as `$$` or `$!`. One that has
/// ended is gone, also when nobody has asked how.
pub fn is_running(number: &str) -> bool {
    let shell = Tools::system().tool("sh").expect("a shell");
    let ask = shell.args(["-c", IS_THERE, number.trim()]);
    ask.run().expect("the shell runs").ok()
}

/// Whether the system is only played by Wine, which has the calls but little behind them: it draws
/// no pages and knows nothing of films.
pub fn is_played() -> bool {
    std::env::var_os("WINEPREFIX").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TempFolder;

    #[test]
    fn a_script_is_a_program() {
        let folder = TempFolder::new();
        let tools = Tools::stand_ins(folder.path());
        let say = "cat; for one; do printf '[%s]' \"$one\"; done; echo hm >&2; exit 3";
        let path = stand_in(folder.path(), "say", say);
        assert_eq!(tools.find("say"), Some(path));
        let words = ["a b", "*", "", "it's", "/x", "\"é\"", r"C:\x\"];
        let run = || tools.tool("say").unwrap().args(words).input("in ").run();
        let answer = run().unwrap();
        assert_eq!(answer.text(), "in [a b][*][][it's][/x][\"é\"][C:\\x\\]");
        assert_eq!(answer.complaint.trim(), "hm");
        assert_eq!(answer.status.code(), Some(3));
        stand_in(folder.path(), "say", "echo \"${0%/*}\" > \"${0%/*}/where\"");
        assert!(run().unwrap().ok(), "it can be made anew");
        assert!(folder.path().join("where").exists());
    }

    #[test]
    fn a_program_is_there_until_it_ends() {
        let folder = TempFolder::new();
        let number = folder.path().join("number");
        let script = "echo $$ > \"${0%/*}/number\"; exec sleep 30";
        stand_in(folder.path(), "stay", script);
        let stay = Tools::stand_ins(folder.path()).tool("stay").unwrap();
        let null = std::process::Stdio::null;
        let stay = stay.start(null(), null(), null()).unwrap();
        let number = loop {
            let said = std::fs::read_to_string(&number).unwrap_or_default();
            if said.ends_with('\n') {
                break said;
            }
        };
        assert!(is_running(&number));
        drop(stay);
        while is_running(&number) {}
    }

    #[test]
    fn a_link_leads_to_a_file_or_a_folder() {
        let folder = TempFolder::new();
        let at = |name: &str| folder.path().join(name);
        std::fs::create_dir(at("sub")).unwrap();
        std::fs::write(at("sub/file"), "it").unwrap();
        if link("sub", &at("link")) {
            assert_eq!(std::fs::read_to_string(at("link/file")).unwrap(), "it");
            assert!(link(at("sub/file"), &at("link")));
            assert_eq!(std::fs::read_to_string(at("link")).unwrap(), "it");
        }
        if junction(&at("sub"), &at("door")) {
            assert_eq!(std::fs::read_to_string(at("door/file")).unwrap(), "it");
        }
        assert_eq!(pipe(&at("pipe")), at("pipe").exists());
    }

    #[test]
    fn programs_of_the_system_can_be_lent() {
        let folder = TempFolder::new();
        let tools = Tools::stand_ins(folder.path());
        assert!(!tools.have("sh"));
        assert!(lend(folder.path(), "sh"));
        let answer = tools.tool("sh").unwrap().args(["-c", "echo here"]);
        assert_eq!(answer.run().unwrap().text().trim(), "here");
        assert!(lend_with(
            folder.path(),
            "sh",
            &[("LENT", OsStr::new("it's"))]
        ));
        let say = "printf '%s %s' \"$LENT\" \"$1\"; exit 4";
        let answer = tools.tool("sh").unwrap().args(["-c", say, "sh", "/x"]);
        let answer = answer.run().unwrap();
        assert_eq!(
            (&*answer.text(), answer.status.code()),
            ("it's /x", Some(4))
        );
    }

    #[test]
    fn a_script_is_run_by_a_shell() {
        let folder = TempFolder::new();
        let path = script(folder.path(), "hook", "echo \"ran $1\"");
        let path = path.display().to_string().replace('\\', "/");
        let run = format!("'{path}' it");
        let shell = Tools::system().tool("sh").unwrap().args(["-c", &run]);
        assert_eq!(shell.run().unwrap().text().trim(), "ran it");
    }
}
