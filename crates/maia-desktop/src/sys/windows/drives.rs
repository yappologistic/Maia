use std::io;
use std::path::Path;

use maia_base::own::desktop::{self, Volume};
use maia_base::tool::Tools;

/// Every drive has its letter for as long as it is there: nothing here is taken from a person's
/// folders while its disk stays.
pub(crate) fn is_system(_: &Path) -> bool {
    true
}

pub(crate) fn eject(tools: &Tools, root: &Path) -> io::Result<()> {
    tools.reach_the_system()?;
    desktop::eject(root)
}

/// Never asked for, see [`is_system`].
pub(crate) fn unmount(_: &Tools, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// `Photos (E:)`, as Windows writes it.
pub(crate) fn label(volume: &Volume) -> String {
    let letter = volume.root.display().to_string();
    let letter = letter.trim_end_matches('\\');
    // `\\server\share` is long, and starts with what matters least.
    let share = volume
        .name
        .strip_prefix(r"\\")
        .and_then(|name| name.split_once('\\'));
    match share {
        Some((server, share)) if volume.remote => format!("{share} on {server} ({letter})"),
        _ if !volume.name.is_empty() => format!("{} ({letter})", volume.name),
        _ if volume.remote => format!("Network Drive ({letter})"),
        _ if volume.removable => format!("Removable Disk ({letter})"),
        _ => format!("Local Disk ({letter})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_is_called_what_windows_calls_it() {
        let named = |name: &str, remote, removable| {
            label(&Volume {
                root: r"E:\".into(),
                name: name.into(),
                remote,
                removable,
                ..Volume::default()
            })
        };
        assert_eq!(named("Photos", false, true), "Photos (E:)");
        assert_eq!(named("", false, true), "Removable Disk (E:)");
        assert_eq!(named("", false, false), "Local Disk (E:)");
        assert_eq!(named(r"\\nas\media", true, false), "media on nas (E:)");
        assert_eq!(named("", true, false), "Network Drive (E:)");
    }
}
