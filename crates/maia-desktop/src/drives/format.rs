//! Erasing a disk and making it one partition. It is checked again right before each step
//! that it is the disk that was shown, that it comes out, and that nothing on it is in use.

use std::time::Duration;

use maia_base::say;

use super::act::reason;
use super::{Disk, Drive, Drives, Encryption};
use crate::dbus::{Bus, Failure, Message, Value};

const UDISKS: &str = "org.freedesktop.UDisks2";
const MANAGER: &str = "/org/freedesktop/UDisks2/Manager";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// The first kind of partition table has no room for larger disks: 2^32 sectors.
const LARGEST_FOR_DOS: u64 = 512 << 32;
/// udisks may be waiting for a password, and writing a filesystem to a slow stick takes long.
const PATIENCE: Duration = Duration::from_mins(15);

/// What a drive can be formatted as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filesystem {
    /// FAT32.
    Fat32,
    /// exFAT.
    Exfat,
    /// ext4.
    Ext4,
}

impl Filesystem {
    /// All of them, in the order they are offered.
    pub const ALL: [Self; 3] = [Self::Fat32, Self::Exfat, Self::Ext4];

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Fat32 => "FAT32",
            Self::Exfat => "exFAT",
            Self::Ext4 => "ext4",
        }
    }

    /// What it is good for, in a line.
    pub fn about(self) -> &'static str {
        match self {
            Self::Fat32 => "Read by almost everything; no file over 4 GB",
            Self::Exfat => "Big files; Windows, macOS, Linux, cameras and TVs",
            Self::Ext4 => "Linux only, with its permissions",
        }
    }

    /// The most letters in a label.
    pub fn longest_label(self) -> usize {
        match self {
            Self::Fat32 => 11,
            Self::Exfat => 15,
            Self::Ext4 => 16,
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Fat32 => "vfat",
            Self::Exfat => "exfat",
            Self::Ext4 => "ext4",
        }
    }

    /// The type of its partition in a table of the older or the newer kind.
    fn partition(self, table: &str) -> &'static str {
        match (self, table) {
            (Self::Ext4, "gpt") => "0fc63daf-8483-4772-8e79-3d69d8477de4",
            (_, "gpt") => "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7",
            (Self::Fat32, _) => "0x0c",
            (Self::Exfat, _) => "0x07",
            (Self::Ext4, _) => "0x83",
        }
    }
}

/// Letters that are the same in every filesystem's labels.
fn is_plain(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || matches!(letter, ' ' | '-' | '_' | '.')
}

/// A label the way `filesystem` keeps it, FAT32 in capitals, or why it cannot be one.
pub fn label_for(filesystem: Filesystem, label: &str) -> Result<String, String> {
    let label = label.trim();
    let longest = filesystem.longest_label();
    if !label.chars().all(is_plain) {
        Err("Letters, digits, spaces, - _ and . only".into())
    } else if label.len() > longest {
        let name = filesystem.name();
        Err(format!("{name} labels are {longest} characters at most"))
    } else if filesystem == Filesystem::Fat32 {
        Ok(label.to_ascii_uppercase())
    } else {
        Ok(label.to_owned())
    }
}

/// The label a drive has now, as far as `filesystem` takes it.
pub fn suggested_label(drive: &Drive, filesystem: Filesystem) -> String {
    drive
        .label
        .chars()
        .filter(|&letter| is_plain(letter))
        .take(filesystem.longest_label())
        .collect()
}

/// Whether `typed` is the name that `drive` is shown by, which says that this one is meant.
pub fn is_confirmed(drive: &Drive, typed: &str) -> bool {
    typed.trim() == drive.title().trim()
}

impl Disk {
    /// Whether `other` is this very disk, plugged in once. Its use may be another one.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        let sign = |disk: &Self| {
            let texts = [
                &disk.device,
                &disk.model,
                &disk.serial,
                &disk.number,
                &disk.sequence,
            ];
            (texts.map(String::clone), disk.size)
        };
        sign(self) == sign(other)
    }

    /// The object of udisks for it. Only names of plain letters are taken for a disk.
    fn object(&self) -> Option<String> {
        let name = self.device.strip_prefix("/dev/")?;
        let is_plain = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric());
        is_plain.then(|| format!("/org/freedesktop/UDisks2/block_devices/{name}"))
    }

    /// The numbers of the device as one, the way udisks says them.
    fn device_number(&self) -> Option<u64> {
        let (major, minor) = self.number.split_once(':')?;
        Some(rustix::fs::makedev(
            major.trim().parse().ok()?,
            minor.trim().parse().ok()?,
        ))
    }
}

impl Drives {
    /// What is on the disk of `shown` now, if that is still the same disk and may be erased.
    fn check(&self, shown: &Drive) -> Result<Vec<Drive>, String> {
        let mut now = self.list();
        now.retain(|drive| drive.disk.device == shown.disk.device);
        if now.is_empty() || !now.iter().all(|drive| drive.disk.is_same(&shown.disk)) {
            return Err("The drive is no longer connected".into());
        }
        if !shown.can_format() || !now.iter().all(Drive::can_format) {
            return Err("Only a removable drive can be formatted here".into());
        }
        if now.iter().any(|drive| drive.disk.held) {
            return Err("A RAID, a volume group or a pool uses this drive".into());
        }
        if now.iter().any(|drive| drive.disk.write_protected) {
            return Err("The drive is write-protected".into());
        }
        Ok(now)
    }

    /// The same, when nothing on it is mounted or unlocked any more.
    fn check_free(&self, shown: &Drive) -> Result<(), String> {
        let now = self.check(shown)?;
        let is_used =
            |drive: &Drive| drive.is_mounted() || matches!(drive.encryption, Encryption::Inside(_));
        match now.iter().find(|drive| is_used(drive)) {
            Some(drive) => Err(format!("{} is still in use", drive.title())),
            None => Ok(()),
        }
    }

    pub(super) fn format(
        &self,
        shown: &Drive,
        filesystem: Filesystem,
        label: &str,
    ) -> Result<(), String> {
        let label = label_for(filesystem, label)?;
        let is_large = shown.disk.size > LARGEST_FOR_DOS;
        if is_large && filesystem == Filesystem::Fat32 {
            let most = say::size(LARGEST_FOR_DOS);
            return Err(format!("FAT32 holds {most} at most"));
        }
        let object = shown
            .disk
            .object()
            .ok_or("This is no drive that Maia can format")?;
        let on_it = self.check(shown)?;
        let mut udisks = Udisks::connect(&self.bus)?;
        // All that can be known to go wrong is asked before anything is erased.
        udisks.can_format(filesystem)?;
        udisks.is_meant(&object, &shown.disk)?;
        self.release(&on_it.iter().collect::<Vec<_>>())?;

        let table = if is_large { "gpt" } else { "dos" };
        let none = || Value::options([]);
        self.check_free(shown)?;
        let block = "org.freedesktop.UDisks2.Block";
        udisks.call(&object, block, "Format", &[Value::text(table), none()])?;
        let mut options = vec![("label", Value::text(label))];
        if filesystem == Filesystem::Ext4 {
            // Its top folder belongs to someone: to whoever formats it.
            options.push(("take-ownership", Value::Bool(true)));
        }
        self.check_free(shown)?;
        let partition = [
            Value::Uint64(0),
            Value::Uint64(0),
            Value::text(filesystem.partition(table)),
            Value::text(""),
            none(),
            Value::text(filesystem.kind()),
            Value::options(options),
        ];
        let tables = "org.freedesktop.UDisks2.PartitionTable";
        udisks
            .call(&object, tables, "CreatePartitionAndFormat", &partition)
            .map(drop)
    }

    /// Lets a disc out.
    pub(super) fn open_lid(&self, disk: &Disk) -> Result<(), String> {
        let object = disk.object().ok_or("This is no drive")?;
        let mut udisks = Udisks::connect(&self.bus)?;
        udisks.is_meant(&object, disk)?;
        let drive = udisks.property(&object, "org.freedesktop.UDisks2.Block", "Drive")?;
        let drive = drive.as_text().unwrap_or_default().to_owned();
        let interface = "org.freedesktop.UDisks2.Drive";
        if udisks.property(&drive, interface, "Ejectable")? != Value::Bool(true) {
            return Err("It has no lid".into());
        }
        udisks
            .call(&drive, interface, "Eject", &[Value::options([])])
            .map(drop)
    }
}

/// udisks, spoken to directly.
struct Udisks(Bus);

impl Udisks {
    fn connect(address: &str) -> Result<Self, String> {
        let bus = Bus::connect(address);
        bus.map(Self)
            .map_err(|_| "This needs udisks and the system's message bus".into())
    }

    fn try_call(
        &mut self,
        object: &str,
        interface: &str,
        member: &str,
        values: &[Value],
    ) -> Result<Vec<Value>, Failure> {
        let call = Message::call(UDISKS, object, interface, member).with(values);
        self.0.call(&call, PATIENCE)
    }

    fn call(
        &mut self,
        object: &str,
        interface: &str,
        member: &str,
        values: &[Value],
    ) -> Result<Vec<Value>, String> {
        self.try_call(object, interface, member, values)
            .map_err(|failure| match failure {
                Failure::Refused { name, .. } if name.ends_with(".ServiceUnknown") => {
                    "Formatting needs udisks".into()
                }
                failure => reason(&failure.to_string()),
            })
    }

    fn property(&mut self, object: &str, interface: &str, name: &str) -> Result<Value, String> {
        let values = [Value::text(interface), Value::text(name)];
        let answer = self.call(object, PROPERTIES, "Get", &values)?;
        Ok(answer
            .first()
            .map_or(Value::Bool(false), |value| value.inner().clone()))
    }

    /// Whether the program that makes `filesystem` is there. Found out only after the disk
    /// was erased, that would be too late.
    fn can_format(&mut self, filesystem: Filesystem) -> Result<(), String> {
        let kind = [Value::text(filesystem.kind())];
        let manager = "org.freedesktop.UDisks2.Manager";
        match self.try_call(MANAGER, manager, "CanFormat", &kind) {
            Ok(answer) => match answer.first().map(Value::items) {
                Some([Value::Bool(false), missing, ..]) => {
                    let missing = missing.as_text().filter(|name| !name.is_empty());
                    let missing = missing.unwrap_or("another program");
                    Err(format!(
                        "Formatting as {} needs {missing}",
                        filesystem.name()
                    ))
                }
                _ => Ok(()),
            },
            // Before version 2.7.2 it cannot be asked.
            Err(Failure::Refused { name, .. }) if name.ends_with(".UnknownMethod") => Ok(()),
            Err(Failure::Refused { name, .. }) if name.ends_with(".ServiceUnknown") => {
                Err("Formatting needs udisks".into())
            }
            Err(failure) => Err(reason(&failure.to_string())),
        }
    }

    /// Whether `object` is `disk` for udisks too, and no disk of the system in its eyes.
    fn is_meant(&mut self, object: &str, disk: &Disk) -> Result<(), String> {
        let block = "org.freedesktop.UDisks2.Block";
        let number = self.property(object, block, "DeviceNumber")?;
        if disk
            .device_number()
            .is_none_or(|own| number != Value::Uint64(own))
        {
            return Err("The drive is no longer connected".into());
        }
        if self.property(object, block, "HintSystem")? == Value::Bool(true) {
            return Err("Only a removable drive can be formatted here".into());
        }
        Ok(())
    }
}
