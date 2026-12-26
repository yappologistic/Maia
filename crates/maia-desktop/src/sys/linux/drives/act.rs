//! What is done with drives, one step after the other, by udisks.

use std::path::PathBuf;
use std::time::Duration;

use maia_base::tool::Answer;

use super::Means;
use super::read::is_device;
use crate::drives::{Act, Drive, Encryption, IN_USE, WRONG_PASSPHRASE};
use crate::secret::Secret;

/// udisks may be waiting for a password to be typed, or for a slow stick to write all it has.
const PATIENCE: Duration = Duration::from_secs(600);

impl Means {
    pub(crate) fn act(&self, drive: &Drive, act: &Act) -> Result<Option<PathBuf>, String> {
        match act {
            Act::Mount => self.mount(drive).map(Some),
            Act::Unmount => {
                self.udisks("unmount", &drive.device)?;
                self.lock(drive).map(|()| None)
            }
            Act::Lock => self.release(&[drive]).map(|()| None),
            Act::Eject => self.eject(drive).map(|()| None),
            Act::Unlock(passphrase) => self.unlock(drive, passphrase).map(Some),
            Act::Format(filesystem, label) => self.format(drive, *filesystem, label).map(|()| None),
        }
    }

    fn udisks(&self, what: &str, device: &str) -> Result<Answer, String> {
        self.udisks_with(what, device, None)
    }

    fn udisks_with(
        &self,
        what: &str,
        device: &str,
        passphrase: Option<&Secret>,
    ) -> Result<Answer, String> {
        if !is_device(device) {
            return Err(format!("{device} is no drive"));
        }
        let tool = self.tools.tool("udisksctl");
        let tool = tool.map_err(|_| format!("To {what} drives, Maia needs udisksctl"))?;
        let mut tool = tool.env("LC_ALL", "C.UTF-8").args([what, "-b", device]);
        if let Some(passphrase) = passphrase {
            // Never as an argument: those can be read by everyone here.
            tool = tool
                .args(["--key-file", "/dev/stdin"])
                .input(passphrase.bytes());
        }
        let answer = tool.timeout(PATIENCE).run();
        let answer = answer.map_err(|error| maia_base::say::error(&error))?;
        if answer.ok() {
            return Ok(answer);
        }
        let complaint = answer.complaint.trim();
        let printed = answer.text();
        Err(reason(if complaint.is_empty() {
            &printed
        } else {
            complaint
        }))
    }

    /// Mounts it and gives the folder.
    fn mount(&self, drive: &Drive) -> Result<PathBuf, String> {
        let answer = self.udisks("mount", &drive.device)?;
        let now = self
            .list()
            .into_iter()
            .find(|now| now.device == drive.device);
        if let Some(folder) = now.and_then(|now| now.mounts.into_iter().next()) {
            return Ok(folder);
        }
        // "Mounted /dev/sdb1 at /run/media/me/Stick", in some versions with a full stop.
        let text = answer.text();
        let folder = text.split_once(" at ").map(|(_, folder)| folder.trim_end());
        let folder = folder.map(|folder| folder.strip_suffix('.').unwrap_or(folder));
        let folder = folder.filter(|folder| folder.starts_with('/'));
        folder
            .map(PathBuf::from)
            .ok_or_else(|| "It was mounted, but nobody says where".into())
    }

    /// Locks what `drive` is inside of.
    fn lock(&self, drive: &Drive) -> Result<(), String> {
        match &drive.encryption {
            Encryption::Inside(device) => self.udisks("lock", device).map(drop),
            _ => Ok(()),
        }
    }

    /// Unmounts and then locks each of `drives`.
    pub(super) fn release(&self, drives: &[&Drive]) -> Result<(), String> {
        for drive in drives.iter().filter(|drive| drive.is_mounted()) {
            self.udisks("unmount", &drive.device)?;
        }
        drives.iter().try_for_each(|drive| self.lock(drive))
    }

    fn eject(&self, drive: &Drive) -> Result<(), String> {
        let disk = &drive.disk;
        let now = self.list();
        let on_it: Vec<&Drive> = now
            .iter()
            .filter(|now| now.disk.device == disk.device)
            .collect();
        // As it is now: another disk may be there, or the system may use this one meanwhile.
        if on_it.iter().any(|now| !now.disk.is_same(disk)) || on_it.is_empty() {
            return Err("The drive is no longer connected".into());
        }
        if on_it.iter().any(|now| !now.removable) {
            return Err("This drive can't be ejected".into());
        }
        self.release(&on_it)?;
        self.udisks("power-off", &disk.device)
            .map(drop)
            .or_else(|refused| {
                // Discs come out, and a slot for cards stays on. All is unmounted by now.
                self.open_lid(disk).or_else(|_| {
                    let is_card = disk.device.starts_with("/dev/mmcblk");
                    if is_card { Ok(()) } else { Err(refused) }
                })
            })
    }

    fn unlock(&self, drive: &Drive, passphrase: &Secret) -> Result<PathBuf, String> {
        self.udisks_with("unlock", &drive.device, Some(passphrase))
            .map_err(|words| {
                if is_wrong_passphrase(&words) {
                    WRONG_PASSPHRASE.into()
                } else {
                    words
                }
            })?;
        let device = Encryption::Inside(drive.device.clone());
        let inside = self.list().into_iter().find(|now| now.encryption == device);
        let inside = inside.ok_or("It is unlocked, but nothing shows up inside")?;
        match inside.mounts.first() {
            Some(folder) => Ok(folder.clone()),
            None => self.mount(&inside),
        }
    }
}

/// Whether udisks refused the passphrase itself: cryptsetup's words for that, old and new.
pub(super) fn is_wrong_passphrase(words: &str) -> bool {
    let words = words.to_lowercase();
    ["passphrase", "operation not permitted", "no key available"]
        .iter()
        .any(|sign| words.contains(sign))
}

/// The end of what udisks says, which is the reason: "Error unmounting /dev/sdb1:
/// GDBus.Error:org.freedesktop.UDisks2.Error.DeviceBusy: ...: target is busy".
pub(super) fn reason(words: &str) -> String {
    let line = words.lines().map(str::trim).rfind(|line| !line.is_empty());
    let line = line.unwrap_or("It failed without saying why");
    let line = line.rsplit_once(": ").map_or(line, |(_, reason)| reason);
    let line = line.trim().trim_end_matches('.');
    if line.eq_ignore_ascii_case("target is busy") {
        return IN_USE.into();
    }
    let mut letters = line.chars();
    let first = letters
        .next()
        .map(|first| first.to_uppercase().collect::<String>());
    first.unwrap_or_default() + letters.as_str()
}
