use std::io::ErrorKind;
use std::path::PathBuf;

use maia_base::own::desktop::{Volume, volumes};
use maia_base::say;
use maia_base::tool::Tools;

use super::system;
use crate::drives::{Act, Disk, Drive, Encryption, IN_USE};
use crate::place::Kernel;

pub(crate) use system::drives::is_system;

/// The drives as the system lists them. It mounts and unlocks what is plugged in itself.
#[derive(Clone, Debug)]
pub(crate) struct Means {
    tools: Tools,
    is_stand_in: bool,
}

impl Means {
    pub(crate) fn new(tools: Tools, _: String, kernel: &Kernel) -> Self {
        Self {
            tools,
            is_stand_in: *kernel != Kernel::system(),
        }
    }

    pub(crate) fn list(&self) -> Vec<Drive> {
        if self.is_stand_in {
            return Vec::new();
        }
        volumes().into_iter().map(drive).collect()
    }

    /// Does `act`, which is one of those that the drive is offered.
    pub(crate) fn act(&self, drive: &Drive, act: &Act) -> Result<Option<PathBuf>, String> {
        let root = drive.mounts.first().ok_or("It is gone")?;
        let done = match act {
            Act::Eject => system::drives::eject(&self.tools, root),
            Act::Unmount => system::drives::unmount(&self.tools, root),
            Act::Mount | Act::Lock | Act::Unlock(_) | Act::Format(..) => {
                Err(ErrorKind::Unsupported.into())
            }
        };
        done.map(|()| None).map_err(|why| match why.kind() {
            ErrorKind::ResourceBusy => IN_USE.into(),
            _ => say::error(&why),
        })
    }
}

fn drive(volume: Volume) -> Drive {
    // A share is on no disk of this computer. It is on one of its own, so that nothing done with
    // it is about another.
    let disk = if volume.disk.is_empty() {
        volume.root.display().to_string()
    } else {
        volume.disk.clone()
    };
    Drive {
        device: volume.root.display().to_string(),
        disk: Disk {
            device: disk,
            size: volume.size,
            model: volume.model.clone(),
            external: volume.removable,
            ..Disk::default()
        },
        label: system::drives::label(&volume),
        filesystem: volume.filesystem,
        size: volume.size,
        removable: volume.removable,
        encryption: Encryption::None,
        mounts: vec![volume.root],
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn the_drives_of_this_computer_are_there_and_that_of_the_system_stays() {
        let means = |kernel: Kernel| {
            let tools = Tools::stand_ins(Path::new("none"));
            Means::new(tools, String::new(), &kernel)
        };
        let drives = means(Kernel::system()).list();
        let own = std::env::current_exe().unwrap();
        let is_own = |drive: &&Drive| drive.mounts.iter().any(|mount| own.starts_with(mount));
        let drive = drives.iter().find(is_own).unwrap();
        assert!(drive.is_mounted() && !drive.label.is_empty() && !drive.can_unmount());
        assert!(!drive.is_offered() && !drive.can_lock());
        assert_eq!(means(Kernel::stand_in(Path::new("x"))).list(), []);
    }

    #[test]
    fn what_is_on_one_disk_goes_together_and_a_share_is_alone() {
        let volume = |root: &str, disk: &str| Volume {
            root: root.into(),
            disk: disk.into(),
            ..Volume::default()
        };
        let [a, b, share] = [("a", "7:1"), ("b", "7:1"), ("c", "")]
            .map(|(root, disk)| drive(volume(root, disk)).disk.device);
        assert!(a == b && share == "c");
    }
}
