use std::env;

use crate::Program;

/// The person's shell. Nothing has read the settings of the person before it, as a desktop on Linux
/// does when it starts, so it does so itself. That goes for the language too, without which
/// programs take every letter for a byte.
pub(crate) fn shell() -> Program {
    let shell = Program::new(super::unix::named(env::var_os("SHELL"))).args(["-l"]);
    let is_set = |name| env::var_os(name).is_some_and(|value| !value.is_empty());
    if ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().any(is_set) {
        shell
    } else {
        shell.env("LANG", "en_US.UTF-8")
    }
}
