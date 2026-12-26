//! Takes away from a program what it has no use for, before it starts, with the sandbox of the
//! system: it cannot reach the network, and changes files only where its result goes.

use std::fmt::Write;
use std::io;
use std::path::Path;
use std::process::Command;

use super::super::Sockets;

const SANDBOX: &str = "/usr/bin/sandbox-exec";
/// Quick Look has a sandbox of its own, and does not start inside another one.
const SHUTS_ITSELF_IN: &str = "/usr/bin/qlmanage";

/// Has `command` run with nothing to change but `writable`, which are folders that exist, and
/// nobody to talk to but `sockets`. A program that shuts itself in is left alone.
#[expect(
    clippy::disallowed_methods,
    reason = "it wraps a command that was made the usual way"
)]
pub(crate) fn confine(
    command: &mut Command,
    writable: &[&Path],
    sockets: Sockets,
) -> io::Result<()> {
    if command.get_program() == SHUTS_ITSELF_IN {
        return Ok(());
    }
    let mut rules = String::from(
        "(version 1)\n(allow default)\n(deny network*)\n(deny file-write*)\n\
         (allow file-write* (subpath \"/dev\"))\n",
    );
    if sockets != Sockets::None {
        rules.push_str("(allow network* (local unix))\n(allow network* (remote unix))\n");
    }
    let mut confined = Command::new(SANDBOX);
    for (at, folder) in writable.iter().enumerate() {
        // The rules are about real paths, and /tmp and /var are links here.
        let mut folder = std::ffi::OsString::from(folder.canonicalize()?);
        // Given apart from the rules, so that no name is taken for one.
        writeln!(rules, "(allow file-write* (subpath (param \"W{at}\")))")
            .map_err(io::Error::other)?;
        let mut named = std::ffi::OsString::from(format!("W{at}="));
        named.push(std::mem::take(&mut folder));
        confined.arg("-D").arg(named);
    }
    confined.arg("-p").arg(rules);
    confined.arg(command.get_program()).args(command.get_args());
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => confined.env(name, value),
            None => confined.env_remove(name),
        };
    }
    if let Some(folder) = command.get_current_dir() {
        confined.current_dir(folder);
    }
    *command = confined;
    Ok(())
}

/// Whether a program can be kept from changing files.
#[cfg(test)]
pub(crate) fn keeps_files() -> bool {
    true
}
