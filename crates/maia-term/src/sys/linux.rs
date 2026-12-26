use crate::Program;

/// The person's shell.
pub(crate) fn shell() -> Program {
    Program::new(super::unix::named(std::env::var_os("SHELL")))
}
