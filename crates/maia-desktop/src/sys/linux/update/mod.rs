//! Putting a release in the place of the installed program.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use maia_base::files::{put_over, read_start};
use maia_base::say;
use maia_base::tool::{Tool, Tools};
use maia_base::work::Cancel;

use super::admin;
use super::program::is_writable;
use crate::program::Program;
use crate::update::release::{Download, Kind, Release, SUMS, sum, sum_of};
use crate::update::{State, Updater};

/// How this copy was installed, which says how to replace it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Installed {
    /// The program alone, where the person can write.
    Own(PathBuf),
    /// An AppImage, where the person can write.
    Image(PathBuf),
    /// By a package manager, from a package of the release.
    Package(Kind),
    /// Some other way, in this folder.
    Elsewhere(PathBuf),
}

impl Installed {
    /// Asks the package managers whose the program is, unless it is in the person's own `home`.
    fn find(program: &Program, home: &Path, tools: &Tools) -> Self {
        let file = program.starts();
        let folder = file.parent().unwrap_or(file).to_owned();
        if program.image.is_none()
            && !file.starts_with(home)
            && let Some(kind) = package_of(file, tools)
        {
            return Self::Package(kind);
        }
        if !file.is_file() || !is_writable(&folder) {
            return Self::Elsewhere(folder);
        }
        match program.image {
            Some(_) => Self::Image(file.to_owned()),
            None => Self::Own(file.to_owned()),
        }
    }
}

/// The kind of package that `program` came in, when it is the project's own: a manager then
/// says that it belongs to a package called `maia`.
fn package_of(program: &Path, tools: &Tools) -> Option<Kind> {
    let ask = |name: &str, arguments: &[&str]| {
        let tool = tools.tool(name).ok()?.args(arguments).arg(program);
        let answer = tool
            .env("LC_ALL", "C")
            .timeout(Duration::from_secs(10))
            .run()
            .ok()?;
        answer.ok().then(|| answer.text().trim().to_owned())
    };
    // `maia: /usr/bin/maia`
    let debian = ask("dpkg-query", &["-S"]);
    if debian.is_some_and(|said| said.split(':').next() == Some("maia")) {
        return Some(Kind::Deb);
    }
    if ask("rpm", &["-qf", "--queryformat", "%{NAME}"]).as_deref() == Some("maia") {
        return Some(Kind::Rpm);
    }
    (ask("pacman", &["-Qoq"]).as_deref() == Some("maia")).then_some(Kind::Pacman)
}

/// Whether the file has this SHA-256, as coreutils' `sha256sum` reckons it.
fn has_sum(tools: &Tools, file: &Path, wanted: &str) -> bool {
    let answer = tools.tool("sha256sum").and_then(|tool| {
        let tool = tool.arg("--").arg(file).timeout(Duration::from_secs(60));
        tool.run()?.or_complaint()
    });
    let Ok(answer) = answer else {
        return false;
    };
    let text = String::from_utf8_lossy(&answer);
    // A name with odd characters makes it put a backslash first.
    let first = text.split_whitespace().next().unwrap_or_default();
    sum(first.trim_start_matches('\\')).as_deref() == Some(wanted)
}

/// Tries a downloaded program: whether the one in a file runs here and is of a version.
#[derive(Clone)]
pub(crate) struct Trial(pub(crate) Arc<Runs>);

type Runs = dyn Fn(&Path, &str) -> bool + Send + Sync;

impl Trial {
    pub(crate) fn real() -> Self {
        Self(Arc::new(runs))
    }
}

impl std::fmt::Debug for Trial {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Trial")
    }
}

/// Whether the program in `file` starts here and is of `version`. One built for a newer system
/// would not: better found now than after the swap.
fn runs(file: &Path, version: &str) -> bool {
    let answer = Tool::program(file).and_then(|tool| {
        // An AppImage unpacks itself then, so a system without FUSE can try it too.
        let tool = tool.arg("--version").env("APPIMAGE_EXTRACT_AND_RUN", "1");
        tool.timeout(Duration::from_secs(30))
            .most_output(4096)
            .run()
    });
    answer.is_ok_and(|answer| answer.ok() && answer.text().trim() == format!("maia {version}"))
}

/// Removes a file when it goes out of use, however that comes.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        // It was renamed away, or it is of no use to anyone.
        let _ = fs::remove_file(&self.0);
    }
}

const PROGRAM: &[u8] = b"\x7fELF";

impl Updater {
    /// Downloads `release`, checks it and puts it in place. Blocks.
    pub(crate) fn apply(&self, release: &Release) -> State {
        let how = Installed::find(&self.program, &self.home, &self.tools);
        if let Installed::Elsewhere(folder) = how {
            return State::NoWrite(folder);
        }
        let installing = || self.set(State::Installing(release.version.clone()));
        match self.put_in_place(release, &how, &installing) {
            Ok(()) => State::Ready(release.version.clone()),
            Err(words) => State::Failed(words),
        }
    }

    /// Starts the new version as soon as this one has ended, which the caller sees to.
    pub fn start_again(&self) -> Result<(), String> {
        // One that started sooner would find this one and hand over to it.
        let script = "n=0; while kill -0 \"$1\" 2>/dev/null && [ $n -lt 200 ]; do \
                      sleep 0.1; n=$((n+1)); done; exec \"$2\"";
        let started = self.tools.tool("sh").and_then(|tool| {
            let tool = tool.args(["-c", script, "sh", &std::process::id().to_string()]);
            tool.arg(self.program.starts()).within(&self.home).launch()
        });
        started.map_err(|error| say::error(&error))
    }

    /// Puts `release` in place of a program installed like `how`. `installing` is called when
    /// the package manager takes over.
    fn put_in_place(
        &self,
        release: &Release,
        how: &Installed,
        installing: &dyn Fn(),
    ) -> Result<(), String> {
        match how {
            Installed::Own(target) => self.replace(release, Kind::Program, target),
            Installed::Image(target) => self.replace(release, Kind::Image, target),
            Installed::Package(kind) => self.hand_over(release, *kind, installing),
            Installed::Elsewhere(folder) => Err(format!("Can't write to {}", folder.display())),
        }
    }

    /// Downloads a program beside `target`, tries it, and renames it over it: what runs keeps
    /// its old file until it ends.
    fn replace(&self, release: &Release, kind: Kind, target: &Path) -> Result<(), String> {
        let name = kind.file(release.number());
        let file = release.file(&name);
        let file = file.ok_or("The latest release has no build of this kind for this system")?;
        let new = format!(".maia-update-{}", std::process::id());
        let new = Temporary(target.with_file_name(new));
        self.download(release, file, PROGRAM, &new.0)?;
        let io_error = |error: io::Error| say::error(&error);
        fs::set_permissions(&new.0, fs::Permissions::from_mode(0o755)).map_err(io_error)?;
        if !(self.trial.0)(&new.0, release.number()) {
            return Err("This release doesn't run on this system; Maia is unchanged".into());
        }
        put_over(&new.0, target).map_err(io_error)
    }

    /// Downloads a package and has the package manager install it.
    fn hand_over(
        &self,
        release: &Release,
        kind: Kind,
        installing: &dyn Fn(),
    ) -> Result<(), String> {
        let name = kind.file(release.number());
        let file = release.file(&name);
        let file = file.ok_or("The latest release has no package for this system")?;
        let mut folder = fs::DirBuilder::new();
        let folder = folder.recursive(true).mode(0o700).create(&self.waiting);
        folder.map_err(|error| say::error(&error))?;
        // The program alone is tried first: after a package that cannot run here there would be
        // no Maia left to go back with.
        let trial = Temporary(self.waiting.join(format!("trial-{}", std::process::id())));
        self.replace(release, Kind::Program, &trial.0)?;
        drop(trial);
        let package = Temporary(self.waiting.join(&name));
        let (magic, manager, options): (&[u8], _, &[&str]) = match kind {
            Kind::Deb => (b"!<arch>\n", "dpkg", &["-i"]),
            Kind::Rpm => (b"\xed\xab\xee\xdb", "rpm", &["-U"]),
            // There is no terminal for it to ask in.
            _ => (b"\x28\xb5\x2f\xfd", "pacman", &["-U", "--noconfirm"]),
        };
        let wanted = self.download(release, file, magic, &package.0)?;
        installing();
        // What goes to a program with all rights is looked at once more, right before.
        if !has_sum(&self.tools, &package.0, &wanted) {
            return Err("The download was changed on this computer".into());
        }
        let mut arguments: Vec<OsString> = options.iter().map(OsString::from).collect();
        arguments.push(package.0.clone().into());
        admin::run_as_root(&self.tools, manager, &arguments, &Cancel::new())
    }

    /// Gets `file` of `release` into `to`, a new file for this person alone, and leaves it
    /// there only when it begins with `magic` and has the sum that the release says.
    fn download(
        &self,
        release: &Release,
        file: &Download,
        magic: &[u8],
        to: &Path,
    ) -> Result<String, String> {
        let wanted = self.wanted(release, file)?;
        let io_error = |error: io::Error| say::error(&error);
        // Left by one that was killed. Made anew, so that it is nobody else's file or link.
        let _ = fs::remove_file(to);
        let mut new = fs::OpenOptions::new();
        new.write(true).create_new(true).mode(0o600);
        new.open(to).map_err(io_error)?;
        (self.fetch)(&file.address, Some(to))?;
        let size = fs::symlink_metadata(to).map_err(io_error)?.len();
        if read_start(to, magic.len() as u64).is_none_or(|start| start != magic) {
            return Err("The download isn't what it should be".into());
        }
        let right_size = file.size.is_none_or(|expected| expected == size);
        if !right_size || !has_sum(&self.tools, to, &wanted) {
            return Err("The download doesn't match the release's checksum".into());
        }
        Ok(wanted)
    }

    /// The sum `file` must have. The release says it in up to three places: beside the file, in
    /// the list of all, and in what the server knows of it. One of the first two has to be
    /// there, and none may say anything else.
    fn wanted(&self, release: &Release, file: &Download) -> Result<String, String> {
        let unreadable = || "The release's checksum couldn't be read".to_owned();
        let mut found: Option<String> = None;
        for list in [format!("{}.sha256", file.name), SUMS.to_owned()] {
            let Some(list) = release.file(&list) else {
                continue;
            };
            let text = (self.fetch)(&list.address, None)?;
            let sum = sum_of(&String::from_utf8_lossy(&text), &file.name).ok_or_else(unreadable)?;
            if found
                .replace(sum.clone())
                .is_some_and(|before| before != sum)
            {
                return Err("The release's checksums contradict each other".into());
            }
        }
        let found = found.ok_or_else(unreadable)?;
        if file.sum.as_ref().is_some_and(|sum| *sum != found) {
            return Err("The release's checksums contradict each other".into());
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests;
