//! Where things are kept, by the known folders of the system, and where programs are.

use std::env;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf, is_separator};

/// The folder of ours in each base directory. All but the settings are in one, which stays on
/// this computer.
pub(crate) const OUR_CONFIG: &str = "Maia";
pub(crate) const OUR_DATA: &str = r"Maia\Data";
pub(crate) const OUR_STATE: &str = r"Maia\State";
pub(crate) const OUR_CACHE: &str = r"Maia\Cache";

fn folder(variable: &str, otherwise: PathBuf) -> PathBuf {
    let named = env::var_os(variable).map(PathBuf::from);
    named.filter(|path| path.is_absolute()).unwrap_or(otherwise)
}

/// The person's base directories.
pub(crate) fn config(home: &Path) -> PathBuf {
    folder("APPDATA", home.join(r"AppData\Roaming"))
}

pub(crate) fn data(home: &Path) -> PathBuf {
    folder("LOCALAPPDATA", home.join(r"AppData\Local"))
}

pub(crate) fn state(home: &Path) -> PathBuf {
    data(home)
}

/// There is none.
pub(crate) fn runtime() -> Option<PathBuf> {
    None
}

pub(crate) fn cache(home: &Path) -> PathBuf {
    data(home)
}

pub(crate) fn thumbnails(cache: &Path) -> PathBuf {
    cache.join(OUR_CACHE).join("Thumbnails")
}

/// The data and the configuration directories of the system.
pub(crate) fn system_data() -> Vec<PathBuf> {
    Vec::new()
}

pub(crate) fn system_config() -> Vec<PathBuf> {
    Vec::new()
}

/// What the system is made of, and what everybody's programs and files are in.
pub(crate) fn needed() -> Vec<PathBuf> {
    /// Beside them at the top of the system's disk.
    const AT_THE_TOP: [&str; 13] = [
        "$Recycle.Bin",
        "$WinREAgent",
        "Boot",
        "Documents and Settings",
        "EFI",
        "Recovery",
        "System Volume Information",
        "Users",
        "bootmgr",
        "hiberfil.sys",
        "pagefile.sys",
        "swapfile.sys",
        "Users\\Default",
    ];
    let drive = top_of_drive(env::var_os("SystemDrive"));
    let windows = folder("SystemRoot", drive.join("Windows"));
    let mut all: Vec<PathBuf> = AT_THE_TOP.map(|name| drive.join(name)).to_vec();
    all.extend(["System32", "SysWOW64", "WinSxS"].map(|name| windows.join(name)));
    all.push(windows);
    let known = [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "CommonProgramFiles",
        "ProgramData",
        "PUBLIC",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
    ];
    let known = known.into_iter().filter_map(env::var_os).map(PathBuf::from);
    all.extend(known.filter(|path| path.is_absolute()));
    let home = crate::paths::home();
    all.extend(["AppData", r"AppData\LocalLow"].map(|name| home.join(name)));
    all.push(drive);
    all
}

/// What the sidebar of the system's file manager has besides the folders everyone has.
pub(crate) fn beside_known(_home: &Path) -> Vec<(&'static str, PathBuf)> {
    Vec::new()
}

/// Where programs are besides `PATH`: git, the program of GitHub and 7-Zip, as their installers put
/// them there for everybody or for one person. Who installs them while Maia runs need not start it
/// anew.
pub(crate) fn more_programs() -> Vec<PathBuf> {
    let everybodys = folder("ProgramFiles", r"C:\Program Files".into());
    let own = env::var_os("LOCALAPPDATA").map(|own| Path::new(&own).join("Programs"));
    let homes = [Some(everybodys), own].into_iter().flatten();
    homes
        .flat_map(|home| [r"Git\cmd", "GitHub CLI", "7-Zip"].map(|name| home.join(name)))
        .collect()
}

/// The folder of the system's own programs.
fn system() -> PathBuf {
    folder("SystemRoot", r"C:\Windows".into()).join("System32")
}

/// Whether `folder` is that one or below it. `PATH` may have it in any letters.
fn is_in_system(folder: &Path) -> bool {
    let small = |path: &Path| PathBuf::from(path.as_os_str().to_ascii_lowercase());
    small(folder).starts_with(small(&system()))
}

/// Where only an administrator puts programs.
pub(crate) fn trusted_programs() -> Vec<PathBuf> {
    vec![system()]
}

/// The program `name` in `folder`, when it is there and can be run.
///
/// Some programs of the system have the name of others: its `convert` changes disks, not pictures.
/// In the folder of the shop a program that is not installed is a name that opens the shop.
pub(crate) fn program_in(folder: &Path, name: &str) -> Option<PathBuf> {
    const NAMESAKES: [&str; 6] = ["bash", "convert", "find", "sort", "timeout", "tree"];
    if NAMESAKES.contains(&name) && is_in_system(folder) {
        return None;
    }
    if name.starts_with("python") && folder.ends_with("WindowsApps") {
        return None;
    }
    // What other systems call bsdtar is the only tar of this one.
    let name = match name {
        "bsdtar" if is_in_system(folder) => "tar",
        _ => name,
    };
    let whole = Path::new(name)
        .extension()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("exe"));
    let path = if whole {
        folder.join(name)
    } else {
        folder.join(format!("{name}.exe"))
    };
    Some(path).filter(|path| super::disk::is_program(path))
}

/// Whether a name can have a double quote in it.
pub(crate) const QUOTES_IN_NAMES: bool = false;

/// What the name of a variable begins with.
pub(crate) const VARIABLE: char = '%';

/// What a word of the shells is in quotes for. A backslash is part of every path.
pub(crate) const SPEAKS: &str = "\"'`$%^!&;,|<>()[]{}#=@";

/// Double quotes, as Explorer copies a path: no name has one, and every shell here knows them.
pub(crate) fn quote(path: &str) -> String {
    format!("\"{path}\"")
}

/// Whether `typed` begins with a drive: `C:`, `c:\Users`.
pub(crate) fn begins_drive(typed: &str) -> bool {
    let mut letters = typed.chars();
    letters
        .next()
        .is_some_and(|letter| letter.is_ascii_alphabetic())
        && letters.next() == Some(':')
        && letters.next().is_none_or(is_separator)
}

/// `path` with every part of it written: one from the top of the drive names the drive, and a
/// drive alone is the folder at its top.
pub(crate) fn whole(path: PathBuf) -> PathBuf {
    let mut parts = path.components();
    match (parts.next(), parts.next()) {
        (Some(Component::Prefix(_)), None) => {
            let mut top = path.into_os_string();
            top.push("\\");
            top.into()
        }
        (Some(Component::RootDir), _) => std::path::absolute(&path).unwrap_or(path),
        _ => path,
    }
}

/// `text` with the variables that it names, as `%NAME%`, replaced by what they hold.
/// Whoever writes `/` between folders means `\`.
pub(crate) fn expand(text: &str) -> OsString {
    let text = &text.replace('/', "\\");
    let mut out = OsString::new();
    let mut rest = text.as_str();
    while let Some((before, after)) = rest.split_once('%') {
        out.push(before);
        rest = after;
        match after.split_once('%') {
            Some((name, behind)) if env::var_os(name).is_some_and(|value| !value.is_empty()) => {
                out.push(env::var_os(name).unwrap_or_default());
                rest = behind;
            }
            _ => out.push("%"),
        }
    }
    out.push(rest);
    out
}

/// The top of the disk the system is on, which it names without a line at the end: `D:`.
fn top_of_drive(named: Option<OsString>) -> PathBuf {
    let named = named.and_then(|named| named.into_string().ok());
    let mut drive = named
        .map(|named| named.trim_end_matches(is_separator).to_owned())
        .filter(|named| named.len() == 2 && begins_drive(named))
        .unwrap_or("C:".into());
    drive.push('\\');
    drive.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::path_word;

    #[test]
    fn a_path_is_quoted_when_a_shell_would_read_something_in_it() {
        assert_eq!(path_word(r"C:\srv\a-b_c.txt"), r"C:\srv\a-b_c.txt");
        assert_eq!(path_word(r"C:\a b"), r#""C:\a b""#);
        assert_eq!(path_word(r"C:\a&b"), r#""C:\a&b""#);
    }

    #[test]
    fn names_that_are_known_are_replaced() {
        let root = env::var("SystemRoot").unwrap();
        assert_eq!(expand(r"%SystemRoot%\x"), format!(r"{root}\x").as_str());
        assert_eq!(
            expand("100% of %NOBODY_SET_THIS%/b"),
            r"100% of %NOBODY_SET_THIS%\b"
        );
    }

    #[test]
    fn nothing_leads_to_another_computer_but_what_is_there() {
        use crate::paths::leads_away;
        let leads = |from: &str, to: &str| leads_away(Path::new(from), Path::new(to));
        for to in [
            r"\\nas\share\x",
            "//nas/share",
            r"\\?\UNC\nas\share",
            r"\\.\pipe\x",
        ] {
            assert!(leads(r"C:\work", to), "{to}");
        }
        assert!(leads(r"\\other\share\y", r"\\nas\share\x"));
        assert!(!leads(r"\\NAS\share\y", r"\\nas\share\x"));
        assert!(!leads(r"C:\work", r"D:\x") && !leads(r"\\nas\share", r"C:\x"));
        assert!(!leads(r"C:\work", r"\\?\C:\x") && !leads(r"C:\work", r"a\b"));
    }

    #[test]
    fn the_disk_of_the_system_is_where_it_says() {
        let top = |named: &str| top_of_drive(Some(named.into()));
        assert_eq!(top("D:"), Path::new(r"D:\"));
        assert_eq!(top(r"e:\"), Path::new(r"e:\"));
        for unclear in ["", "D", r"\Windows", r"D:\Windows"] {
            assert_eq!(top(unclear), Path::new(r"C:\"), "{unclear}");
        }
        assert_eq!(top_of_drive(None), Path::new(r"C:\"));
    }

    #[test]
    fn drives_and_shares_are_typed_with_either_line() {
        let typed = |text: &str| whole(expand(text).into());
        for (text, path) in [
            ("c:", r"c:\"),
            ("C:/", r"C:\"),
            ("C:/Users/ann", r"C:\Users\ann"),
            ("//server/share/a", r"\\server\share\a"),
            (r"\\server\share", r"\\server\share"),
            ("notes", "notes"),
        ] {
            assert_eq!(typed(text), PathBuf::from(path), "{text}");
        }
        assert!(typed("/Windows").is_absolute() && typed("/Windows").ends_with("Windows"));
        assert!(begins_drive("d:") && begins_drive(r"d:\x") && begins_drive("d:/"));
        assert!(!begins_drive("d") && !begins_drive("d:x") && !begins_drive("1:"));
    }

    #[test]
    fn programs_that_only_share_a_name_are_not_found() {
        assert!(program_in(&system(), "cmd").is_some_and(|path| path.ends_with("cmd.exe")));
        assert!(program_in(&system(), "cmd.exe").is_some());
        assert_eq!(program_in(&system(), "convert"), None);
        assert_eq!(program_in(&system(), "drivers"), None);
        let small = PathBuf::from(system().as_os_str().to_ascii_lowercase());
        for folder in [system(), small] {
            assert!(program_in(&folder, "bsdtar").is_some_and(|path| path.ends_with("tar.exe")));
            assert_eq!(program_in(&folder, "sort"), None);
        }
    }
}
