//! What the person's own rights do not allow: one command of the system's own, through polkit's
//! `pkexec`, which asks for the password in the desktop's own dialog. Maia itself never runs as
//! root.

use std::ffi::OsString;
use std::time::Duration;

use maia_base::say;
use maia_base::tool::{Tool, Tools};
use maia_base::work::Cancel;

/// Runs one program of the system as root and waits for it; the error is what it said last, or
/// that the password was not given. Neither it nor `pkexec` is looked for on `PATH`.
pub(crate) fn run_as_root(
    tools: &Tools,
    program: &str,
    arguments: &[OsString],
    cancel: &Cancel,
) -> Result<(), String> {
    /// The password dialog waits for as long as the person does.
    const LONGEST: Duration = Duration::from_hours(24);
    let pkexec = tools.find_trusted("pkexec");
    let pkexec = pkexec.ok_or("Administrator access needs pkexec")?;
    let program = tools
        .find_trusted(program)
        .ok_or_else(|| format!("{program} is not among the system's programs"))?;
    let answer = Tool::program(&pkexec)
        .and_then(|tool| {
            let tool = tool.arg(program).args(arguments);
            tool.timeout(LONGEST).cancel(cancel).run()
        })
        .map_err(|error| say::error(&error))?;
    match answer.status.code() {
        // The dialog was closed, or the rules of this computer say no.
        Some(126 | 127) => Err("Administrator access was not given".into()),
        _ => match answer.or_complaint() {
            Ok(_) => Ok(()),
            Err(error) => Err(say::error(&error)),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::sys::testing::{calls, stand_in};
    use crate::testing::folder;

    #[test]
    fn refusals_and_complaints_are_told() {
        let at = folder("admin-errors");
        stand_in(&at, "pkexec", r#"p=$1; shift; exec "$p" "$@""#);
        stand_in(&at, "rpm", "echo 'rpm: no room' >&2; exit 1");
        let tools = Tools::stand_ins(&at);
        let run = || run_as_root(&tools, "rpm", &["-U".into(), "a b".into()], &Cancel::new());
        let said = || run().unwrap_err();
        assert!(said().contains("no room"));
        assert!(calls(&at).contains(&"rpm -U a b".to_owned()));
        stand_in(&at, "rpm", "");
        assert_eq!(run(), Ok(()));
        stand_in(&at, "pkexec", "exit 126");
        assert_eq!(said(), "Administrator access was not given");
        fs::remove_file(at.join("rpm")).unwrap();
        assert!(said().contains("rpm is not among"));
        fs::remove_file(at.join("pkexec")).unwrap();
        assert!(said().contains("needs pkexec"));
    }
}
