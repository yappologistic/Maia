//! A script is a program when its first line names the shell.

use std::os::unix::fs::symlink;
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

/// The path without links in it.
pub(crate) fn real_path(path: &Path) -> PathBuf {
    path.canonicalize().expect("a real path")
}
