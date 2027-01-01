//! Opening files and addresses the way the shell of Windows does. It heeds the mark that files from
//! the internet have, and asks before it runs one of those.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;
use std::ptr::null_mut;

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    OAIF_EXEC, OAIF_HIDE_REGISTRATION, OPENASINFO, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    SHOpenFolderAndSelectItems, SHOpenWithDialog, SHParseDisplayName, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};

use crate::sys::system::apartment::Apartment;
use crate::sys::system::disk::whole;
use crate::sys::system::trash;
use crate::sys::system::wide::{error, plain, pointer, text};

/// Addresses that a link may lead to. Others start programs that were never made for what a
/// stranger writes.
const SCHEMES: [&str; 3] = ["http:", "https:", "mailto:"];

/// Opens a file or folder with the program that is set for it, or the Recycle Bin.
pub fn open(path: &Path) -> io::Result<()> {
    if path == Path::new(trash::FRONT) {
        return execute(None, path.as_os_str(), None, None);
    }
    let path = whole(path)?;
    let folder = path.parent().map(Path::to_owned);
    match meant(&path) {
        Some(what) => execute(None, &what, None, folder.as_deref()),
        None => choose_program(&path),
    }
}

/// What the shell takes for `path` and nothing else. It would rather open "x.exe" than the "x"
/// beside it, so a folder ends in a stroke. `None` for a file where only a person can say it.
fn meant(path: &Path) -> Option<OsString> {
    /// The endings that it tries.
    const TRIED: [&str; 6] = ["pif", "com", "exe", "bat", "lnk", "cmd"];
    if path.is_dir() {
        return Some(path.join("").into_os_string());
    }
    let is_there = |ending: &&str| path.with_extension(ending).symlink_metadata().is_ok();
    let is_unsure = path.extension().is_none() && TRIED.iter().any(is_there);
    (!is_unsure).then(|| path.as_os_str().to_owned())
}

/// Shows `path` in Explorer: chosen in its folder, or in the list of the drives when it is the top
/// of one. This goes to Explorer whichever program folders open in. So does the Recycle Bin, which is
/// opened.
pub fn show(path: &Path) -> io::Result<()> {
    if path == Path::new(trash::FRONT) {
        return open(path);
    }
    // Not every Windows knows a path here that begins with `\\?\`.
    let path = text(plain(&whole(path)?).as_os_str())?;
    let _shell = Apartment::enter();
    let mut item: *mut ITEMIDLIST = null_mut();
    // SAFETY: the text lives until the call is back, which sets `item` when it worked.
    unsafe { SHParseDisplayName(pointer(&path), None, &raw mut item, 0, None) }
        .map_err(|why| error(&why))?;
    // SAFETY: the item was made above. With nothing named in it, it is itself what is chosen.
    let shown = unsafe { SHOpenFolderAndSelectItems(item, None, 0) };
    // SAFETY: it is ours, and nobody uses it after this.
    unsafe { CoTaskMemFree(Some(item.cast())) };
    shown.map_err(|why| error(&why))
}

/// Opens a web page or a mail to write.
pub fn open_address(address: &str) -> io::Result<()> {
    let start = address
        .get(..8.min(address.len()))
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !SCHEMES.iter().any(|scheme| start.starts_with(scheme)) || address.contains(char::is_control)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "This is no address of a page",
        ));
    }
    execute(None, OsStr::new(address), None, None)
}

/// Has the program that is set for the file print it.
pub fn print(path: &Path) -> io::Result<()> {
    let path = whole(path)?;
    let folder = path.parent().map(Path::to_owned);
    execute(Some("print"), path.as_os_str(), None, folder.as_deref())
}

/// Runs the program at `program` in `folder`, as if it had been opened there.
pub fn run(program: &Path, arguments: &[OsString], folder: &Path) -> io::Result<()> {
    let program = whole(program)?;
    let ending = program.extension().unwrap_or_default().to_ascii_lowercase();
    if !arguments.is_empty() && ending != "exe" && ending != "com" {
        // A script reads its line again and again, and would take a name for a command.
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Only a program can be given files",
        ));
    }
    let mut line = OsString::new();
    for argument in arguments {
        push_quoted(&mut line, argument)?;
    }
    execute(
        None,
        program.as_os_str(),
        Some(&line),
        Some(&whole(folder)?),
    )
}

/// What can be started with the rights of an administrator.
const RAISED: [&str; 5] = ["exe", "com", "bat", "cmd", "msc"];

/// What in the path of a script Windows does not start as it is written. It does that with
/// `cmd.exe /C "PATH"`, which puts the value of a variable in for `%`, and takes the quotes off when
/// it finds one of the others: a folder called `a & b` would then run `b`.
const TAKEN_APART: [char; 7] = ['&', '|', '<', '>', '^', '@', '%'];

/// It takes them off as well when there is no space at all, and then these end a name.
const ENDS: [char; 5] = ['(', ')', ',', ';', '='];

/// The first sign in the path of a script for which it would not be this script that runs.
fn misread(path: &Path) -> Option<char> {
    let words = path.to_string_lossy();
    let is_quoted = words.contains(' ');
    let is_wrong = |sign: &char| TAKEN_APART.contains(sign) || !is_quoted && ENDS.contains(sign);
    words.chars().find(is_wrong)
}

/// Starts the program or script at `path` with the rights of an administrator. Windows asks the
/// person first, on a screen that no program can press a button on, and says whose program it is.
/// Maia itself gets no such rights.
pub fn run_as_administrator(path: &Path) -> io::Result<()> {
    let path = whole(path)?;
    let ending = path.extension().unwrap_or_default().to_ascii_lowercase();
    if !RAISED.iter().any(|known| ending == *known) || !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "It is no program",
        ));
    }
    let is_script = ending == "bat" || ending == "cmd";
    if let Some(sign) = misread(&path).filter(|_| is_script) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Windows cannot do that for a script with {sign} in its path"),
        ));
    }
    let folder = path.parent().map(Path::to_owned);
    execute(Some("runas"), path.as_os_str(), None, folder.as_deref())
}

/// Shows the list of Windows with the programs that can open the file, to open it once.
pub fn choose_program(path: &Path) -> io::Result<()> {
    let path = text(whole(path)?.as_os_str())?;
    let about = OPENASINFO {
        pcszFile: pointer(&path),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_EXEC | OAIF_HIDE_REGISTRATION,
    };
    let _shell = Apartment::enter();
    // SAFETY: `about` and the path in it are live locals, and it belongs to no window.
    let answer = unsafe { SHOpenWithDialog(None, &raw const about) };
    match answer {
        // The person closed it.
        Err(closed) if closed.code().0 as u32 == 0x8007_04c7 => Ok(()),
        answer => answer.map_err(|why| error(&why)),
    }
}

/// Adds `argument` to a line of arguments so that a program reads it back as it is.
fn push_quoted(line: &mut OsString, argument: &OsStr) -> io::Result<()> {
    let words = argument.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    if !line.is_empty() {
        line.push(" ");
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for letter in words.chars() {
        if letter == '"' {
            // Those before a quote are doubled, and the quote gets one of its own.
            out.extend(std::iter::repeat_n('\\', slashes + 1));
        }
        slashes = if letter == '\\' { slashes + 1 } else { 0 };
        out.push(letter);
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
    line.push(out);
    Ok(())
}

fn execute(
    verb: Option<&str>,
    what: &OsStr,
    arguments: Option<&OsStr>,
    folder: Option<&Path>,
) -> io::Result<()> {
    let what = text(what)?;
    let verb = verb.map(HSTRING::from);
    let arguments = arguments.map(text).transpose()?;
    let folder = folder.map(|folder| text(folder.as_os_str())).transpose()?;
    let to = |text: &Option<HSTRING>| text.as_ref().map_or(PCWSTR::null(), pointer);
    let mut about = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // The thread may end as soon as this is back.
        fMask: SEE_MASK_NOASYNC,
        lpVerb: to(&verb),
        lpFile: pointer(&what),
        lpParameters: to(&arguments),
        lpDirectory: to(&folder),
        nShow: SW_SHOWNORMAL.0,
        ..SHELLEXECUTEINFOW::default()
    };
    let _shell = Apartment::enter();
    // SAFETY: `about` says its own size, and every text in it lives until the end of this function.
    let answer = unsafe { ShellExecuteExW(&raw mut about) };
    match answer {
        // Windows asked, and the person said no.
        Err(refused) if refused.code().0 as u32 == 0x8007_04c7 => Ok(()),
        answer => answer.map_err(|why| error(&why)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::UI::Shell::CommandLineToArgvW;

    #[test]
    fn a_program_beside_what_is_opened_is_not_taken_for_it() {
        let at = std::env::temp_dir().join(format!("maia-meant-{}", std::process::id()));
        std::fs::create_dir_all(at.join("Photos")).unwrap();
        for name in ["Photos.exe", "notes", "letter"] {
            std::fs::write(at.join(name), "").unwrap();
        }
        let folder = meant(&at.join("Photos")).unwrap();
        assert!(folder.to_str().unwrap().ends_with(r"\Photos\"));
        for name in ["Photos.exe", "notes", "letter"] {
            assert_eq!(meant(&at.join(name)).unwrap(), at.join(name));
        }
        std::fs::write(at.join("notes.bat"), "").unwrap();
        assert_eq!(meant(&at.join("notes")), None);
        assert_eq!(meant(Path::new(r"C:\")).unwrap(), r"C:\");
        std::fs::remove_dir_all(at).unwrap();
    }

    /// The arguments in `line` after the first, as programs of Windows take it apart.
    fn read_back(line: &OsStr) -> Vec<OsString> {
        let line = HSTRING::from(line);
        let mut count = 0;
        // SAFETY: the line lives through the call. What comes back is `count` texts that end in a
        // nul, in one block, which is given back once.
        unsafe {
            let all = CommandLineToArgvW(&line, &raw mut count);
            let texts = (1..count as usize).map(|at| (*all.add(at)).to_hstring().to_os_string());
            let texts = texts.collect();
            LocalFree(Some(HLOCAL(all.cast())));
            texts
        }
    }

    #[test]
    fn whatever_the_arguments_are_a_program_reads_the_same() {
        maia_testkit::cases(500, |dice| {
            let mut arguments = dice.several(5, |dice| dice.text(8));
            arguments.push(r"C:\a b\".repeat(dice.below(3)));
            let mut line = OsString::from("x.exe");
            for argument in &arguments {
                push_quoted(&mut line, OsStr::new(argument)).unwrap();
            }
            let arguments: Vec<OsString> = arguments.into_iter().map(Into::into).collect();
            assert_eq!(read_back(&line), arguments);
        });
    }

    #[test]
    fn arguments_are_read_back_as_they_were() {
        let mut line = OsString::new();
        for argument in ["a b", r"C:\x\", "say \"hi\"", r"\"] {
            push_quoted(&mut line, OsStr::new(argument)).unwrap();
        }
        assert_eq!(line, r#""a b" "C:\x\\" "say \"hi\"" "\\""#);
    }

    #[test]
    fn only_pages_and_mails_are_addresses() {
        for address in [
            "ms-msdt:/id x",
            "file:///c:/x.exe",
            r"C:\x.exe",
            "javascript:x",
            "",
            "https:\n",
        ] {
            assert!(open_address(address).is_err(), "{address}");
        }
    }

    /// None of these may come to a question of Windows: a test would wait for it for ever.
    #[test]
    fn only_programs_that_are_there_get_more_rights() {
        let at = std::env::temp_dir().join(format!("maia-raised-{}", std::process::id()));
        std::fs::create_dir_all(at.join("folder.exe")).unwrap();
        for name in ["letter.txt", "page.html", "tool", "code.ps1"] {
            std::fs::write(at.join(name), "").unwrap();
        }
        let scripts = ["a & b.cmd", "50%.bat", "a^b.cmd", "me@home.BAT"];
        for name in scripts {
            std::fs::write(at.join(name), "").unwrap();
        }
        std::fs::write(at.join("tool.exe"), "").unwrap();
        for name in [
            "letter.txt",
            "page.html",
            "tool",
            "code.ps1",
            "folder.exe",
            "gone.exe",
        ]
        .into_iter()
        .chain(scripts)
        {
            let why = run_as_administrator(&at.join(name)).unwrap_err();
            assert_eq!(why.kind(), io::ErrorKind::InvalidInput, "{name}");
        }
        std::fs::remove_dir_all(at).unwrap();
    }

    /// As tried on a real Windows with a script of each name, which ran or did not.
    #[test]
    fn a_script_runs_only_where_its_path_is_read_as_it_is_written() {
        for (path, sign) in [
            (r"C:\a\b.cmd", None),
            (r"C:\Program Files (x86)\a, b; c=d!.cmd", None),
            (r"C:\my files\setup(1).cmd", None),
            (r"C:\a\#$'+-._`{}[]~!ä.cmd", None),
            (r"C:\a\setup(1).cmd", Some('(')),
            (r"C:\a,b\c.cmd", Some(',')),
            (r"C:\a;b\c.cmd", Some(';')),
            (r"C:\a=b\c.cmd", Some('=')),
            (r"C:\a & calc\b.cmd", Some('&')),
            (r"C:\a&calc\b.cmd", Some('&')),
            (r"C:\a b\%TEMP%.cmd", Some('%')),
            (r"C:\a b\c^.cmd", Some('^')),
            (r"C:\a b\@.cmd", Some('@')),
        ] {
            assert_eq!(misread(Path::new(path)), sign, "{path}");
        }
    }

    #[test]
    fn a_script_gets_no_files() {
        let why = run(Path::new(r"C:\x.bat"), &["a & b".into()], Path::new(r"C:\")).unwrap_err();
        assert_eq!(why.kind(), io::ErrorKind::InvalidInput);
    }
}
