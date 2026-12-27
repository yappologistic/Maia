//! A script is a program when its first line names the shell.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use maia_base::names::shell_word;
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

/// A script is as much of a program as others.
pub(super) fn write_script(folder: &Path, name: &str, script: &str) -> PathBuf {
    write_program(folder, name, script)
}

pub(super) fn link_program(folder: &Path, name: &str, real: &Path, variables: &[(&str, &OsStr)]) {
    if variables.is_empty() {
        let _ = std::fs::remove_file(folder.join(name));
        symlink(real, folder.join(name)).expect("a link");
        return;
    }
    let mut script = String::new();
    for (name, value) in variables {
        let value = shell_word(value.to_str().expect("a text"));
        script.extend(["export ", name, "=", &value, "\n"]);
    }
    let real = shell_word(real.to_str().expect("a path that is text"));
    write_program(folder, name, &format!("{script}exec {real} \"$@\""));
}

pub(super) fn make_link(to: &Path, at: &Path) -> bool {
    let _ = std::fs::remove_file(at);
    symlink(to, at).expect("a link");
    true
}

/// Makes the file `at` and opens it. Others may do so too.
pub fn only_ours(at: &Path) -> File {
    File::create_new(at).expect("a new file")
}

pub(super) fn hide_dotted(at: &Path) {
    let name = at.file_name().unwrap_or_default().as_encoded_bytes();
    assert!(name.starts_with(b"."), "only a dot hides a file");
}

/// macOS alone has the program or, where another system has one too, takes that name.
pub(super) fn mark(at: &Path) -> bool {
    let Ok(tool) = Tools::system().tool("xattr") else {
        return false;
    };
    let mark = "0083;5f5e1000;Browser;";
    let tool = tool.args(["-w", "com.apple.quarantine", mark]).arg(at);
    tool.run().is_ok_and(|answer| answer.ok())
}

pub(super) fn make_pipe(at: &Path) -> bool {
    let tool = Tools::system().tool("mkfifo").expect("mkfifo");
    tool.arg(at).run().expect("a pipe").ok()
}

pub(super) fn end_signal(number: u32) -> bool {
    let shell = Tools::system().tool("sh").expect("a shell");
    let kill = shell.args(["-c", "kill -TERM \"$0\"", &number.to_string()]);
    let answer = kill.run().expect("the shell runs");
    assert!(answer.ok(), "{}", answer.complaint);
    true
}

/// A shell that everybody has, for a terminal.
pub fn shell() -> PathBuf {
    "/bin/sh".into()
}

/// How every program that runs was called. `None` where the system does not say soon.
pub fn command_lines() -> Option<Vec<String>> {
    let text = |line: &[u8]| String::from_utf8_lossy(line).replace('\0', " ");
    if let Ok(all) = std::fs::read_dir("/proc") {
        let lines = all.flatten().map(|it| it.path().join("cmdline"));
        let lines = lines.filter_map(|line| Some(text(&std::fs::read(line).ok()?)));
        return Some(lines.collect());
    }
    let list = Tools::system().tool("ps").expect("ps");
    let list = list.args(["-axww", "-o", "args="]).run().expect("a list");
    Some(list.text().lines().map(str::to_owned).collect())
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

/// A letter of the old Latin alphabet, which is half of one in ours.
pub(super) fn letter_alone() -> OsString {
    OsString::from_vec(vec![0xe9])
}

pub(super) fn make_junction(_: &Path, _: &Path) -> bool {
    false
}
