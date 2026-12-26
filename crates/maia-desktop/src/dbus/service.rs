//! Files that tell the session bus which program to start for a name.

use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use maia_base::files::{read_start, write_whole};

use super::Bus;
use crate::place::Folders;

/// Service files are a few lines.
const LONGEST: u64 = 64 << 10;

/// The file for `name` in the person's own folder, which the bus reads before the system's.
pub(crate) fn path(folders: &Folders, name: &str) -> PathBuf {
    let folder = folders.data.join("dbus-1/services");
    folder.join(format!("{name}.service"))
}

/// Has the bus start `program` with `arguments` for `name`. True when the file changed.
pub(crate) fn put(
    folders: &Folders,
    name: &str,
    program: &Path,
    arguments: &str,
) -> io::Result<bool> {
    let mut text = format!("[D-BUS Service]\nName={name}\nExec=").into_bytes();
    text.extend(quoted(program)?);
    text.extend_from_slice(format!(" {arguments}\n").as_bytes());
    let path = path(folders, name);
    if read_start(&path, LONGEST).as_deref() == Some(&text) {
        return Ok(false);
    }
    write_whole(&path, &text).map(|()| true)
}

/// Takes the file for `name` away when it starts a Maia. True when it did.
pub(crate) fn remove(folders: &Folders, name: &str) -> io::Result<bool> {
    let path = path(folders, name);
    let text = read_start(&path, LONGEST).unwrap_or_default();
    let ours = String::from_utf8_lossy(&text)
        .lines()
        .any(|line| line.starts_with("Exec=") && line.contains("maia"));
    if ours {
        fs::remove_file(&path)?;
    }
    Ok(ours)
}

/// Has the bus of the session at `address` read its files again.
pub(crate) fn reload(address: Option<&str>) {
    if let Some(Ok(mut bus)) = address.map(Bus::connect) {
        // A bus that refuses reads them at the next login.
        let _ = bus.reload();
    }
}

/// `program` as one word for the bus, which reads the line as a shell does.
fn quoted(program: &Path) -> io::Result<Vec<u8>> {
    let bytes = program.as_os_str().as_bytes();
    if !program.is_absolute() || bytes.iter().any(u8::is_ascii_control) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"/._-+".contains(byte);
    if bytes.iter().all(plain) {
        return Ok(bytes.to_vec());
    }
    let mut out = vec![b'\''];
    for &byte in bytes {
        match byte {
            b'\'' => out.extend_from_slice(b"'\\''"),
            _ => out.push(byte),
        }
    }
    out.push(b'\'');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbus::testing::{folder, put as write};

    #[test]
    fn the_file_names_the_program_as_one_word() {
        let folders = Folders::below(&folder("service"));
        let place = path(&folders, "a.B");
        assert!(put(&folders, "a.B", Path::new("/opt/x/maia"), "--fm1").unwrap());
        assert_eq!(
            fs::read_to_string(&place).unwrap(),
            "[D-BUS Service]\nName=a.B\nExec=/opt/x/maia --fm1\n"
        );
        assert!(!put(&folders, "a.B", Path::new("/opt/x/maia"), "--fm1").unwrap());
        put(&folders, "a.B", Path::new("/it's my/maia"), "--fm1").unwrap();
        let text = fs::read_to_string(&place).unwrap();
        assert!(text.contains("Exec='/it'\\''s my/maia' --fm1\n"), "{text}");
        for bad in ["maia", "/a\nExec=/bin/sh"] {
            assert!(put(&folders, "a.B", Path::new(bad), "").is_err());
        }
        assert!(remove(&folders, "a.B").unwrap() && !place.exists());
        write(&place, "[D-BUS Service]\nName=a.B\nExec=/usr/bin/other\n");
        assert!(!remove(&folders, "a.B").unwrap() && place.exists());
    }
}
