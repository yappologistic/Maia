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

/// Where a file for the name that is not ours waits meanwhile. The bus does not read it there.
fn aside(path: &Path) -> PathBuf {
    path.with_extension("service.before-maia")
}

/// Whether a service file starts a Maia: nothing else is started with these words.
fn is_ours(text: &[u8]) -> bool {
    let text = String::from_utf8_lossy(text);
    let mut lines = text.lines().filter(|line| line.starts_with("Exec="));
    lines.any(|line| line.ends_with(" --fm1") || line.ends_with(" --portal"))
}

/// Has the bus start `program` with `arguments` for `name`. True when the file changed. One that
/// starts something else is put aside.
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
    let there = read_start(&path, LONGEST);
    if there.as_deref() == Some(&text) {
        return Ok(false);
    }
    if fs::symlink_metadata(&path).is_ok() && !there.is_some_and(|there| is_ours(&there)) {
        fs::rename(&path, aside(&path))?;
    }
    write_whole(&path, &text).map(|()| true)
}

/// Takes the file for `name` away when it starts a Maia, and puts back the one that was there
/// before. True when it did.
pub(crate) fn remove(folders: &Folders, name: &str) -> io::Result<bool> {
    let path = path(folders, name);
    let text = read_start(&path, LONGEST).unwrap_or_default();
    if !is_ours(&text) {
        return Ok(false);
    }
    match fs::rename(aside(&path), &path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::remove_file(&path)?,
        put_back => put_back?,
    }
    Ok(true)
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
    use crate::testing::{folder, put as write};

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
    }

    #[test]
    fn what_somebody_else_wrote_comes_back() {
        let folders = Folders::below(&folder("service-other"));
        let place = path(&folders, "a.B");
        // The name can stand in the path of another program.
        let theirs = "[D-BUS Service]\nName=a.B\nExec=/srv/maia/bin/other --service\n";
        write(&place, theirs);
        assert!(!remove(&folders, "a.B").unwrap());
        assert_eq!(fs::read_to_string(&place).unwrap(), theirs);
        for program in ["/opt/one/maia", "/opt/Maia-1.AppImage"] {
            assert!(put(&folders, "a.B", Path::new(program), "--fm1").unwrap());
        }
        assert!(fs::read_to_string(&place).unwrap().contains("/opt/Maia-1"));
        assert!(remove(&folders, "a.B").unwrap());
        assert_eq!(fs::read_to_string(&place).unwrap(), theirs);
        assert_eq!(fs::read_dir(place.parent().unwrap()).unwrap().count(), 1);
    }
}
