//! The same change with an administrator's rights, for what the person may not do as themselves:
//! one command of the system, run by `pkexec`, which asks for the password itself.

use std::ffi::OsString;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::files::mounted_within;
use maia_base::tool::{Tool, Tools};
use maia_base::work::Cancel;
use rustix::fs::{CWD, FileType, Mode, OFlags, fstat, openat};

use crate::job::name_of;

/// What is done as administrator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Errand {
    /// Copies things into a folder.
    Copy(Vec<PathBuf>, PathBuf),
    /// Moves things into a folder.
    Move(Vec<PathBuf>, PathBuf),
    /// Deletes things for good.
    Delete(Vec<PathBuf>),
    /// Makes this folder.
    NewFolder(PathBuf),
    /// Makes this empty file.
    NewFile(PathBuf),
    /// Gives something another name in its folder.
    Rename(PathBuf, PathBuf),
    /// Changes who owns things and what may be done with them, see
    /// [`permissions::Change`](crate::permissions::Change).
    Permissions {
        /// Of what.
        paths: Vec<PathBuf>,
        /// A new owner and group as `chown` takes them: "ann:staff", ":staff".
        owner: Option<String>,
        /// What `chmod` turns on and off: "u+rwX,g-w".
        mode: Option<String>,
        /// All that is inside as well.
        deep: bool,
    },
}

/// Whether it can be offered.
pub fn available(tools: &Tools) -> bool {
    tools.find_trusted("pkexec").is_some()
}

/// Things held open for a command that would follow a link: whoever puts one in the place of
/// what the person chose, while the password is typed, changes nothing.
#[derive(Debug, Default)]
struct Held {
    open: Vec<OwnedFd>,
    /// What the command is given, and what that stands for.
    names: Vec<(PathBuf, PathBuf)>,
}

impl Held {
    /// Holds `paths`, and leaves links out: what they lead to is not what was chosen.
    fn of(paths: &[PathBuf]) -> Self {
        /// Beyond these, a path is all that is given.
        const MOST: usize = 256;
        let mut held = Self::default();
        for path in paths {
            let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            let open = (held.open.len() < MOST).then(|| openat(CWD, path, flags, Mode::empty()));
            let kind = |file| fstat(file).map(|about| FileType::from_raw_mode(about.st_mode));
            // One in a folder that only an administrator may look into cannot be held.
            let Some(Ok(file)) = open else {
                if !path.is_symlink() {
                    held.names.push((path.clone(), path.clone()));
                }
                continue;
            };
            let place = format!("/proc/{}/fd/{}", std::process::id(), file.as_raw_fd());
            match kind(&file) {
                Ok(FileType::Symlink) => continue,
                // The dot is for a `chmod` that goes into no folder it reaches by a link.
                Ok(FileType::Directory) => {
                    held.names.push((format!("{place}/.").into(), path.clone()));
                }
                _ => held.names.push((place.into(), path.clone())),
            }
            held.open.push(file);
        }
        held
    }

    /// What a command said, with the paths that the person knows.
    fn said(&self, error: &io::Error) -> io::Error {
        let mut text = maia_base::say::error(error);
        // The last first, as "fd/12" begins with "fd/1".
        for (place, path) in self.names.iter().rev() {
            text = text.replace(&*place.to_string_lossy(), &path.to_string_lossy());
        }
        io::Error::new(error.kind(), text)
    }
}

/// A command: its name and what it is given.
type Command = (&'static str, Vec<OsString>);

impl Errand {
    /// The commands that do it, one after the other.
    ///
    /// None of them writes over anything: what is in the way of a copy or a move keeps its
    /// contents under "name.~1~".
    /// `held` is what may be given to a command that follows links.
    fn commands(&self, held: &[PathBuf]) -> Vec<Command> {
        let flags = |flags: &[&str], paths: &[&Path]| -> Vec<OsString> {
            let flags = flags.iter().map(OsString::from);
            let paths = paths.iter().map(|path| path.as_os_str().to_owned());
            // Whatever a file is called, after this it is a file.
            flags.chain([OsString::from("--")]).chain(paths).collect()
        };
        let all = |paths: &[PathBuf]| -> Vec<OsString> {
            paths
                .iter()
                .map(|path| path.clone().into_os_string())
                .collect()
        };
        let into = |first: &[&str], sources: &[PathBuf], folder: &Path| {
            let mut target = OsString::from("--target-directory=");
            target.push(folder);
            let mut args: Vec<OsString> = first.iter().map(OsString::from).collect();
            args.extend(["--backup=numbered".into(), target, "--".into()]);
            args.extend(all(sources));
            args
        };
        match self {
            Self::Copy(sources, folder) => vec![("cp", into(&["-a"], sources, folder))],
            Self::Move(sources, folder) => vec![("mv", into(&[], sources, folder))],
            Self::Delete(paths) => {
                // A disk mounted inside is not theirs to lose, and `run` looks for one first.
                let mut args = flags(&["-rf", "--one-file-system"], &[]);
                args.extend(all(paths));
                vec![("rm", args)]
            }
            Self::NewFolder(path) => vec![("mkdir", flags(&[], &[path]))],
            Self::NewFile(path) => vec![("touch", flags(&[], &[path]))],
            Self::Rename(from, to) => vec![("mv", flags(&["-n", "-T"], &[from, to]))],
            Self::Permissions {
                paths,
                owner,
                mode,
                deep,
            } => {
                let command = |program, first: &[&str], what: &String, paths: &[PathBuf]| {
                    let mut args = flags(first, &[Path::new(what)]);
                    if *deep {
                        args.insert(0, "-R".into());
                    }
                    args.extend(all(paths));
                    (program, args)
                };
                // The owner first: changing it may turn off "run as the owner".
                let owner = owner
                    .as_ref()
                    .map(|owner| command("chown", &["-h"], owner, paths));
                let mode = mode.as_ref().filter(|_| !held.is_empty());
                let mode = mode.map(|mode| command("chmod", &[], mode, held));
                owner.into_iter().chain(mode).collect()
            }
        }
    }

    /// What it is about, for a label: "3 items as administrator".
    pub(crate) fn what(&self) -> String {
        let what = match self {
            Self::Copy(paths, _)
            | Self::Move(paths, _)
            | Self::Delete(paths)
            | Self::Permissions { paths, .. } => crate::job::named(paths),
            Self::NewFolder(path) | Self::NewFile(path) => name_of(path),
            Self::Rename(from, to) => format!("{} to {}", name_of(from), name_of(to)),
        };
        format!("{what} as administrator")
    }

    pub(crate) fn run(&self, tools: &Tools, cancel: &Cancel) -> io::Result<()> {
        // What `mv -n` leaves undone it does not say, and `touch` is content with what is there.
        let taken = |path: &Path| match path.symlink_metadata() {
            Ok(_) => Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("“{}” is already there", name_of(path)),
            )),
            Err(_) => Ok(()),
        };
        if let Self::Rename(_, to) | Self::NewFile(to) = self {
            taken(to)?;
        }
        if let Self::Delete(paths) = self
            && let Some(disk) = paths.iter().find_map(|path| mounted_within(path))
        {
            let text = format!("“{}” is a disk that is mounted there", disk.display());
            return Err(io::Error::new(io::ErrorKind::ResourceBusy, text));
        }
        let held = match self {
            Self::Permissions {
                paths,
                mode: Some(_),
                ..
            } => Held::of(paths),
            _ => Held::default(),
        };
        let given: Vec<PathBuf> = held.names.iter().map(|(place, _)| place.clone()).collect();
        let commands = self.commands(&given);
        if commands.is_empty() {
            return Err(io::Error::other("A link has no permissions of its own"));
        }
        for (program, args) in commands {
            run(program, &args, tools, cancel).map_err(|error| held.said(&error))?;
        }
        Ok(())
    }
}

/// Runs a command of the system as administrator, and waits for the password too.
///
/// Neither `pkexec` nor the program is looked for on `PATH`, where a folder of the person's own
/// may come first: what is found there would run as root.
pub fn run(program: &str, args: &[OsString], tools: &Tools, cancel: &Cancel) -> io::Result<()> {
    const LONGEST: Duration = Duration::from_hours(24);
    let missing = |text: String| io::Error::new(io::ErrorKind::NotFound, text);
    let pkexec = tools
        .find_trusted("pkexec")
        .ok_or_else(|| missing("Administrator access needs pkexec".into()))?;
    let program = tools
        .find_trusted(program)
        .ok_or_else(|| missing(format!("{program} is not among the system's programs")))?;
    let tool = Tool::program(&pkexec)?.arg(program).args(args);
    let answer = tool.timeout(LONGEST).cancel(cancel).run()?;
    // The dialog was closed, or it did not believe the person.
    if let Some(126 | 127) = answer.status.code() {
        return Err(io::Error::other("Administrator access was not given"));
    }
    answer.or_complaint().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Fixture, unmount};

    fn said(errand: &Errand) -> Vec<String> {
        let one = |(program, args): Command| {
            let args: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
            format!("{program} {}", args.join("|"))
        };
        errand
            .commands(&["/held".into()])
            .into_iter()
            .map(one)
            .collect()
    }

    #[test]
    fn commands_are_exact_and_write_over_nothing() {
        let sources = vec!["/home/me/a b".into(), "/home/me/-x".into()];
        let end = "--backup=numbered|--target-directory=/etc|--|/home/me/a b|/home/me/-x";
        let copy = Errand::Copy(sources.clone(), "/etc".into());
        assert_eq!(said(&copy), [format!("cp -a|{end}")]);
        let moved = Errand::Move(sources, "/etc".into());
        assert_eq!(said(&moved), [format!("mv {end}")]);
        assert_eq!(
            said(&Errand::Delete(vec!["/srv/x".into()])),
            ["rm -rf|--one-file-system|--|/srv/x"]
        );
        let rename = Errand::Rename("/etc/a".into(), "/etc/b".into());
        assert_eq!(said(&rename), ["mv -n|-T|--|/etc/a|/etc/b"]);
        assert_eq!(
            said(&Errand::NewFolder("/opt/n".into())),
            ["mkdir --|/opt/n"]
        );
        let owner = Errand::Permissions {
            paths: vec!["/srv".into()],
            owner: Some("ann:staff".into()),
            mode: Some("-x".into()),
            deep: true,
        };
        assert_eq!(
            said(&owner),
            ["chown -R|-h|--|ann:staff|/srv", "chmod -R|--|-x|/held"]
        );
    }

    /// Stand-ins: a `pkexec` that asks nobody and runs what it is given, and links to the
    /// system's own programs.
    fn tools(f: &Fixture, pkexec: &str) -> Tools {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let folder = f.folder("bin");
        let path = f.write("bin/pkexec", &format!("#!/bin/sh\n{pkexec}\n"));
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        for name in ["cp", "mv", "rm", "chmod"] {
            let real = Tools::system().find_trusted(name).unwrap();
            let _ = symlink(real, folder.join(name));
        }
        Tools::stand_ins(&folder)
    }

    #[test]
    fn what_is_in_the_way_is_kept() {
        let f = Fixture::new("administrator");
        let (tools, cancel) = (tools(&f, "exec \"$@\""), Cancel::new());
        let from = f.write("from/a", "new");
        let there = f.write("to/a", "old");
        let copy = Errand::Copy(vec![from.clone()], f.path("to"));
        copy.run(&tools, &cancel).unwrap();
        assert_eq!(
            (f.read("to/a"), f.read("to/a.~1~")),
            ("new".into(), "old".into())
        );
        let rename = Errand::Rename(from, there);
        let error = rename.run(&tools, &cancel).unwrap_err();
        assert_eq!(error.to_string(), "“a” is already there");
        assert_eq!(
            (f.read("from/a"), f.read("to/a")),
            ("new".into(), "new".into())
        );
        let error = copy
            .run(&Tools::stand_ins(&f.path("from")), &cancel)
            .unwrap_err();
        assert!(error.to_string().contains("needs pkexec"));
        let refused = run("no-such-tool", &[], &tools, &cancel).unwrap_err();
        assert!(refused.to_string().contains("no-such-tool is not among"));
    }

    #[test]
    fn a_disk_mounted_in_what_is_deleted_is_left_alone() {
        use rustix::mount::{MountFlags, mount};
        let f = Fixture::new("administrator-disk");
        let tools = tools(&f, "echo ran > \"$0.log\"");
        // A folder shown at a second place counts too; `rm` would not tell it from the rest.
        let shown = f.write("shown/precious", "x");
        let at = f.folder("box/my disk");
        let from = shown.parent().unwrap();
        if mount(from, &at, "", MountFlags::BIND, None).is_err() {
            return;
        }
        let run = |path: PathBuf| Errand::Delete(vec![path]).run(&tools, &Cancel::new());
        let refused = [run(f.path("box")), run(at.clone())];
        let ran = f.path("bin/pkexec.log").exists();
        unmount(&at);
        for refused in refused {
            let text = refused.unwrap_err().to_string();
            assert!(text.contains("my disk” is a disk"), "{text}");
        }
        assert!(!ran);
        run(f.path("box")).unwrap();
        assert!(f.path("bin/pkexec.log").exists());
    }

    #[test]
    fn the_target_of_a_link_keeps_its_permissions() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let f = Fixture::new("administrator-link");
        let (tools, cancel) = (tools(&f, "exec \"$@\""), Cancel::new());
        let mode = |path: &PathBuf| path.metadata().unwrap().permissions().mode() & 0o777;
        let secret = f.write("elsewhere/secret", "x");
        let file = f.write("file", "x");
        for path in [&secret, &file] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let link = f.path("link");
        symlink(&secret, &link).unwrap();
        for deep in [false, true] {
            let change = |paths: &[&PathBuf], mode: &str| Errand::Permissions {
                paths: paths.iter().map(|&path| path.clone()).collect(),
                owner: None,
                mode: Some(mode.into()),
                deep,
            };
            change(&[&link, &file], "o+r").run(&tools, &cancel).unwrap();
            assert_eq!((mode(&secret), mode(&file)), (0o600, 0o604));
            change(&[&file], "o-r").run(&tools, &cancel).unwrap();
            let error = change(&[&link], "o+r").run(&tools, &cancel).unwrap_err();
            assert_eq!(error.to_string(), "A link has no permissions of its own");
        }
    }

    #[test]
    fn what_takes_the_place_of_a_file_meanwhile_keeps_its_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let f = Fixture::new("administrator-swap");
        let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
        let set = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let secret = f.write("elsewhere/secret", "x");
        let (file, inner) = (f.write("file", "x"), f.write("box/inner", "x"));
        for path in [&secret, &file, &inner] {
            set(path, 0o600);
        }
        // Someone is quick while the password is typed.
        let root = f.root().display();
        let swap = format!(
            "cd '{root}' && mv file was && ln -s elsewhere/secret file && \
             mv box moved && ln -s elsewhere box && exec \"$@\""
        );
        let change = Errand::Permissions {
            paths: vec![file, f.path("box")],
            owner: None,
            mode: Some("o+r".into()),
            deep: true,
        };
        change.run(&tools(&f, &swap), &Cancel::new()).unwrap();
        assert_eq!(mode(&secret), 0o600);
        assert_eq!(
            (mode(&f.path("was")), mode(&f.path("moved/inner"))),
            (0o604, 0o604)
        );
    }

    #[test]
    fn what_was_held_is_called_by_its_own_name() {
        let f = Fixture::new("administrator-said");
        let paths = [f.write("a", "a"), f.folder("box")];
        let held = Held::of(&paths);
        let [(a, _), (inside, _)] = &held.names[..] else {
            panic!("{held:?}");
        };
        let text = format!("chmod: '{}' and '{}/b': no", a.display(), inside.display());
        let said = held.said(&io::Error::other(text)).to_string();
        let expected = format!(
            "chmod: '{}' and '{}/b': no",
            paths[0].display(),
            paths[1].display()
        );
        assert_eq!(said, expected);
    }

    #[test]
    fn a_closed_dialog_is_said_as_such() {
        let f = Fixture::new("dismissed");
        let errand = Errand::Copy(vec!["/a".into()], "/b".into());
        for (script, text) in [
            ("exit 126", "Administrator access was not given"),
            (
                "echo first >&2; echo 'cp: no space' >&2; exit 1",
                "cp: no space",
            ),
        ] {
            let error = errand.run(&tools(&f, script), &Cancel::new()).unwrap_err();
            assert_eq!(error.to_string(), text);
        }
    }
}
