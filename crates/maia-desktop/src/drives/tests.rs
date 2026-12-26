use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::dbus::testing::{PrivateBus, calls, folder, put, stand_in, until};
use crate::dbus::{Answer, Kind, Ownership, Value};
use act::{is_wrong_passphrase, reason};
use read::Mount;

fn parse(text: &str) -> Vec<Drive> {
    read::parse(text, &[], &|_, _| String::new())
}

fn get<'a>(drives: &'a [Drive], device: &str) -> &'a Drive {
    drives.iter().find(|drive| drive.device == device).unwrap()
}

/// A row the way lsblk prints it.
fn row(values: &str) -> String {
    let pair = |pair: &str| pair.replacen('=', "=\"", 1) + "\" ";
    values.split(' ').map(pair).collect::<String>() + "\n"
}

const MIXED: &str = r#"PATH="/dev/sda" PKNAME="" LABEL="" FSTYPE="" SIZE="500107862016" RM="0" HOTPLUG="1" TYPE="disk" MOUNTPOINTS=""
PATH="/dev/sda1" PKNAME="sda" LABEL="" FSTYPE="vfat" SIZE="4294967296" RM="0" HOTPLUG="1" TYPE="part" MOUNTPOINTS="/boot"
PATH="/dev/sda2" PKNAME="sda" LABEL="" FSTYPE="btrfs" SIZE="495810760704" RM="0" HOTPLUG="1" TYPE="part" MOUNTPOINTS="/var/tmp\x0a/home\x0a/"
PATH="/dev/zram0" PKNAME="" LABEL="zram0" FSTYPE="swap" SIZE="33488371712" RM="0" HOTPLUG="0" TYPE="disk" MOUNTPOINTS="[SWAP]"
PATH="/dev/nvme0n1p1" PKNAME="nvme0n1" LABEL="" FSTYPE="vfat" SIZE="104857600" RM="0" HOTPLUG="0" TYPE="part" MOUNTPOINTS=""
PATH="/dev/nvme0n1p2" PKNAME="nvme0n1" LABEL="" FSTYPE="" SIZE="16777216" RM="0" HOTPLUG="0" TYPE="part" MOUNTPOINTS=""
PATH="/dev/nvme0n1p3" PKNAME="nvme0n1" LABEL="" FSTYPE="ntfs" SIZE="680705130496" RM="0" HOTPLUG="0" TYPE="part" MOUNTPOINTS=""
PATH="/dev/nvme0n1p5" PKNAME="nvme0n1" LABEL="New Volume" FSTYPE="ntfs" SIZE="336961994752" RM="0" HOTPLUG="0" TYPE="part" MOUNTPOINTS=""
PATH="/dev/sdb" PKNAME="" LABEL="" FSTYPE="" SIZE="31004295168" RM="1" HOTPLUG="1" TYPE="disk" MOUNTPOINTS=""
PATH="/dev/sdb1" PKNAME="sdb" LABEL="My \x22USB\x22 日本" FSTYPE="exfat" SIZE="31003246592" RM="1" HOTPLUG="1" TYPE="part" MOUNTPOINTS="/run/media/me/My \x22USB\x22 日本""#;

#[test]
fn what_lsblk_prints_becomes_drives() {
    let drives = parse(MIXED);
    let root = get(&drives, "/dev/sda2");
    assert_eq!(root.mounts, ["/var/tmp", "/home", "/"].map(PathBuf::from));
    assert!(
        !root.removable && !get(&drives, "/dev/sda1").removable,
        "the system never comes off"
    );
    assert!(!root.can_unmount());
    let stick = get(&drives, "/dev/sdb1");
    assert!(stick.removable && stick.is_mounted() && stick.can_unmount() && stick.can_format());
    assert_eq!(
        (stick.label.as_str(), stick.disk.device.as_str()),
        ("My \"USB\" 日本", "/dev/sdb")
    );
    assert_eq!(stick.disk.size, 31_004_295_168);
    assert_eq!(
        stick.mounts,
        [PathBuf::from("/run/media/me/My \"USB\" 日本")]
    );
    let offered = drives.iter().filter(|drive| drive.is_offered());
    let offered: Vec<&str> = offered.map(|drive| drive.device.as_str()).collect();
    assert_eq!(
        offered,
        ["/dev/nvme0n1p3", "/dev/nvme0n1p5"],
        "no EFI, no swap"
    );
    assert_eq!(get(&drives, "/dev/nvme0n1p5").title(), "New Volume");
    assert!(get(&drives, "/dev/nvme0n1p3").title().ends_with(" Volume"));
    assert_eq!(
        get(&drives, "/dev/nvme0n1p3").disk.device,
        "/dev/nvme0n1",
        "though it is not listed"
    );
    let folder = Path::new("/run/media/me/My \"USB\" 日本");
    assert_eq!(mounted_at(&drives, folder), Some(stick));
    let odd =
        "PATH=\"/dev/x\\x\" LABEL=\"\\xZZ é \\x\"\nnonsense\nPATH=\nPATH=\"/dev/a\" PKNAME=\"a\"\n";
    assert!(parse(odd).len() <= 2);
}

#[test]
fn encrypted_drives_are_locked_or_open() {
    let text = [
        "PATH=/dev/nvme0n1 PKNAME= FSTYPE= SIZE=1024209543168 TYPE=disk MOUNTPOINTS=",
        "PATH=/dev/nvme0n1p2 PKNAME=nvme0n1 FSTYPE=crypto_LUKS SIZE=807453851648 TYPE=part",
        "PATH=/dev/nvme0n1p3 PKNAME=nvme0n1 FSTYPE=crypto_LUKS SIZE=214748364800 TYPE=part",
        "PATH=/dev/mapper/luks-8c2b PKNAME=nvme0n1p2 FSTYPE=btrfs TYPE=crypt MOUNTPOINTS=/home\\x0a/",
        "PATH=/dev/sdv PKNAME= SIZE=536870912000 HOTPLUG=1 TYPE=disk",
        "PATH=/dev/sdv1 PKNAME=sdv FSTYPE=crypto_LUKS SIZE=536869863424 HOTPLUG=1 TYPE=part",
        "PATH=/dev/mapper/luks-3f6c PKNAME=sdv1 LABEL=Vault FSTYPE=ext4 TYPE=crypt MOUNTPOINTS=/run/media/me/Vault",
        "PATH=/dev/sdw PKNAME= SIZE=64023257088 RM=1 HOTPLUG=1 TYPE=disk",
        "PATH=/dev/sdw1 PKNAME=sdw LABEL=Diary FSTYPE=crypto_LUKS SIZE=64022208512 RM=1 TYPE=part",
    ];
    let drives = parse(&text.map(row).concat());
    let offered = drives.iter().filter(|drive| drive.is_offered());
    let offered: Vec<&str> = offered.map(|drive| drive.device.as_str()).collect();
    assert_eq!(
        offered,
        ["/dev/nvme0n1p3", "/dev/sdw1"],
        "neither open nor mounted ones"
    );
    assert_eq!(
        get(&drives, "/dev/nvme0n1p3").encryption,
        Encryption::Locked
    );
    assert_eq!(get(&drives, "/dev/nvme0n1p3").title(), "Encrypted 215 GB");
    assert_eq!(get(&drives, "/dev/sdw1").title(), "Diary");
    assert_eq!(get(&drives, "/dev/sdv1").encryption, Encryption::None);
    let vault = get(&drives, "/dev/mapper/luks-3f6c");
    assert_eq!(vault.encryption, Encryption::Inside("/dev/sdv1".into()));
    assert_eq!(vault.disk.device, "/dev/sdv");
    assert!(vault.removable && vault.can_lock());
    let root = get(&drives, "/dev/mapper/luks-8c2b");
    assert!(root.disk.device == "/dev/nvme0n1" && !root.removable && !root.can_lock());
}

#[test]
fn the_system_is_found_through_everything_it_lies_on() {
    // LVM inside of LUKS, on a disk that calls itself removable.
    let volumes = [
        "PATH=/dev/sda KNAME=sda PKNAME= RM=1 HOTPLUG=1 TRAN=usb TYPE=disk",
        "PATH=/dev/sda3 KNAME=sda3 PKNAME=sda FSTYPE=crypto_LUKS HOTPLUG=1 TYPE=part",
        "PATH=/dev/mapper/luks-1 KNAME=dm-0 PKNAME=sda3 FSTYPE=LVM2_member TYPE=crypt",
        "PATH=/dev/mapper/vg-root KNAME=dm-1 PKNAME=dm-0 FSTYPE=ext4 TYPE=lvm MOUNTPOINTS=/",
        "PATH=/dev/mapper/vg-data KNAME=dm-2 PKNAME=dm-0 FSTYPE=ext4 SIZE=9999999999 TYPE=lvm",
    ];
    let drives = parse(&volumes.map(row).concat());
    assert!(
        drives
            .iter()
            .all(|drive| !drive.removable && !drive.can_format()),
        "{drives:?}"
    );
    assert_eq!(get(&drives, "/dev/mapper/vg-data").disk.device, "/dev/sda");
    assert!(
        get(&drives, "/dev/mapper/vg-data").is_offered(),
        "volumes hold files too"
    );
    // A mirror lies on both disks, a btrfs on all with its number.
    let mirror = [
        "PATH=/dev/sda KNAME=sda PKNAME= RM=1 TYPE=disk",
        "PATH=/dev/md0 KNAME=md0 PKNAME=sda TYPE=raid1 MOUNTPOINTS=/",
        "PATH=/dev/sdb KNAME=sdb PKNAME= RM=1 TYPE=disk",
        "PATH=/dev/md0 KNAME=md0 PKNAME=sdb TYPE=raid1 MOUNTPOINTS=/",
        "PATH=/dev/sdc KNAME=sdc PKNAME= RM=1 FSTYPE=btrfs UUID=u1 TYPE=disk MOUNTPOINTS=/usr",
        "PATH=/dev/sdd KNAME=sdd PKNAME= RM=1 FSTYPE=btrfs UUID=u1 TYPE=disk",
        "PATH=/dev/sde KNAME=sde PKNAME= RM=1 FSTYPE=btrfs UUID=u2 TYPE=disk",
        "PATH=/dev/sdf KNAME=sdf PKNAME= RM=1 TYPE=disk MOUNTPOINTS=/run/archiso/bootmnt",
    ];
    let drives = parse(&mirror.map(row).concat());
    let removable = drives.iter().filter(|drive| drive.removable);
    let removable: Vec<&str> = removable.map(|drive| drive.device.as_str()).collect();
    assert_eq!(removable, ["/dev/sde"]);
    assert_eq!(
        drives
            .iter()
            .filter(|drive| drive.device == "/dev/md0")
            .count(),
        1
    );
    // lsblk knows nothing of pools.
    let pool = Mount::parse("30 1 0:27 / / rw - zfs rpool/root rw\n");
    let text = row("PATH=/dev/sda KNAME=sda PKNAME= RM=1 FSTYPE=zfs_member TYPE=disk");
    assert!(!read::parse(&text, &pool, &|_, _| String::new())[0].removable);
    assert!(read::parse(&text, &[], &|_, _| String::new())[0].removable);
    // Loops end.
    parse(
        &["PATH=/dev/a PKNAME=b", "PATH=/dev/b PKNAME=a TYPE=part"]
            .map(row)
            .concat(),
    );
}

#[test]
fn only_what_sits_in_a_port_can_be_erased() {
    let text = [
        "PATH=/dev/sda PKNAME= RM=0 HOTPLUG=1 TRAN=sata TYPE=disk",
        "PATH=/dev/sdb PKNAME= RM=0 HOTPLUG=1 TRAN=usb TYPE=disk",
        "PATH=/dev/mmcblk0 PKNAME= RM=0 HOTPLUG=1 TYPE=disk",
        "PATH=/dev/mmcblk1 PKNAME= RM=0 HOTPLUG=1 TYPE=disk",
    ];
    let types = |disk: &str, _: &str| {
        if disk == "mmcblk1" {
            "SD".into()
        } else {
            "MMC".into()
        }
    };
    let drives = read::parse(&text.map(row).concat(), &[], &types);
    let can: Vec<bool> = drives.iter().map(Drive::can_format).collect();
    assert_eq!(
        can,
        [false, true, false, true],
        "no disk inside, no chip on the board"
    );
}

#[test]
fn earlier_versions_of_lsblk_are_asked_for_less() {
    let at = folder("drives-old");
    let body = r#"case "$3" in *MOUNTPOINTS*|PATH*) echo "lsblk: unknown column" >&2; exit 1;; esac
echo 'NAME="/dev/sdb" KNAME="/dev/sdb" PKNAME="" SIZE="8" RM="1" TYPE="disk" MAJ:MIN="8:16" MOUNTPOINT=""'
echo 'NAME="/dev/sdb1" KNAME="/dev/sdb1" PKNAME="/dev/sdb" SIZE="7" RM="1" TYPE="part" MAJ:MIN="8:17" MOUNTPOINT="/mnt/a b"'"#;
    stand_in(&at, "lsblk", body);
    put(
        &at.join("mountinfo"),
        "36 35 8:17 / /mnt/a\\040b rw master:1 - vfat /dev/sdb1 rw\n37 35 8:17 /x /mnt/c rw - vfat /dev/sdb1 rw\nodd\n",
    );
    let drives = drives(&at, "").list();
    let stick = get(&drives, "/dev/sdb1");
    assert_eq!(stick.disk.device, "/dev/sdb");
    assert_eq!(stick.mounts, ["/mnt/a b", "/mnt/c"].map(PathBuf::from));
    assert_eq!(calls(&at).len(), 3);
}

/// Drives with stand-ins for their tools in `at`.
fn drives(at: &Path, bus: &str) -> Drives {
    Drives {
        tools: Tools::stand_ins(at),
        bus: bus.into(),
        sys: at.join("sys"),
        mountinfo: at.join("mountinfo"),
        busy: Arc::default(),
    }
}

#[test]
fn an_encrypted_drive_opens_with_its_passphrase() {
    let at = folder("drives-unlock");
    put(
        &at.join("rows"),
        [
            "PATH=/dev/sdv PKNAME= SIZE=536870912000 HOTPLUG=1 TYPE=disk",
            "PATH=/dev/sdv1 PKNAME=sdv FSTYPE=crypto_LUKS SIZE=536869863424 HOTPLUG=1 TYPE=part",
        ]
        .map(row)
        .concat(),
    );
    put(
        &at.join("inside"),
        row("PATH=/dev/mapper/luks-3f6c PKNAME=sdv1 LABEL=Vault FSTYPE=ext4 TYPE=crypt"),
    );
    stand_in(&at, "lsblk", "cat \"$D/rows\"");
    stand_in(
        &at,
        "udisksctl",
        r#"case "$1" in
  unlock)
    if [ "$(cat; echo .)" = "correct horse." ]; then cat "$D/inside" >> "$D/rows"; echo "Unlocked $3 as /dev/dm-0."
    else echo "Error unlocking $3: GDBus.Error:org.freedesktop.UDisks2.Error.Failed: Error unlocking $3: Failed to activate device: Operation not permitted" >&2; exit 1; fi ;;
  mount) echo "Mounted $3 at /run/media/me/Look at me." ;;
esac"#,
    );
    let system = drives(&at, "");
    let locked = get(&system.list(), "/dev/sdv1").clone();
    let unlock = |text: &str| system.act(&locked, &Act::Unlock(Secret::new(text.into())));
    assert_eq!(
        unlock("correct horse\n").unwrap_err(),
        WRONG_PASSPHRASE,
        "exactly as typed"
    );
    assert_eq!(unlock("battery staple").unwrap_err(), WRONG_PASSPHRASE);
    assert_eq!(system.list().len(), 2, "still locked");
    calls(&at);
    let mounted = Some(PathBuf::from("/run/media/me/Look at me"));
    assert_eq!(unlock("correct horse").unwrap(), mounted);
    let said = calls(&at);
    assert_eq!(
        said[0], "udisksctl unlock -b /dev/sdv1 --key-file /dev/stdin",
        "no passphrase"
    );
    assert_eq!(said[2], "udisksctl mount -b /dev/mapper/luks-3f6c");

    let vault = get(&system.list(), "/dev/mapper/luks-3f6c").clone();
    let done = |act: Act| {
        calls(&at);
        system.act(&vault, &act).unwrap();
        let said = calls(&at).into_iter();
        said.filter_map(|call| call.strip_prefix("udisksctl ").map(str::to_owned))
            .collect::<Vec<_>>()
    };
    assert_eq!(done(Act::Lock), ["lock -b /dev/sdv1"]);
    put(
        &at.join("mountinfo"),
        "36 35 0:40 / /run/media/me/Vault rw - ext4 /dev/mapper/luks-3f6c rw\n",
    );
    let all = [
        "unmount -b /dev/mapper/luks-3f6c",
        "lock -b /dev/sdv1",
        "power-off -b /dev/sdv",
    ];
    assert_eq!(done(Act::Unmount), all[..2]);
    assert_eq!(done(Act::Eject), all);
    assert!(format!("{:?}", Act::Unlock(Secret::new("horse".into()))).contains("Unlock(Secret)"));
}

#[test]
fn what_udisks_says_is_put_shortly() {
    assert!(is_wrong_passphrase(
        "Failed to activate device: Incorrect passphrase"
    ));
    assert!(is_wrong_passphrase("No key available with this passphrase"));
    assert!(!is_wrong_passphrase("Not authorized to perform operation"));
    assert_eq!(
        reason("x\nError mounting /dev/sdb1: GDBus.Error:org.x: Not authorized.\n\n"),
        "Not authorized"
    );
    assert_eq!(
        reason("Error: umount: target is busy."),
        "A program still uses it"
    );
    assert_eq!(reason(""), "It failed without saying why");
}

#[test]
fn a_drive_that_something_is_done_with_is_busy() {
    let at = folder("drives-busy");
    stand_in(&at, "lsblk", &format!("cat <<'X'\n{MIXED}\nX"));
    stand_in(
        &at,
        "udisksctl",
        "while [ ! -e \"$D/go\" ]; do sleep 0.01; done; echo 'x: no: gone.' >&2; exit 1",
    );
    let system = drives(&at, "");
    let all = system.list();
    let (stick, whole) = (get(&all, "/dev/sdb1"), get(&all, "/dev/sdb"));
    let (send, receive) = mpsc::channel();
    let done = move |result| send.send(result).unwrap();
    system.begin(stick, Act::Unmount, done).unwrap();
    assert!(
        system.is_busy(stick) && !system.is_busy(whole) && !system.is_busy(get(&all, "/dev/sda1"))
    );
    let again = system.begin(stick, Act::Unmount, |_| ()).unwrap_err();
    assert_eq!(again, "My \"USB\" 日本 is busy");
    assert!(
        system.begin(whole, Act::Eject, |_| ()).is_err(),
        "a part of it is busy"
    );
    put(&at.join("go"), "");
    assert_eq!(
        receive.recv_timeout(Duration::from_secs(10)).unwrap(),
        Err("Gone".into())
    );
    assert!(!system.is_busy(stick));
    let taken = system.take(whole, &Act::Eject).unwrap();
    assert!(system.is_busy(stick) && system.begin(stick, Act::Mount, |_| ()).is_err());
    drop(taken);
    assert!(!system.is_busy(stick));
}

#[test]
fn without_udisks_it_says_what_is_missing() {
    let at = folder("drives-none");
    let system = drives(&at, "unix:path=/nonexistent");
    assert_eq!(system.list(), []);
    let stick = get(&parse(MIXED), "/dev/sdb1").clone();
    let words = system.act(&stick, &Act::Mount).unwrap_err();
    assert_eq!(crate::needs::program_in(&words), Some("udisksctl"));
    let odd = Drive {
        device: "--help".into(),
        ..stick
    };
    assert!(
        system
            .act(&odd, &Act::Mount)
            .unwrap_err()
            .contains("no drive")
    );
}

/// A stand-in for udisks. It answers until the test ends and writes down what it is told.
fn udisks(bus: &PrivateBus, at: &Path) {
    let mut bus = bus.connect();
    assert!(bus.own("org.freedesktop.UDisks2", Ownership::Kept));
    let at = at.to_owned();
    work::start("stand-in for udisks", move || {
        while let Ok(Some(call)) = bus.receive(None) {
            if call.kind != Kind::Call {
                continue;
            }
            let values = call.values().unwrap();
            let is = |name: &str| values.get(1).and_then(Value::as_text) == Some(name);
            let file = |name: &str| std::fs::read_to_string(at.join(name)).unwrap_or_default();
            let answer = match call.member.as_str() {
                "CanFormat" => Value::Struct(vec![
                    Value::Bool(file("missing").is_empty()),
                    Value::text(file("missing")),
                ]),
                "Get" if is("DeviceNumber") => {
                    Value::variant(Value::Uint64(rustix::fs::makedev(65, 144)))
                }
                "Get" if is("HintSystem") => {
                    Value::variant(Value::Bool(!file("system").is_empty()))
                }
                "Get" if is("Ejectable") => Value::variant(Value::Bool(true)),
                "Get" => Value::variant(Value::ObjectPath("/drive".into())),
                _ => {
                    let line = format!("{} {} {values:?}\n", call.member, call.path);
                    put(&at.join("told"), file("told") + &line);
                    // Someone swaps the stick while the table is written.
                    if !file("swap").is_empty() {
                        put(&at.join("rows"), file("swap"));
                    }
                    Value::ObjectPath("/x".into())
                }
            };
            let _ = Answer::Values(vec![answer]).send(&bus.voice(), &call);
        }
    });
}

const STICK: [&str; 2] = [
    "PATH=/dev/sdz KNAME=sdz PKNAME= SIZE=16008609792 RM=1 HOTPLUG=1 TYPE=disk MAJ:MIN=65:144 SERIAL=A1",
    "PATH=/dev/sdz1 KNAME=sdz1 PKNAME=sdz LABEL=OLD FSTYPE=vfat SIZE=16007561216 RM=1 HOTPLUG=1 TYPE=part MAJ:MIN=65:145 MOUNTPOINTS=/run/media/me/OLD",
];

#[test]
fn a_stick_is_erased_only_after_every_check() {
    let at = folder("drives-format");
    let Some(bus) = PrivateBus::start(&at) else {
        return;
    };
    udisks(&bus, &at);
    let system_disk = [
        "PATH=/dev/sda KNAME=sda PKNAME= SIZE=500107862016 RM=0 TYPE=disk MAJ:MIN=8:0",
        "PATH=/dev/sda2 KNAME=sda2 PKNAME=sda FSTYPE=btrfs SIZE=499570991104 TYPE=part MOUNTPOINTS=/",
    ];
    let rows = |rows: &[&str]| rows.iter().map(|text| row(text)).collect::<String>();
    let usual = rows(&system_disk) + &rows(&STICK);
    put(&at.join("rows"), &usual);
    stand_in(&at, "lsblk", "cat \"$D/rows\"");
    let unmounts = "sed -i 's,/run/media/me/OLD,,' \"$D/rows\"";
    stand_in(&at, "udisksctl", unmounts);
    let system = drives(&at, &bus.address);
    let all = system.list();
    let (stick, inside) = (
        get(&all, "/dev/sdz1").clone(),
        get(&all, "/dev/sda2").clone(),
    );
    let format = |drive: &Drive, filesystem, label: &str| {
        system
            .act(drive, &Act::Format(filesystem, label.into()))
            .map(drop)
    };
    let told = || {
        let path = at.join("told");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let _ = std::fs::remove_file(path);
        text
    };
    let object = "/org/freedesktop/UDisks2/block_devices/sdz";
    format(&stick, Filesystem::Exfat, " Holiday 26 ").unwrap();
    assert!(calls(&at).contains(&"udisksctl unmount -b /dev/sdz1".into()));
    let text = told();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with(&format!("Format {object} [Text(\"dos\")")));
    assert!(lines[1].starts_with(&format!(
        "CreatePartitionAndFormat {object} [Uint64(0), Uint64(0), Text(\"0x07\")"
    )));
    assert!(lines[1].contains("Text(\"exfat\")") && lines[1].contains("Text(\"Holiday 26\")"));
    assert!(!lines[1].contains("take-ownership"));
    format(&stick, Filesystem::Ext4, "x").unwrap();
    assert!(told().contains("take-ownership"), "its folder is ours");

    // From here on nothing may be erased.
    let mut lied = inside.clone();
    lied.removable = true;
    lied.disk.external = true;
    assert!(
        format(&inside, Filesystem::Ext4, "x").is_err()
            && format(&lied, Filesystem::Ext4, "x").is_err()
    );
    assert!(format(&stick, Filesystem::Fat32, "far too long a label").is_err());
    let mut gone = stick.clone();
    gone.disk.device = "/dev/sdq".into();
    let not_there = Err("The drive is no longer connected".to_owned());
    assert_eq!(format(&gone, Filesystem::Exfat, "x"), not_there);
    let refused = |rows_now: String, files: &[(&str, &str)], why: &str| {
        put(&at.join("rows"), rows_now);
        for (name, text) in files {
            put(&at.join(name), text);
        }
        let words = format(&stick, Filesystem::Exfat, "x").unwrap_err();
        assert!(words.contains(why), "{words}, not {why}");
        for (name, _) in files {
            std::fs::remove_file(at.join(name)).unwrap();
        }
    };
    refused(
        usual.replace("SERIAL=\"A1\"", "SERIAL=\"B2\""),
        &[],
        "no longer connected",
    );
    refused(
        usual.replace("16008609792", "16008609793"),
        &[],
        "no longer connected",
    );
    refused(
        usual.clone(),
        &[("sys/sdz/diskseq", "9\n")],
        "no longer connected",
    );
    refused(
        usual.clone(),
        &[("missing", "mkfs.exfat")],
        "exFAT needs mkfs.exfat",
    );
    refused(
        usual.clone(),
        &[("system", "yes")],
        "Only a removable drive",
    );
    refused(
        usual.replace("\"/run/media/me/OLD\"", "\"/usr\""),
        &[],
        "Only a removable drive",
    );
    refused(
        usual.replace(
            "RM=\"1\" HOTPLUG=\"1\" TYPE=\"disk\"",
            "RM=\"1\" RO=\"1\" TYPE=\"disk\"",
        ),
        &[],
        "write-protected",
    );
    let volume = row("PATH=/dev/mapper/v KNAME=dm-7 PKNAME=sdz1 TYPE=lvm");
    refused(usual.clone() + &volume, &[], "volume group");
    assert!(
        !calls(&at).iter().any(|call| call.starts_with("udisksctl")),
        "nor unmounted"
    );
    stand_in(
        &at,
        "udisksctl",
        "echo 'Error unmounting: target is busy' >&2; exit 1",
    );
    refused(usual.clone(), &[], "A program still uses it");
    stand_in(&at, "udisksctl", "exit 0");
    refused(usual.clone(), &[], "OLD is still in use");
    assert_eq!(told(), "");

    // Another stick is there when the partition is to be made: that one stays as it is.
    stand_in(&at, "udisksctl", unmounts);
    refused(
        usual.clone(),
        &[("swap", &usual.replace("SERIAL=\"A1\"", "SERIAL=\"B2\""))],
        "no longer",
    );
    let text = told();
    assert!(
        text.starts_with("Format ") && text.lines().count() == 1,
        "{text}"
    );
}

#[test]
fn large_disks_get_the_newer_table() {
    let at = folder("drives-large");
    let Some(bus) = PrivateBus::start(&at) else {
        return;
    };
    udisks(&bus, &at);
    put(
        &at.join("rows"),
        row(&STICK[0].replace("16008609792", "4000787030016")),
    );
    stand_in(&at, "lsblk", "cat \"$D/rows\"");
    let system = drives(&at, &bus.address);
    let disk = system.list().remove(0);
    let words = system
        .act(&disk, &Act::Format(Filesystem::Fat32, String::new()))
        .unwrap_err();
    assert!(words.starts_with("FAT32 holds 2"), "{words}");
    system
        .act(&disk, &Act::Format(Filesystem::Exfat, String::new()))
        .unwrap();
    let told = std::fs::read_to_string(at.join("told")).unwrap();
    assert!(
        told.contains("\"gpt\"") && told.contains("ebd0a0a2"),
        "{told}"
    );
}

#[test]
fn a_disc_comes_out() {
    let at = folder("drives-disc");
    let Some(bus) = PrivateBus::start(&at) else {
        return;
    };
    udisks(&bus, &at);
    put(
        &at.join("rows"),
        row("PATH=/dev/sr0 PKNAME= RM=1 TYPE=rom FSTYPE=iso9660 MAJ:MIN=65:144"),
    );
    stand_in(&at, "lsblk", "cat \"$D/rows\"");
    stand_in(
        &at,
        "udisksctl",
        "echo 'Error powering off: No usb device' >&2; exit 1",
    );
    let system = drives(&at, &bus.address);
    let disc = system.list().remove(0);
    system.act(&disc, &Act::Eject).unwrap();
    until("it was told", || at.join("told").exists());
    assert!(
        std::fs::read_to_string(at.join("told"))
            .unwrap()
            .starts_with("Eject /drive")
    );
    let elsewhere = drives(&at, "unix:path=/nonexistent");
    assert_eq!(
        elsewhere.act(&disc, &Act::Eject).unwrap_err(),
        "No usb device"
    );
}

#[test]
fn labels_and_names_to_type() {
    use Filesystem::{Exfat, Ext4, Fat32};
    assert_eq!(label_for(Fat32, " photos 26 ").unwrap(), "PHOTOS 26");
    assert_eq!(label_for(Exfat, "Photos").unwrap(), "Photos");
    assert!(label_for(Fat32, "TWELVE CHARS").is_err() && label_for(Exfat, "TWELVE CHARS").is_ok());
    assert!(label_for(Ext4, "a/b").is_err() && label_for(Exfat, "it's").is_err());
    let stick = get(&parse(MIXED), "/dev/sdb1").clone();
    assert_eq!(suggested_label(&stick, Exfat), "My USB ");
    assert!(is_confirmed(&stick, " My \"USB\" 日本 ") && !is_confirmed(&stick, "My USB"));
}
