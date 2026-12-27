//! The list of mounts as Linux writes it.

use std::path::{Path, PathBuf};

use super::Mount;
use crate::names;

/// A table is read this far; a line has some hundred bytes.
pub(super) const LONGEST: u64 = 16 << 20;

/// Network file systems a person mounts on purpose, which are listed with the disks. rclone is how
/// Google Drive or an S3 bucket end up in a folder.
const SHOWN_NETWORK: [&str; 7] = [
    "fuse.sshfs",
    "fuse.rclone",
    "cifs",
    "smb3",
    "nfs",
    "nfs4",
    "davfs",
];
/// Everything that goes over a network, or may: what the system mounts there once it is asked for
/// is not known before.
const NETWORK: [&str; 19] = [
    "autofs",
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "smbfs",
    "fuse.sshfs",
    "sshfs",
    "fuse.rclone",
    "davfs",
    "fuse.davfs2",
    "9p",
    "afs",
    "ceph",
    "glusterfs",
    "fuse.glusterfs",
    "fuse.gvfsd-fuse",
    "fuse.smbnetfs",
    "fuse.s3fs",
];
/// Where mounted disks are the system's own business.
const SYSTEM: [&str; 14] = [
    "/boot",
    "/efi",
    "/var",
    "/snap",
    "/.snapshots",
    "/srv",
    "/opt",
    "/usr",
    "/root",
    "/etc",
    "/nix",
    "/gnu",
    "/ostree",
    "/sysroot",
];
/// Where a mounted disk is always a person's.
const PERSONAL: [&str; 3] = ["/run/media", "/media", "/mnt"];

/// Every mount in the text of a table.
pub(super) fn read(text: &[u8]) -> Vec<Mount> {
    text.split(|&byte| byte == b'\n')
        .filter_map(mount)
        .collect()
}

/// One line: `36 35 98:0 /part /mnt rw,noatime master:1 - ext4 /dev/root rw`. How many fields
/// there are before the dash differs.
fn mount(line: &[u8]) -> Option<Mount> {
    let mut fields = line.split(|&byte| byte == b' ').skip(2);
    let (number, root, path) = (fields.next()?, fields.next()?, fields.next()?);
    let mut fields = fields.skip_while(|field| *field != b"-").skip(1);
    let (kind, device) = (fields.next()?, fields.next()?);
    let root = unescape(root);
    let options = fields.next().unwrap_or_default();
    // A volume of btrfs is a part of it that is mounted on its own.
    let volume = options
        .split(|&byte| byte == b',')
        .find_map(|option| option.strip_prefix(b"subvol="));
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let mut mount = Mount {
        device: text(&unescape(device)),
        path: names::from_bytes(unescape(path)).into(),
        kind: text(kind),
        is_whole: root == b"/" || volume.is_some_and(|volume| unescape(volume) == root),
        number: text(number),
        root: PathBuf::from(names::from_bytes(root)),
        ..Mount::default()
    };
    mount.is_remote = NETWORK.contains(&mount.kind.as_str());
    mount.is_disk = mount.device.starts_with("/dev/");
    mount.is_drive = is_drive(&mount);
    Some(mount)
}

fn is_drive(mount: &Mount) -> bool {
    let below = |folders: &[&str]| folders.iter().any(|folder| mount.path.starts_with(folder));
    let is_share = SHOWN_NETWORK.contains(&mount.kind.as_str());
    // Packed programs are mounted in this form, and nobody keeps files in it.
    let is_packed = mount.kind == "squashfs" && !below(&["/run/media", "/media"]);
    let is_own =
        mount.is_whole && !is_packed && (mount.is_disk && !below(&SYSTEM) || below(&PERSONAL));
    mount.path == Path::new("/") || is_share || is_own
}

/// The table has blanks and backslashes as three octal digits.
fn unescape(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        let digits = after.first_chunk::<3>().filter(|_| byte == b'\\');
        let value = digits
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        if value.is_some() {
            rest = after.get(3..).unwrap_or_default();
        }
        out.push(value.unwrap_or(byte));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mounts::{drives, holding};

    fn places(mounts: &[Mount]) -> Vec<String> {
        let path = |mount: &Mount| mount.path.display().to_string();
        mounts.iter().map(path).collect()
    }

    #[test]
    fn blanks_and_backslashes_come_back() {
        assert_eq!(unescape(b"/media/a\\040b\\134c\\9"), b"/media/a b\\c\\9");
    }

    #[test]
    fn a_person_sees_their_drives_and_not_the_systems() {
        let shown = drives(read(
            b"\
28 1 0:20 /@ / rw shared:1 - btrfs /dev/sda2 rw,space_cache=v2,subvolid=256,subvol=/@
29 28 0:20 /@home /home rw shared:2 - btrfs /dev/sda2 rw,subvolid=257,subvol=/@home
30 28 8:1 / /boot/efi rw shared:3 - vfat /dev/sda1 rw
31 28 8:3 / /varied rw - ext4 /dev/sda3 rw
32 28 0:5 / /proc rw - proc proc rw
33 28 8:17 / /run/media/ann/My\\040Stick\\134 rw shared:4 master:2 - vfat /dev/sdb1 rw
34 28 8:17 / /run/media/ann/My\\040Stick\\134 rw - vfat /dev/sdb1 rw
35 28 0:50 / /home/ann/far rw - fuse.sshfs ann@host:/srv rw
36 28 0:51 / /mnt/ram rw - tmpfs tmpfs rw
broken
",
        ));
        let stick = "/run/media/ann/My Stick\\";
        assert_eq!(
            places(&shown),
            ["/", "/home", "/varied", stick, "/home/ann/far", "/mnt/ram"]
        );
        let on = |path: &str| holding(&shown, Path::new(path)).unwrap();
        assert_eq!(on("/home/ann/far/x").kind, "fuse.sshfs");
        assert_eq!(on("/homes").path, Path::new("/"));
    }

    #[test]
    fn what_is_mounted_over_another_hides_it() {
        let shown = drives(read(
            b"\
28 1 8:2 / / rw - ext4 /dev/sda2 rw
29 28 0:40 / /mnt/nas rw - autofs systemd-1 rw
30 29 0:50 / /mnt/nas rw - cifs //nas/all rw
31 28 0:41 / /mnt/far rw - autofs systemd-1 rw
",
        ));
        assert_eq!(places(&shown), ["/", "/mnt/nas", "/mnt/far"]);
        assert_eq!(shown[1].kind, "cifs");
        let table = [0, 29, 30].map(|_| shown[0].clone());
        let mut hidden = table.to_vec();
        hidden[2].kind = "last".into();
        assert_eq!(holding(&hidden, Path::new("/x")).unwrap().kind, "last");
        assert!(shown[2].is_remote, "asking for it may ask a server");
    }

    #[test]
    fn a_folder_that_appears_in_a_second_place_is_no_drive() {
        let shown = drives(read(
            b"\
28 1 0:20 /@/root / rw - overlay overlay rw
29 28 0:21 /@home /home rw - btrfs /dev/sda2 rw,subvol=/@home
30 28 0:21 /@home/ann/.config /home/ann/.config rw - btrfs /dev/sda2 rw,subvol=/@home
31 28 8:3 /ann/.local /home/ann/.local rw - ext4 /dev/sda3 rw
32 28 8:3 /volumes/db /mnt/db rw - ext4 /dev/sda3 rw
33 28 8:4 / /data rw - ext4 /dev/sda4 rw
34 28 8:4 / /mnt/data rw - ext4 /dev/sda4 rw
35 28 8:5 /etc/hosts /etc/hosts rw - ext4 /dev/sda5 rw
36 28 7:1 / /mnt/tools ro - squashfs /dev/loop1 ro
37 28 7:2 / /run/media/ann/Disc ro - squashfs /dev/loop2 ro
",
        ));
        assert_eq!(
            places(&shown),
            ["/", "/home", "/data", "/run/media/ann/Disc"]
        );
    }
}
