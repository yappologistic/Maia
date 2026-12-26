use std::io;
use std::path::Path;
use std::time::Duration;

use maia_base::own::desktop::Volume;
use maia_base::tool::Tools;

/// Whether what is mounted at `mount` is a part of the system.
pub(crate) fn is_system(mount: &Path) -> bool {
    !mount.starts_with("/Volumes")
}

/// Lets go of the whole disk, which macOS does only when nothing on it is in use.
pub(crate) fn eject(tools: &Tools, root: &Path) -> io::Result<()> {
    ask(tools, "eject", root)
}

pub(crate) fn unmount(tools: &Tools, root: &Path) -> io::Result<()> {
    ask(tools, "unmount", root)
}

fn ask(tools: &Tools, what: &str, root: &Path) -> io::Result<()> {
    let tool = tools.tool("diskutil")?.arg(what).arg(root);
    let answer = tool.timeout(Duration::from_secs(60)).run()?;
    if answer.ok() {
        return Ok(());
    }
    // It says so on either output, among the names of what was asked for.
    let said = format!("{}{}", answer.text(), answer.complaint);
    let is_busy = ["dissented", "in use", "at least one volume could not be"];
    if is_busy.iter().any(|words| said.contains(words)) {
        return Err(io::ErrorKind::ResourceBusy.into());
    }
    let last = said.lines().rfind(|line| !line.trim().is_empty());
    Err(io::Error::other(
        last.unwrap_or("diskutil failed").to_owned(),
    ))
}

/// Its name, or what the system calls the disk it is on.
pub(crate) fn label(volume: &Volume) -> String {
    match volume.name.as_str() {
        "" => volume
            .root
            .file_name()
            .map_or_else(|| "Disk".into(), |name| name.to_string_lossy().into_owned()),
        name => name.to_owned(),
    }
}
