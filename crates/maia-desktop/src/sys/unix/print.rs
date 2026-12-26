//! Printing with CUPS.

use std::path::PathBuf;
use std::time::Duration;

use maia_base::say;
use maia_base::tool::Tools;

use crate::send::print::Printers;

/// The most printers listed. A network that announces its printers may have many.
const MOST: usize = 200;

/// Whether CUPS is there to print with.
pub(crate) fn is_possible(tools: &Tools) -> bool {
    tools.have("lp") && tools.have("lpstat")
}

/// Asks CUPS for its printers. Blocks; a server on the network may take seconds.
pub(crate) fn printers(tools: &Tools) -> Printers {
    let ask = |option: &str| {
        let tool = tools.tool("lpstat").ok()?;
        let tool = tool.arg(option).env("LC_ALL", "C");
        let answer = tool.timeout(Duration::from_secs(10)).run().ok()?;
        answer.ok().then(|| answer.text())
    };
    read(
        &ask("-e").unwrap_or_default(),
        &ask("-d").unwrap_or_default(),
    )
}

/// `names` has a printer on each line, and complaints; `default` says "system default
/// destination: NAME" or that there is none.
fn read(names: &str, default: &str) -> Printers {
    let names = names.lines().map(str::trim);
    let names = names.filter(|name| !name.is_empty() && !name.contains(' '));
    let names: Vec<String> = names.take(MOST).map(str::to_owned).collect();
    let mut lines = default.lines();
    let default = lines.find_map(|line| line.trim().strip_prefix("system default destination:"));
    let default = default.and_then(|name| names.iter().position(|one| one == name.trim()));
    Printers { names, default }
}

/// Sends `files`, absolute paths, to `printer` and says how that went. Blocks.
pub(crate) fn send(
    tools: &Tools,
    printer: &str,
    copies: u32,
    files: &[PathBuf],
) -> Result<String, String> {
    let copies = copies.clamp(1, 99);
    let tool = tools.tool("lp").map_err(|error| say::error(&error))?;
    let tool = tool.args(["-d", printer, "-n", &copies.to_string(), "--"]);
    let tool = tool.args(files).env("LC_ALL", "C");
    let answer = tool.timeout(Duration::from_secs(60)).run();
    match answer.and_then(maia_base::tool::Answer::or_complaint) {
        Ok(_) if copies > 1 => Ok(format!("Sent {copies} copies to {printer}")),
        Ok(_) => Ok(format!("Sent to {printer}")),
        Err(error) => Err(format!("Couldn't print: {}", say::error(&error))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{calls, folder, stand_in};

    #[test]
    fn printers_are_read() {
        let names = "Office_Laser\nHP_ENVY\nPDF\n";
        let read_all = read(names, "system default destination: HP_ENVY\n");
        assert_eq!(read_all.names, ["Office_Laser", "HP_ENVY", "PDF"]);
        assert_eq!(read_all.default, Some(1));
        assert_eq!(read(names, "no system default destination\n").default, None);
        assert_eq!(
            read("A\n", "system default destination: Gone\n").default,
            None
        );
        let complaint = read("lpstat: No destinations added.\n", "");
        assert_eq!(complaint, Printers::default());
    }

    #[test]
    fn files_go_to_the_printer() {
        let at = folder("print");
        let tools = Tools::stand_ins(&at);
        let lpstat = r#"[ "$LC_ALL" = C ] || exit 3
case "$1" in -e) echo A; echo B;; -d) echo 'system default destination: B';; esac"#;
        stand_in(&at, "lpstat", lpstat);
        assert!(!is_possible(&tools), "nothing to print with");
        stand_in(&at, "lp", "");
        assert!(is_possible(&tools));
        assert_eq!(printers(&tools).default, Some(1));
        calls(&at);
        let files = ["/x/a b.pdf".into(), "/x/c.png".into()];
        assert_eq!(send(&tools, "B", 2, &files).unwrap(), "Sent 2 copies to B");
        assert_eq!(calls(&at), ["lp -d B -n 2 -- /x/a b.pdf /x/c.png"]);
        stand_in(&at, "lp", "echo 'lp: gone' >&2; exit 1");
        assert!(send(&tools, "B", 1, &files).unwrap_err().contains("gone"));
    }
}
