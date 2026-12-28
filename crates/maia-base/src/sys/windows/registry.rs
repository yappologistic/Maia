//! Keys and values that the system and its programs keep, for the few that Maia writes for one
//! person. A path has a backslash between the names of keys, and `""` is a key's value without a
//! name.
//!
//! Nothing here asks for the rights of an administrator, and nothing is written where they would
//! be needed.

use std::io;
use std::path::Path;

use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_READ, KEY_WRITE, REG_DWORD,
    REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW, RegEnumKeyExW, RegEnumValueW,
    RegFlushKey, RegLoadAppKeyW, RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, RegRenameKey,
    RegSetValueExW,
};
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use crate::sys::system::wide;

/// Longer values are not read: none that Maia looks at is.
const LONGEST: u32 = 1 << 16;

/// Room for the longest name that a value can have, with the nul at its end. Those of keys are
/// shorter.
const LONGEST_NAME: usize = 16_384;

/// The keys below one that is open, which is closed with this.
#[derive(Debug)]
pub struct Registry(Key);

// SAFETY: a key is a number that every thread of the program may use, and the calls look after
// two that use it at once.
unsafe impl Send for Registry {}
// SAFETY: the same.
unsafe impl Sync for Registry {}

/// A key that is open.
#[derive(Debug)]
struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: it was opened for this and is used no more. The system lets its own be closed
        // as often as one likes.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    fn open(&self, key: &HSTRING, rights: REG_SAM_FLAGS) -> io::Result<Option<Self>> {
        let mut open = HKEY::default();
        // SAFETY: the text lives through the call, which sets `open` when it goes well.
        let answer = unsafe { RegOpenKeyExW(self.0, key, None, rights, &raw mut open) };
        Ok(there(answer)?.map(|()| Self(open)))
    }

    fn make(&self, key: &HSTRING) -> io::Result<Self> {
        let mut open = HKEY::default();
        // SAFETY: the text lives through the call, which sets `open` when it goes well.
        went(unsafe {
            RegCreateKeyExW(
                self.0,
                key,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE,
                None,
                &raw mut open,
                None,
            )
        })?;
        Ok(Self(open))
    }

    /// How long the longest value is, in bytes.
    fn longest(&self) -> io::Result<u32> {
        let mut longest = 0;
        // SAFETY: the key is open, and the number lives through the call.
        went(unsafe {
            RegQueryInfoKeyW(
                self.0,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(&raw mut longest),
                None,
                None,
            )
        })?;
        Ok(longest)
    }
}

/// Copies the values in `from` and the keys below it into `to`.
fn copy_all(from: &Key, to: &Key) -> io::Result<()> {
    // One that grows meanwhile is an error, and no value is ever cut short. There is room for one
    // byte also when all are empty, as the system looks at where it is.
    let mut bytes = vec![0; from.longest()? as usize + 1];
    let mut name = vec![0; LONGEST_NAME];
    for at in 0.. {
        let (mut kind, mut units) = (0, LONGEST_NAME as u32);
        let mut length = bytes.len() as u32;
        // SAFETY: both lengths say how much room there is, and all of it lives through the call.
        let answer = unsafe {
            RegEnumValueW(
                from.0,
                at,
                Some(PWSTR(name.as_mut_ptr())),
                &raw mut units,
                None,
                Some(&raw mut kind),
                Some(bytes.as_mut_ptr()),
                Some(&raw mut length),
            )
        };
        if answer == ERROR_NO_MORE_ITEMS {
            break;
        }
        went(answer)?;
        let name = HSTRING::from_wide(name.get(..units as usize).unwrap_or_default());
        let value = bytes.get(..length as usize);
        // SAFETY: the text and the bytes live through the call.
        went(unsafe { RegSetValueExW(to.0, &name, None, REG_VALUE_TYPE(kind), value) })?;
    }
    for at in 0.. {
        let mut units = LONGEST_NAME as u32;
        // SAFETY: the length says how much room there is, and all of it lives through the call.
        let answer = unsafe {
            RegEnumKeyExW(
                from.0,
                at,
                Some(PWSTR(name.as_mut_ptr())),
                &raw mut units,
                None,
                None,
                None,
                None,
            )
        };
        if answer == ERROR_NO_MORE_ITEMS {
            break;
        }
        went(answer)?;
        let name = HSTRING::from_wide(name.get(..units as usize).unwrap_or_default());
        let below = from.open(&name, KEY_READ)?;
        copy_all(&below.ok_or(io::ErrorKind::NotFound)?, &to.make(&name)?)?;
    }
    Ok(())
}

/// The answer of a call.
fn went(answer: WIN32_ERROR) -> io::Result<()> {
    if answer == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(answer.0 as i32))
    }
}

/// The same where there may be nothing: `None` then.
fn there(answer: WIN32_ERROR) -> io::Result<Option<()>> {
    if answer == ERROR_FILE_NOT_FOUND {
        Ok(None)
    } else {
        went(answer).map(Some)
    }
}

impl Registry {
    /// What belongs to the person: `HKEY_CURRENT_USER`.
    pub fn own() -> Self {
        Self(Key(HKEY_CURRENT_USER))
    }

    /// What is there for everybody on the computer: `HKEY_LOCAL_MACHINE`. It can be read.
    pub fn everybodys() -> Self {
        Self(Key(HKEY_LOCAL_MACHINE))
    }

    /// Keys of their own in `file`, which is made when it is missing. Nothing else on the computer
    /// sees them, and they are for tests.
    pub fn in_file(file: &Path) -> io::Result<Self> {
        let mut open = HKEY::default();
        // SAFETY: the text lives through the call, which sets `open` when it goes well.
        went(unsafe {
            let rights = KEY_ALL_ACCESS.0;
            RegLoadAppKeyW(
                &wide::text(file.as_os_str())?,
                &raw mut open,
                rights,
                0,
                None,
            )
        })?;
        Ok(Self(Key(open)))
    }

    fn open(&self, key: &str, rights: REG_SAM_FLAGS) -> io::Result<Option<Key>> {
        self.0.open(&HSTRING::from(key), rights)
    }

    /// The key at `key`, made with those above it where they are missing.
    fn make(&self, key: &str) -> io::Result<Key> {
        self.0.make(&HSTRING::from(key))
    }

    /// Whether there is a key at `key`.
    pub fn has(&self, key: &str) -> io::Result<bool> {
        Ok(self.open(key, KEY_READ)?.is_some())
    }

    /// What the value `name` of `key` is and holds.
    fn value(&self, key: &str, name: &str) -> io::Result<Option<(REG_VALUE_TYPE, Vec<u8>)>> {
        let Some(key) = self.open(key, KEY_READ)? else {
            return Ok(None);
        };
        let name = HSTRING::from(name);
        let mut bytes = vec![0; LONGEST as usize];
        let (mut kind, mut length) = (REG_VALUE_TYPE::default(), LONGEST);
        // SAFETY: `length` says how much room there is at `bytes`, and all of it lives through
        // the call.
        let answer = unsafe {
            RegQueryValueExW(
                key.0,
                &name,
                None,
                Some(&raw mut kind),
                Some(bytes.as_mut_ptr()),
                Some(&raw mut length),
            )
        };
        bytes.truncate(length as usize);
        Ok(there(answer)?.map(|()| (kind, bytes)))
    }

    /// The text in the value `name` of `key`. `None` when there is no such value or it is no text.
    pub fn text(&self, key: &str, name: &str) -> io::Result<Option<String>> {
        let value = self.value(key, name)?;
        Ok(value
            .filter(|(kind, _)| [REG_SZ, REG_EXPAND_SZ].contains(kind))
            .map(|(_, bytes)| {
                let units = bytes.as_chunks().0.iter().copied().map(u16::from_le_bytes);
                // It should end in a nul, and need not.
                let units: Vec<u16> = units.take_while(|&unit| unit != 0).collect();
                String::from_utf16_lossy(&units)
            }))
    }

    /// The number in the value `name` of `key`.
    pub fn number(&self, key: &str, name: &str) -> io::Result<Option<u32>> {
        let value = self
            .value(key, name)?
            .filter(|(kind, _)| *kind == REG_DWORD);
        Ok(value.and_then(|(_, bytes)| Some(u32::from_le_bytes(bytes.try_into().ok()?))))
    }

    fn set(&self, key: &str, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) -> io::Result<()> {
        let key = self.make(key)?;
        let bytes = (!bytes.is_empty()).then_some(bytes);
        // SAFETY: the text and the bytes live through the call.
        went(unsafe { RegSetValueExW(key.0, &HSTRING::from(name), None, kind, bytes) })
    }

    /// Has the value `name` of `key` hold `text`. Keys that are missing are made.
    pub fn set_text(&self, key: &str, name: &str, text: &str) -> io::Result<()> {
        let units = text.encode_utf16().chain([0]);
        let bytes: Vec<u8> = units.flat_map(u16::to_le_bytes).collect();
        self.set(key, name, REG_SZ, &bytes)
    }

    /// The same with a number.
    pub fn set_number(&self, key: &str, name: &str, number: u32) -> io::Result<()> {
        self.set(key, name, REG_DWORD, &number.to_le_bytes())
    }

    /// Has the value of `to` without a name be what that of `from` is, of whatever kind. When
    /// `from` has none, `to` has none either.
    pub fn copy_value(&self, from: &str, to: &str) -> io::Result<()> {
        match self.value(from, "")? {
            Some((kind, bytes)) => self.set(to, "", kind, &bytes),
            None => self.unset(to, ""),
        }
    }

    /// Takes the value `name` of `key` away, if it is there.
    pub fn unset(&self, key: &str, name: &str) -> io::Result<()> {
        if let Some(key) = self.open(key, KEY_READ | KEY_WRITE)? {
            // SAFETY: the text lives through the call.
            there(unsafe { RegDeleteValueW(key.0, &HSTRING::from(name)) })?;
        }
        Ok(())
    }

    /// Copies all that is in `from` and below it into `to`, each value of the kind that it is. Who
    /// may do what with the keys is not copied: the system's own call does that too, and is refused
    /// where the program may write a key and not say that.
    pub fn copy(&self, from: &str, to: &str) -> io::Result<()> {
        let from = self.open(from, KEY_READ)?.ok_or(io::ErrorKind::NotFound)?;
        copy_all(&from, &self.make(to)?)
    }

    /// Gives the key `from`, which is in `folder`, the name `to` there, with all that is below it
    /// and in one step. Nothing may have that name.
    pub fn rename(&self, folder: &str, from: &str, to: &str) -> io::Result<()> {
        let folder = self.open(folder, KEY_READ | KEY_WRITE)?;
        let folder = folder.ok_or(io::ErrorKind::NotFound)?;
        // SAFETY: the key is open, and both texts live through the call.
        went(unsafe { RegRenameKey(folder.0, &HSTRING::from(from), &HSTRING::from(to)) })
    }

    /// Takes `key` away with all that is below it, if it is there.
    pub fn remove(&self, key: &str) -> io::Result<()> {
        // SAFETY: the text lives through the call. It is never empty, which would mean all.
        if !key.is_empty() {
            there(unsafe { RegDeleteTreeW(self.0.0, &HSTRING::from(key)) })?;
        }
        Ok(())
    }

    /// Takes `key` away when nothing is in it. Whether it is gone.
    pub fn remove_empty(&self, key: &str) -> io::Result<bool> {
        let Some(open) = self.open(key, KEY_READ)? else {
            return Ok(true);
        };
        let (mut keys, mut values) = (0, 0);
        // SAFETY: the key is open, and both numbers live through the call.
        went(unsafe {
            RegQueryInfoKeyW(
                open.0,
                None,
                None,
                None,
                Some(&raw mut keys),
                None,
                None,
                Some(&raw mut values),
                None,
                None,
                None,
                None,
            )
        })?;
        if keys + values > 0 {
            return Ok(false);
        }
        drop(open);
        // The system refuses when a key came into it meanwhile.
        // SAFETY: the text lives through the call.
        there(unsafe { RegDeleteKeyW(self.0.0, &HSTRING::from(key)) })?;
        Ok(true)
    }

    /// Has all that was written to the file with `key` be on the disk, which the system does only
    /// some seconds later otherwise. What belongs to a person is in more than one file.
    pub fn flush(&self, key: &str) -> io::Result<()> {
        if let Some(key) = self.open(key, KEY_READ)? {
            // SAFETY: the key is open.
            went(unsafe { RegFlushKey(key.0) })?;
        }
        Ok(())
    }
}

/// Tells the desktop that other programs open things now, so that it asks anew.
pub fn programs_changed() {
    // SAFETY: this news has nothing with it that would have to live.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry(name: &str) -> (Registry, std::path::PathBuf) {
        let at = std::env::temp_dir().join(format!("maia-registry-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        (Registry::in_file(&at.join("keys")).unwrap(), at)
    }

    #[test]
    fn a_value_is_there_as_it_was_or_not_at_all() {
        let (it, at) = registry("values");
        assert_eq!(it.text("A\\B", "").unwrap(), None);
        assert!(!it.has("A").unwrap(), "asking makes nothing");
        it.unset("A\\B", "").unwrap();
        it.set_text("A\\B", "", "").unwrap();
        it.set_text("A\\B", "named", "\u{e9} \"%1\"").unwrap();
        it.set_number("A\\B", "count", 3).unwrap();
        assert_eq!(it.text("A\\B", "").unwrap().as_deref(), Some(""));
        assert_eq!(
            it.text("a\\b", "NAMED").unwrap().as_deref(),
            Some("\u{e9} \"%1\"")
        );
        assert_eq!(it.number("A\\B", "count").unwrap(), Some(3));
        assert_eq!(it.text("A\\B", "count").unwrap(), None, "it is no text");
        assert_eq!(it.number("A\\B", "named").unwrap(), None);
        it.unset("A\\B", "").unwrap();
        it.unset("A\\B", "").unwrap();
        assert_eq!(it.text("A\\B", "").unwrap(), None);
        drop(it);
        std::fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn a_copy_keeps_the_kind_of_every_value() {
        let (it, at) = registry("copies");
        it.set("A\\open\\command", "", REG_EXPAND_SZ, &[37, 0, 0, 0])
            .unwrap();
        it.set("A", "", REG_VALUE_TYPE(3), &[1, 2, 3]).unwrap();
        // More than one of each, one with nothing in it, and a long one.
        it.set("A\\open", "Icon", REG_VALUE_TYPE(3), &[]).unwrap();
        it.set("A\\open", "Long", REG_VALUE_TYPE(0), &[7; 5000])
            .unwrap();
        it.set_number("A\\open\\ddeexec\\topic", "\u{e9} b", 7)
            .unwrap();
        it.copy("A\\open", "B\\open").unwrap();
        for (key, name, whole) in [
            ("B\\open", "Icon", (REG_VALUE_TYPE(3), vec![])),
            ("B\\open", "Long", (REG_VALUE_TYPE(0), vec![7; 5000])),
            (
                "B\\open\\ddeexec\\topic",
                "\u{e9} b",
                (REG_DWORD, vec![7, 0, 0, 0]),
            ),
        ] {
            assert_eq!(it.value(key, name).unwrap(), Some(whole), "{key} {name}");
        }
        assert_eq!(it.value("B\\open", "").unwrap(), None);
        it.copy_value("A", "B").unwrap();
        for (key, whole) in [
            ("B\\open\\command", (REG_EXPAND_SZ, vec![37, 0, 0, 0])),
            ("B", (REG_VALUE_TYPE(3), vec![1, 2, 3])),
        ] {
            assert_eq!(it.value(key, "").unwrap(), Some(whole), "{key}");
        }
        it.copy_value("A\\open", "B").unwrap();
        assert_eq!(
            it.value("B", "").unwrap(),
            None,
            "there is none in the other either"
        );
        assert!(it.copy("nothing", "B").is_err());
        drop(it);
        std::fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn keys_are_renamed_whole_and_taken_away_when_nothing_is_in_them() {
        let (it, at) = registry("keys");
        it.set_text("A\\one\\below", "", "x").unwrap();
        it.rename("A", "one", "two").unwrap();
        assert!(!it.has("A\\one").unwrap());
        assert_eq!(it.text("A\\two\\below", "").unwrap().as_deref(), Some("x"));
        it.set_text("A\\one", "", "y").unwrap();
        assert!(it.rename("A", "one", "two").is_err(), "the name is taken");
        assert!(!it.remove_empty("A\\one").unwrap() && !it.remove_empty("A").unwrap());
        it.unset("A\\one", "").unwrap();
        assert!(it.remove_empty("A\\one").unwrap() && !it.has("A\\one").unwrap());
        it.flush("A").unwrap();
        it.remove("A").unwrap();
        it.flush("A").unwrap();
        it.remove("A").unwrap();
        it.remove("").unwrap();
        assert!(!it.has("A").unwrap());
        drop(it);
        std::fs::remove_dir_all(at).unwrap();
    }
}
