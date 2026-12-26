//! A computer with drives that are not there, for pictures and tests.

use std::fmt::Write;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::places::volumes::Rooms;

/// Drives: device, disk, name, file system, bytes, whether it comes out, and its folder.
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    u64,
    bool,
    &'static str,
);

const GB: u64 = 1_000_000_000;
const DRIVES: &[Row] = &[
    ("nvme0n1", "", "", "", 1000 * GB, false, ""),
    ("nvme0n1p1", "nvme0n1", "", "vfat", GB, false, "/boot"),
    ("nvme0n1p2", "nvme0n1", "", "btrfs", 999 * GB, false, "/"),
    ("sda", "", "", "", 2000 * GB, false, ""),
    (
        "sda1",
        "sda",
        "Archive",
        "ext4",
        1999 * GB,
        false,
        "/mnt/archive",
    ),
    ("sda2", "sda", "Old Windows", "ntfs", 250 * GB, false, ""),
    ("sdb", "", "", "", 31 * GB, true, ""),
    (
        "sdb1",
        "sdb",
        "Trip to Norway",
        "exfat",
        30 * GB,
        true,
        "/run/media/ada/Trip to Norway",
    ),
    ("sdc", "", "", "", 128 * GB, true, ""),
    ("sdc1", "sdc", "", "crypto_LUKS", 128 * GB, true, ""),
];
const ROOMS: &[(&str, [u64; 2])] = &[
    ("/", [999 * GB, 412 * GB]),
    ("/mnt/archive", [1967 * GB, 260 * GB]),
    ("/run/media/ada/Trip to Norway", [30 * GB, GB]),
    ("/home/ada/Studio", [4000 * GB, 2310 * GB]),
];

/// Writes what the kernel says of these drives below `kernel`, and an `lsblk` in `tools`.
pub fn drives(kernel: &Path, tools: &Path) -> io::Result<()> {
    let mut rows = String::new();
    let mut mounts = String::new();
    for (at, (device, disk, label, system, size, out, folder)) in DRIVES.iter().enumerate() {
        let kind = if disk.is_empty() { "disk" } else { "part" };
        let out = u8::from(*out);
        let _ = writeln!(
            rows,
            "PATH=\"/dev/{device}\" PKNAME=\"{disk}\" LABEL=\"{label}\" FSTYPE=\"{system}\" \
             SIZE=\"{size}\" RM=\"{out}\" HOTPLUG=\"{out}\" TYPE=\"{kind}\" MODEL=\"{}\" \
             MOUNTPOINTS=\"{folder}\"",
            match *device {
                "sdb" => "SanDisk Ultra",
                "sdc" => "Samsung T7",
                _ => "",
            }
        );
        if !folder.is_empty() {
            let folder = folder.replace(' ', "\\040");
            let _ = writeln!(
                mounts,
                "{} 1 8:{at} / {folder} rw - {system} /dev/{device} rw",
                30 + at
            );
        }
    }
    mounts += "60 1 0:70 / /home/ada/Studio rw - nfs4 studio:/work rw\n";
    for folder in [kernel, tools] {
        fs::create_dir_all(folder)?;
    }
    fs::write(kernel.join("mountinfo"), mounts)?;
    fs::write(tools.join("rows"), rows)?;
    program(tools, "lsblk", "exec cat \"$T/rows\"")
}

/// A program in `tools`, which is `$T` to it.
fn program(tools: &Path, name: &str, script: &str) -> io::Result<()> {
    let path = tools.join(name);
    let script = format!("#!/bin/sh\nT='{}'\n{script}\n", tools.display());
    fs::write(&path, script)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
}

/// What GVFS says and asks here. The share on `nas` wants a password and `studio` was never seen
/// before; both are the folder `shares` beside `tools` once they are open. `mounts` has what is.
const GIO: &str = r#"
line() { echo "Mount(0): $1 -> $2" >> "$T/mounts"; }
no() { echo "gio: $1: $2" >&2; exit 2; }
case "$1 $2" in
"mount -l") cat "$T/plugged" "$T/mounts" 2>/dev/null; exit 0 ;;
"mount -u") grep -vF "$3" "$T/mounts" > "$T/left"; mv "$T/left" "$T/mounts" ;;
"info -a")
  for last; do :; done
  grep -qF -- "-> ${last%/}" "$T/mounts" 2>/dev/null || exit 1
  case "$last" in *Pixel*) at=Pixel ;; *nas*) at=nas ;; *) at=studio ;; esac
  mkdir -p "$T/../shares/$at"; echo "local path: $(cd "$T/../shares/$at" && pwd)" ;;
*)
  for last; do :; done
  case "$last" in
  *nas*) if [ "$2" != -a ]; then
      printf 'Authentication Required\nEnter password for media on nas:\n'
      printf 'User [me]: '; read user; printf 'Domain [WORKGROUP]: '; read domain
      printf 'Password: '; read password; echo
      if [ "$user/$password" != "anna/open sesame" ]; then printf 'Password: '; read password; exit 2; fi
    fi
    line "media on nas" "$last" ;;
  *studio*) printf 'Identity Verification Failed\nThe server “studio” was never seen before. Its key is SHA256:4Tn2kPq0vW.\n[1] Log In Anyway\n[2] Cancel Login\nChoice: '
    read choice; echo
    [ "$choice" = 1 ] || no "$last" "Login dialog cancelled"
    line "studio" "$last" ;;
  *Pixel*) line "Pixel 7" "$last" ;;
  *) no "$last" "Connection refused" ;;
  esac ;;
esac"#;

/// Puts a phone on the USB and gives the servers above a `gio` in `tools`.
pub fn shares(tools: &Path) -> io::Result<()> {
    let phone = "Volume(0): Pixel 7\n  activation_root=mtp://Google_Pixel_7/\n";
    fs::create_dir_all(tools)?;
    fs::write(tools.join("plugged"), phone)?;
    program(tools, "gio", GIO)
}

/// Says how full they are.
pub fn rooms(rooms: &Rooms) {
    for (folder, room) in ROOMS {
        rooms.pretend(Path::new(folder), *room);
    }
}
