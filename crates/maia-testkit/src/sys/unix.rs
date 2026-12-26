//! A script is a program when its first line names the shell.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use maia_base::tool::Tools;

/// Another process writes it: a file that we have open ourselves, or that a child just split from
/// us still has, can't be run.
pub(super) fn write_program(folder: &Path, name: &str, script: &str) -> PathBuf {
    let path = folder.join(name);
    let write = r#"rm -f -- "$1" && cat > "$1" && chmod 755 "$1""#;
    let tool = Tools::system().tool("sh").expect("a shell");
    let tool = tool.args(["-c", write, "sh"]).arg(&path);
    let answer = tool.input(format!("#!/bin/sh\n{script}\n")).run();
    let answer = answer.expect("the shell runs");
    assert!(answer.ok(), "{}", answer.complaint);
    path
}

pub(super) fn link_program(folder: &Path, name: &str, real: &Path) {
    let _ = std::fs::remove_file(folder.join(name));
    symlink(real, folder.join(name)).expect("a link");
}

pub(super) fn make_link(to: &Path, at: &Path) -> bool {
    let _ = std::fs::remove_file(at);
    symlink(to, at).expect("a link");
    true
}

pub(super) fn make_pipe(at: &Path) -> bool {
    let tool = Tools::system().tool("mkfifo").expect("mkfifo");
    tool.arg(at).run().expect("a pipe").ok()
}

/// For the shell, about the program numbered `$0`.
pub(super) const IS_THERE: &str = "case $(ps -o stat= -p \"$0\") in Z*|'') exit 1;; esac";

/// Whether only the person can read what is there, where that is a matter of its permissions.
pub fn is_private(path: &Path) -> bool {
    let about = std::fs::metadata(path).expect("a file or a folder");
    about.permissions().mode().is_multiple_of(0o100)
}

/// The path without links in it.
pub(crate) fn real_path(path: &Path) -> PathBuf {
    path.canonicalize().expect("a real path")
}
