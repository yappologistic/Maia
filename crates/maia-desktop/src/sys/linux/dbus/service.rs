//! Files that tell the session bus which program to start for a name.

use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use maia_base::files::{read_start, write_whole};

use super::Bus;
use crate::place::Folders;

/// Starts the program `$2` with `$4`, as the file `$1` for the bus says. A package or a file that is
/// deleted takes the program away and leaves that file, which hides the one of the system. So where
/// the program is gone, the file goes too, with `$3`, the one for the portal, if there is one; what
/// was there before comes back, and the call goes to the next program that has a file for the name.
///
/// It has no braces after a dollar and no single quotes, as systemd would read the ones itself where
/// the bus has it start programs, and the others end the word that this is.
const START: &str = r#"[ -x "$2" ] && exec "$2" "$4"; \
exec 2>/dev/null; mv "$1.before-maia" "$1" || rm -f "$1"; \
busctl --user call org.freedesktop.DBus / org.freedesktop.DBus ReloadConfig; \
if [ "$3" ]; then rm -f "$3"; systemctl --user try-restart xdg-desktop-portal; exit 1; fi; \
n=$(basename "$1" .service); d=$XDG_DATA_DIRS; [ "$d" ] || d=/usr/local/share:/usr/share; \
set -- "$1"; IFS=:; for d in $d; do set -- "$@" "$d"/dbus-1/services/*.service; done; unset IFS; \
f=$(grep -lsx -- "Name=$n" "$@" | head -n 1); [ "$f" ] && eval "exec $(sed -n s/^Exec=//p "$f")""#;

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

/// Has the bus start `program` with `option` for `name`. True when the file changed. One that
/// starts something else is put aside. `along` is a file that goes with this one, once the
/// program is no longer there.
pub(crate) fn put(
    folders: &Folders,
    name: &str,
    program: &Path,
    option: &str,
    along: Option<&Path>,
) -> io::Result<bool> {
    let path = path(folders, name);
    if !program.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut text = format!("[D-BUS Service]\nName={name}\nExec=/bin/sh -c ").into_bytes();
    let start = START.replace("\\\n", "");
    let along = along.map_or(&b""[..], |along| along.as_os_str().as_bytes());
    let (file, program) = (path.as_os_str().as_bytes(), program.as_os_str().as_bytes());
    for word in [start.as_bytes(), b"maia", file, program, along] {
        text.extend(quoted(word)?);
        text.push(b' ');
    }
    text.extend_from_slice(format!("{option}\n").as_bytes());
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

/// `bytes` as one word for the bus, which reads the line as a shell does.
///
/// There is no backslash in it: dbus-daemon takes two in the file for one, and dbus-broker takes
/// them as they are, so no word with one is right for both.
fn quoted(bytes: &[u8]) -> io::Result<Vec<u8>> {
    if bytes
        .iter()
        .any(|byte| byte.is_ascii_control() || *byte == b'\\')
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"/._-+".contains(byte);
    if !bytes.is_empty() && bytes.iter().all(plain) {
        return Ok(bytes.to_vec());
    }
    let mut out = vec![b'\''];
    for &byte in bytes {
        match byte {
            b'\'' => out.extend_from_slice(b"'\"'\"'"),
            _ => out.push(byte),
        }
    }
    out.push(b'\'');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::linux::dbus::Message;
    use crate::sys::linux::dbus::testing::PrivateBus;
    use crate::testing::{calls, folder, put as write, stand_in};
    use std::time::Duration;

    #[test]
    fn the_file_names_the_program_as_one_word() {
        let folders = Folders::below(&folder("service"));
        let place = path(&folders, "a.B");
        assert!(put(&folders, "a.B", Path::new("/opt/x/maia"), "--fm1", None).unwrap());
        assert_eq!(
            fs::read_to_string(&place).unwrap(),
            format!(
                "[D-BUS Service]\nName=a.B\nExec=/bin/sh -c '{}' maia {} /opt/x/maia '' --fm1\n",
                START.replace("\\\n", ""),
                place.display()
            )
        );
        assert!(!put(&folders, "a.B", Path::new("/opt/x/maia"), "--fm1", None).unwrap());
        put(&folders, "a.B", Path::new("/it's my/maia"), "--fm1", None).unwrap();
        let text = fs::read_to_string(&place).unwrap();
        assert!(text.contains(" '/it'\"'\"'s my/maia' '' --fm1\n"), "{text}");
        for bad in ["maia", "/a\nExec=/bin/sh", "/a\\b/maia"] {
            assert!(put(&folders, "a.B", Path::new(bad), "", None).is_err());
        }
        assert!(remove(&folders, "a.B").unwrap() && !place.exists());
    }

    /// Calls `name` on a bus whose files are in `folders`, and says what the bus started.
    fn started(at: &Path, name: &str) -> Option<Vec<String>> {
        let private = PrivateBus::start(at)?;
        let call = Message::call(name, "/x", name, "Show");
        // Nothing here takes the name, so there is no answer.
        let answer = private.connect().call(&call, Duration::from_secs(5));
        assert!(answer.is_err());
        Some(calls(&at.join("tools")))
    }

    #[test]
    fn the_next_program_answers_when_maia_was_deleted() {
        let at = folder("service-gone");
        let folders = Folders::below(&at);
        let (tools, name) = (at.join("tools"), "org.maia.Test");
        for tool in ["maia", "files", "busctl"] {
            // One that ended well would be waited for.
            stand_in(&tools, tool, "exit 1");
        }
        let files = tools.join("files");
        let theirs = folders.data_dirs[0].join("dbus-1/services/files.service");
        let system = format!(
            "[D-BUS Service]\nName={name}\nExec={} 'a b' --service\n",
            files.display()
        );
        write(&theirs, system);
        let maia = tools.join("maia");
        put(&folders, name, &maia, "--fm1", None).unwrap();
        let Some(calls) = started(&at, name) else {
            return;
        };
        assert_eq!(calls, ["maia --fm1"]);
        // Its package is removed, and nobody tells the person's own files.
        fs::remove_file(&maia).unwrap();
        let calls = started(&at, name).unwrap();
        assert_eq!(calls.last().unwrap(), "files a b --service");
        assert!(!path(&folders, name).exists());
    }

    #[test]
    fn the_bus_starts_a_maia_in_any_folder() {
        let at = folder("service-odd");
        let folders = Folders::below(&at);
        stand_in(&at.join("tools"), "busctl", "");
        for name in ["it's my", "a $HOME ${x} %u", "\"caf\u{e9}\" `x`;#"] {
            let own = at.join(name);
            stand_in(&own, "maia", "exit 1");
            put(&folders, "org.maia.Test", &own.join("maia"), "--fm1", None).unwrap();
            if started(&at, "org.maia.Test").is_none() {
                return;
            }
            assert_eq!(calls(&own), ["maia --fm1"], "{name}");
        }
    }

    #[test]
    fn the_portals_file_goes_with_a_maia_that_was_deleted() {
        let at = folder("service-portal-gone");
        let folders = Folders::below(&at);
        for tool in ["busctl", "systemctl"] {
            stand_in(&at.join("tools"), tool, "");
        }
        let (name, along) = ("org.maia.Test", at.join("maia.portal"));
        let theirs = "[D-BUS Service]\nName=org.maia.Test\nExec=/bin/false\n";
        write(&path(&folders, name), theirs);
        write(&along, "x");
        put(
            &folders,
            name,
            &at.join("gone/maia"),
            "--portal",
            Some(&along),
        )
        .unwrap();
        let Some(calls) = started(&at, name) else {
            return;
        };
        assert_eq!(
            calls.last().unwrap(),
            "systemctl --user try-restart xdg-desktop-portal"
        );
        assert!(!along.exists());
        assert_eq!(fs::read_to_string(path(&folders, name)).unwrap(), theirs);
    }

    #[test]
    fn what_somebody_else_wrote_comes_back() {
        let folders = Folders::below(&folder("service-other"));
        let place = path(&folders, "a.B");
        // A folder in there can have the name.
        let theirs = "[D-BUS Service]\nName=a.B\nExec=/home/ada/maia/bin/other --service\n";
        write(&place, theirs);
        assert!(!remove(&folders, "a.B").unwrap());
        assert_eq!(fs::read_to_string(&place).unwrap(), theirs);
        for program in ["/opt/one/maia", "/opt/Maia-1.AppImage"] {
            assert!(put(&folders, "a.B", Path::new(program), "--fm1", None).unwrap());
        }
        assert!(fs::read_to_string(&place).unwrap().contains("/opt/Maia-1"));
        assert!(remove(&folders, "a.B").unwrap());
        assert_eq!(fs::read_to_string(&place).unwrap(), theirs);
        assert_eq!(fs::read_dir(place.parent().unwrap()).unwrap().count(), 1);
    }
}
