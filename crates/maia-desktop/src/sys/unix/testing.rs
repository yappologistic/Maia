//! Stand-ins for the programs that Maia calls.

use std::fs;
use std::path::Path;

use maia_base::tool::Tools;

use crate::testing::put;

/// A program in `folder` that writes its arguments to `calls` there, then runs `body`, in which
/// `$D` is the folder.
pub(crate) fn stand_in(folder: &Path, name: &str, body: &str) {
    let path = folder.join(name);
    let script = format!(
        "#!/bin/sh\nD=\"${{0%/*}}\"\n{{ printf %s {name}; for a; do printf ' %s' \"$a\"; done; echo; }} >> \"$D/calls\"\n{body}\n"
    );
    // A file that we wrote ourselves is refused as "busy" while the child of another test, just
    // born, still has it open. One that a program wrote is not.
    let text = folder.join(format!("{name}.text"));
    put(&text, script);
    let install = Tools::system().tool("install").unwrap().args(["-m", "755"]);
    assert!(install.arg(&text).arg(&path).run().unwrap().ok());
    fs::remove_file(text).unwrap();
}

/// The calls the stand-ins in `folder` got since this was last asked, a line each. The file
/// stays, for a stand-in may be writing to it right now.
pub(crate) fn calls(folder: &Path) -> Vec<String> {
    let said = fs::read_to_string(folder.join("calls")).unwrap_or_default();
    let place = folder.join("calls.seen");
    let seen = fs::read_to_string(&place).map_or(0, |seen| seen.parse().unwrap());
    let end = said.rfind('\n').map_or(0, |end| end + 1);
    fs::write(place, end.to_string()).unwrap();
    let new = said.get(seen..end).unwrap_or_default();
    new.lines().map(str::to_owned).collect()
}
