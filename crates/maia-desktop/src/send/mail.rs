//! A new mail with files attached to it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use maia_base::uri;

use crate::mime::Launcher;

/// The most files put in one command: past this the kernel may refuse it.
const MOST: usize = 500;

/// Mail programs that take attachments on their command line.
const KNOWN: [&str; 6] = [
    "thunderbird",
    "betterbird",
    "evolution",
    "kmail",
    "claws-mail",
    "geary",
];

/// Opens a new mail with `files`, absolute paths, attached.
pub fn write(launcher: &Launcher, files: &[PathBuf]) -> Result<(), String> {
    if files.len() > MOST {
        return Err("Those are too many files for one mail".into());
    }
    let tools = launcher.tools();
    let program = launcher.mail_command();
    // Without a program named for it, `xdg-email` finds one that is installed.
    if program.is_none() && !KNOWN.iter().any(|name| tools.have(name)) {
        return Err("No mail app is set up".into());
    }
    let command = command(files, tools.have("xdg-email"), program.as_deref());
    let command = command.ok_or("Attaching files to an email needs xdg-email")?;
    launcher.run_command(launcher.home(), &command)
}

/// The command for it: `xdg-email` when it is there, else the mail program itself when it is
/// one that takes attachments. `program` is its command, options and all.
fn command(
    files: &[PathBuf],
    xdg_email: bool,
    program: Option<&[OsString]>,
) -> Option<Vec<OsString>> {
    let attach = |file: &PathBuf| ["--attach".into(), file.into()];
    if xdg_email {
        let files = files.iter().flat_map(attach);
        return Some(
            [OsString::from("xdg-email")]
                .into_iter()
                .chain(files)
                .collect(),
        );
    }
    let program = program?;
    // The program's name, or the application that `flatpak run` and the like start.
    let named = |known: &&&str| {
        program.iter().any(|word| {
            let name = Path::new(word).file_name().unwrap_or_default();
            let name = name.to_string_lossy().to_lowercase();
            name == **known || name.rsplit('.').next() == Some(**known)
        })
    };
    let known = KNOWN.iter().find(named)?;
    let addresses = files.iter().map(|file| uri::from_path(file));
    let mut command = program.to_vec();
    match *known {
        "thunderbird" | "betterbird" => {
            let files: Vec<String> = addresses.collect();
            command.push("-compose".into());
            command.push(format!("attachment='{}'", files.join(",")).into());
        }
        "evolution" | "geary" => {
            let files: Vec<String> = addresses.map(|file| format!("attach={file}")).collect();
            command.push(format!("mailto:?{}", files.join("&")).into());
        }
        "kmail" => command.extend(addresses.flat_map(|file| ["--attach".into(), file.into()])),
        // It takes all of them after one option.
        _ => {
            command.push("--attach".into());
            command.extend(files.iter().map(OsString::from));
        }
    }
    Some(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mime::Catalogue;
    use crate::place::{Folders, Session};
    use crate::sys::testing::{calls, stand_in};
    use crate::testing::{folder, put, until};
    use maia_base::tool::Tools;
    use std::sync::Arc;

    fn line(xdg_email: bool, program: &str) -> Option<String> {
        let files = ["/u/Q3 report.pdf".into(), "/u/photo,1.jpg".into()];
        let program: Vec<OsString> = program.split(' ').map(OsString::from).collect();
        let command = command(&files, xdg_email, Some(&program))?;
        let words: Vec<_> = command.iter().map(|word| word.to_string_lossy()).collect();
        Some(words.join("|"))
    }

    #[test]
    fn each_program_takes_files_its_own_way() {
        let both = "--attach|/u/Q3 report.pdf|--attach|/u/photo,1.jpg";
        assert_eq!(line(true, "x"), Some(format!("xdg-email|{both}")));
        let thunderbird = "-compose|attachment='file:///u/Q3%20report.pdf,file:///u/photo%2C1.jpg'";
        assert_eq!(
            line(false, "thunderbird"),
            Some(format!("thunderbird|{thunderbird}"))
        );
        let flatpak = "/usr/bin/flatpak run --branch=stable org.mozilla.Thunderbird";
        let expected = format!("{}|{thunderbird}", flatpak.replace(' ', "|"));
        assert_eq!(line(false, flatpak), Some(expected));
        let evolution = "mailto:?attach=file:///u/Q3%20report.pdf&attach=file:///u/photo%2C1.jpg";
        assert_eq!(
            line(false, "evolution"),
            Some(format!("evolution|{evolution}"))
        );
        let kmail = "--attach|file:///u/Q3%20report.pdf|--attach|file:///u/photo%2C1.jpg";
        assert_eq!(line(false, "kmail"), Some(format!("kmail|{kmail}")));
        let claws = "claws-mail|--compose|--attach|/u/Q3 report.pdf|/u/photo,1.jpg";
        assert_eq!(line(false, "claws-mail --compose").as_deref(), Some(claws));
        assert_eq!(
            line(false, "firefox"),
            None,
            "a browser cannot attach files"
        );
    }

    #[test]
    fn the_program_set_for_mail_is_used() {
        let at = folder("mail");
        let folders = Folders::below(&at);
        let programs = at.join("programs");
        let tools = Tools::stand_ins(&programs);
        let entry = |exec: &str| {
            format!(
                "[Desktop Entry]\nType=Application\nName=M\nExec={exec} %u\nMimeType=x-scheme-handler/mailto;\n"
            )
        };
        let launcher = || {
            let catalogue = Catalogue::new(folders.clone(), Session::bare(), tools.clone());
            Launcher::new(
                Arc::new(catalogue),
                folders.clone(),
                Session::bare(),
                tools.clone(),
            )
        };
        std::fs::create_dir_all(&folders.home).unwrap();
        let files = ["/u/a.txt".into()];
        assert_eq!(
            write(&launcher(), &files).unwrap_err(),
            "No mail app is set up"
        );
        for name in ["thunderbird", "firefox"] {
            stand_in(&programs, name, "");
        }
        let desktop = folders.data.join("applications/m.desktop");
        put(&desktop, entry("firefox"));
        let said = write(&launcher(), &files).unwrap_err();
        assert_eq!(crate::needs::program_in(&said), Some("xdg-email"), "{said}");
        put(&desktop, entry("thunderbird"));
        write(&launcher(), &files).unwrap();
        let ran = || calls(&programs).join("\n");
        until("it runs", || {
            ran() == "thunderbird -compose attachment='file:///u/a.txt'"
        });
        stand_in(&programs, "xdg-email", "");
        write(&launcher(), &files).unwrap();
        until("it runs", || ran() == "xdg-email --attach /u/a.txt");
        let many = vec![PathBuf::from("/x"); MOST + 1];
        assert!(write(&launcher(), &many).unwrap_err().contains("too many"));
    }
}
