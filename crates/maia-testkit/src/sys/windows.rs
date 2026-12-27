//! Only an `.exe` is a program. One is made that gives the script beside it to the shell of Git, or
//! starts the program that a list beside it names.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{OpenOptionsExt, symlink_dir, symlink_file};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use maia_base::tool::Tools;

/// Its source.
const RUNNER: &str = include_str!("windows/runner.rs");

pub(super) fn write_program(folder: &Path, name: &str, script: &str) -> PathBuf {
    // What the runner was given. The shell would take a command line apart in its own way.
    let script = format!("eval \"$STAND_IN\"\nunset STAND_IN\n{script}\n");
    std::fs::write(folder.join(format!("{name}.sh")), script).expect("a script");
    let _ = std::fs::remove_file(folder.join(format!("{name}.lent")));
    copy_runner(folder, name)
}

fn copy_runner(folder: &Path, name: &str) -> PathBuf {
    let path = folder.join(format!("{name}.exe"));
    if !path.exists() {
        std::fs::copy(&*BUILT, &path).expect("a copy of the runner");
    }
    path
}

/// Whoever runs scripts there knows one by its first line; there is no permission for it.
pub(super) fn write_script(folder: &Path, name: &str, script: &str) -> PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).expect("a script");
    path
}

/// The runner starts the program itself: a shell between them would take far longer than most
/// programs do.
pub(super) fn link_program(folder: &Path, name: &str, real: &Path, variables: &[(&str, &OsStr)]) {
    let mut lent = format!("{}\n", real.to_str().expect("a path that is text"));
    for (name, value) in variables {
        lent.extend([name, "=", value.to_str().expect("a text"), "\n"]);
    }
    std::fs::write(folder.join(format!("{name}.lent")), lent).expect("a file");
    copy_runner(folder, name);
}

pub(super) fn make_link(to: &Path, at: &Path) -> bool {
    // A link is taken as it is written, where `/` is a letter like others, and knows whether it
    // leads to a folder.
    let to: PathBuf = to.components().collect();
    let real = at.parent().unwrap_or(at).join(&to);
    let _ = std::fs::remove_file(at).or_else(|_| std::fs::remove_dir(at));
    let made = if real.is_dir() {
        symlink_dir(to, at)
    } else {
        symlink_file(to, at)
    };
    // Where Windows is only played, it is said to be made and is not.
    made.is_ok() && at.symlink_metadata().is_ok()
}

/// A shell for a terminal: the one that stand-ins are run by, or else that of the system.
pub fn shell() -> PathBuf {
    static FOUND: LazyLock<PathBuf> = LazyLock::new(|| {
        let tools = Tools::system();
        let found = tools.find("sh").or_else(|| tools.find("cmd"));
        found.expect("a shell")
    });
    FOUND.clone()
}

/// How every program that runs was called. `None` where the system does not say soon.
pub fn command_lines() -> Option<Vec<String>> {
    None
}

/// Makes the file `at` and opens it so that nobody else can, nor remove it, while it is.
pub fn only_ours(at: &Path) -> File {
    let mut looks = OpenOptions::new();
    looks.write(true).create_new(true).share_mode(0);
    looks.open(at).expect("a new file")
}

pub(super) fn hide_dotted(at: &Path) {
    let mark = Tools::system().tool("attrib").expect("attrib");
    let at: PathBuf = at.components().collect();
    let done = mark.arg("+h").arg(at).run().expect("a mark");
    assert!(done.ok(), "{done:?}");
}

pub(super) fn mark(at: &Path) -> bool {
    let mut stream = at.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n").is_ok()
}

pub(super) fn end_signal(_: u32) -> bool {
    false
}

pub(super) fn make_pipe(_: &Path) -> bool {
    false
}

/// For the shell, about the program numbered `$0`.
pub(super) const IS_THERE: &str = "kill -0 \"$0\"";

/// Whether only the person can read what is there, where that is a matter of its permissions. Here
/// it is one of the folder it is in.
pub fn is_private(path: &Path) -> bool {
    path.exists()
}

/// The path without links in it, and without the `\\?\` that few programs take.
pub(crate) fn real_path(path: &Path) -> PathBuf {
    let path = path.canonicalize().expect("a real path");
    let plain = path.to_str().and_then(|path| path.strip_prefix(r"\\?\"));
    plain.map(PathBuf::from).unwrap_or(path)
}

/// The runner. The first test that needs it builds it beside the tests, for all that come after:
/// `rustc` is there whenever tests are run from source.
static BUILT: LazyLock<PathBuf> = LazyLock::new(|| {
    let mut print = DefaultHasher::new();
    RUNNER.hash(&mut print);
    let tests = std::env::current_exe().expect("the tests are a program");
    let built = tests.with_file_name(format!("stand-in-{:x}.exe", print.finish()));
    if built.exists() {
        return built;
    }
    let source = tests.with_file_name(format!("stand-in-{}.rs", std::process::id()));
    let program = source.with_extension("exe");
    std::fs::write(&source, RUNNER).expect("a source file");
    let rustc = Tools::system().tool("rustc").expect("rustc on PATH");
    let answer = rustc
        .args(["--edition=2024", "-Copt-level=s", "-Cstrip=symbols", "-o"])
        .args([&program, &source])
        .timeout(Duration::from_mins(2))
        .run()
        .expect("rustc runs");
    assert!(answer.ok(), "{}", answer.complaint);
    let _ = std::fs::remove_file(source);
    // Other tests may have been at it too.
    if std::fs::rename(&program, &built).is_err() && !built.exists() {
        return program;
    }
    built
});

/// The first half of a letter that takes two.
pub(super) fn letter_alone() -> OsString {
    OsString::from_wide(&[0xd800])
}

pub(super) fn make_junction(to: &Path, at: &Path) -> bool {
    // It is a word of the shell and no program.
    let words = ["/d", "/c", "mklink", "/j"].map(OsStr::new);
    let shell = Tools::system()
        .tool("cmd")
        .expect("the shell of the system");
    let shell = shell.args(words).args([at.as_os_str(), to.as_os_str()]);
    shell.run().is_ok_and(|answer| answer.ok())
}
