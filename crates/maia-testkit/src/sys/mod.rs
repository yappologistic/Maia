//! Programs for tests, and what only one system has. How a script becomes a program differs.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::path::{Path, PathBuf};

use maia_base::tool::Tools;

#[cfg(target_os = "linux")]
pub use linux::SilentDisk;
#[cfg(unix)]
pub(crate) use unix::real_path;
#[cfg(unix)]
use unix::{link_program, write_program};
#[cfg(windows)]
pub(crate) use windows::real_path;
#[cfg(windows)]
use windows::{link_program, write_program};

/// Makes a program called `name` in `folder` that does what `script` says to the shell, for
/// [`Tools::stand_ins`], and says where it is. In the script `$0` is a path in `folder` too, and
/// `$1` the first argument. One that was made before under that name is replaced.
pub fn stand_in(folder: &Path, name: &str, script: &str) -> PathBuf {
    std::fs::create_dir_all(folder).expect("a folder for programs");
    write_program(folder, name, script)
}

/// Puts the program `name` of the system into `folder`, among stand-ins. False when the system
/// has none: there is nothing to test with it then.
pub fn lend(folder: &Path, name: &str) -> bool {
    let real = Tools::system().find(name);
    if let Some(real) = &real {
        std::fs::create_dir_all(folder).expect("a folder for programs");
        link_program(folder, name, real);
    }
    real.is_some()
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
    fn programs_of_the_system_can_be_lent() {
        let folder = TempFolder::new();
        let tools = Tools::stand_ins(folder.path());
        assert!(!lend(folder.path(), "nobody-has-this"));
        assert!(!tools.have("sh"));
        assert!(lend(folder.path(), "sh"));
        let answer = tools.tool("sh").unwrap().args(["-c", "echo here"]);
        assert_eq!(answer.run().unwrap().text().trim(), "here");
    }
}
