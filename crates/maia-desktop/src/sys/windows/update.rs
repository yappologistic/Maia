//! Putting a newer Maia in the place of the one that the installer put there.
//!
//! The setup of the release does it, and it cannot while Maia runs. So a copy of this Maia is left
//! behind when it closes. The copy waits for that, looks at the download once more, runs the setup,
//! sees whether what is there now starts, puts the old one back if it does not, writes down how it
//! went and starts Maia. A Maia that the installer did not put there is not replaced: the page of the
//! release opens instead.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::files::{is_in_use, load_json, private_folder, put_over, save_json};
use maia_base::own::administrator::is_raised;
use maia_base::own::desktop::{session_ends, without_boxes};
use maia_base::own::digest::{Digest, Way};
use maia_base::own::registry::Registry;
use maia_base::say;
use maia_base::tool::{Tool, Tools};
use maia_base::work::lock;
use serde::{Deserialize, Serialize};

use super::shell::open_address;
use crate::program::Program;
use crate::sys::downloads::{Download, SUMS, wanted};
pub(crate) use crate::sys::downloads::{Files, Listed};
use crate::update::fetch::Fetch;
use crate::update::{FINISH, Release, State, Went};

/// What the installer writes about the Maia that it installed. packaging/windows/setup.nsi has both.
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Maia";
const PUBLISHER: &str = "yappologistic";
/// The version of this Maia, and so of the copy that is left behind.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The download, the copy that is left behind, and what it writes down.
const SETUP: &str = "setup.exe";
const COPY: &str = "maia-update.exe";
const OUTCOME: &str = "outcome.json";

/// How long it is waited for Maia to end: jobs that stop take a while, and scanners hold files.
const CLOSES: Duration = Duration::from_secs(60);
/// How long the setup may take. It tries for ten seconds what a scanner is in the way of.
const INSTALLS: Duration = Duration::from_mins(5);
/// The same for a Maia that only says its version.
const ANSWERS: Duration = Duration::from_secs(60);
/// How long the old Maia is tried to be put back, as the setup does with the new one.
const PUTS_BACK: Duration = Duration::from_secs(10);
/// How often is looked.
const LOOK: Duration = Duration::from_millis(200);
/// Others may read the file and may not write, rename or delete it.
const ONLY_READ: u32 = 1;

impl Files {
    /// The setup for this processor.
    fn setup(&self) -> Option<&Download> {
        let end = format!("-windows-{}-setup.exe", std::env::consts::ARCH);
        self.0.iter().find(|file| file.name.ends_with(&end))
    }

    /// Whether that is among them, with its sum.
    pub(crate) fn are_complete(&self) -> bool {
        self.setup().is_some_and(|file| {
            let own = format!("{}.sha256", file.name);
            self.get(&own).or(self.get(SUMS)).is_some()
        })
    }
}

/// How an update went, for the Maia that starts after it.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Outcome {
    /// The number of the new version.
    version: String,
    /// Why it is not there.
    failed: Option<String>,
}

/// What is ready to be put in place.
#[derive(Clone)]
struct Next {
    number: String,
    sum: String,
}

/// What puts a release in place.
#[derive(Clone)]
pub(crate) struct Means {
    program: PathBuf,
    home: PathBuf,
    /// Where the download waits.
    waiting: PathBuf,
    tools: Tools,
    /// The installer put this one there.
    is_installed: bool,
    /// It has rights that it does not have when it is started the usual way.
    is_raised: bool,
    next: Arc<Mutex<Option<Next>>>,
}

/// Whether `program` is the one that the installer wrote down.
fn is_installed(program: &Path) -> bool {
    let entry = |name| Registry::own().text(ENTRY, name).ok().flatten();
    let its = entry("InstallLocation").map(|folder| Path::new(&folder).join("maia.exe"));
    let is_it = |its: PathBuf| fs::canonicalize(its).ok() == fs::canonicalize(program).ok();
    entry("Publisher").as_deref() == Some(PUBLISHER) && program.is_file() && its.is_some_and(is_it)
}

fn words<T>(done: io::Result<T>) -> Result<T, String> {
    done.map_err(|error| say::error(&error))
}

impl Means {
    pub(crate) fn new(program: Program, home: &Path, waiting: PathBuf, tools: Tools) -> Self {
        let program = program.image.unwrap_or(program.file);
        Self {
            is_installed: is_installed(&program),
            is_raised: is_raised(),
            program,
            home: home.to_owned(),
            waiting,
            tools,
            next: Arc::default(),
        }
    }

    /// Whether this Maia is one that the setup replaces.
    pub(crate) fn replaces_itself(&self) -> bool {
        self.is_installed
    }

    /// Downloads the setup of `release` and checks it, for when Maia has closed. Elsewhere the page
    /// of the release opens.
    pub(crate) fn apply(&self, release: Release, fetch: &Fetch, _: &dyn Fn(&str)) -> State {
        if !self.is_installed {
            return match open_address(&self.tools, &release.page()) {
                Ok(()) => State::Available(release),
                Err(why) => State::Failed(say::error(&why)),
            };
        }
        match self.get_ready(&release, fetch) {
            Ok(next) => {
                *lock(&self.next) = Some(next);
                State::Ready(release.version)
            }
            Err(why) => {
                clear(&self.waiting);
                State::Failed(why)
            }
        }
    }

    fn get_ready(&self, release: &Release, fetch: &Fetch) -> Result<Next, String> {
        // The setup would get its rights, out of a folder that every program of theirs can write to.
        if self.is_raised {
            let why = "Maia runs as administrator now. Start it the usual way to update it";
            return Err(why.into());
        }
        let file = release.files.setup();
        let file = file.ok_or("The latest release has no setup for this processor")?;
        let sum = wanted(release, file, fetch)?;
        words(private_folder(&self.waiting))?;
        clear(&self.waiting);
        let setup = self.waiting.join(SETUP);
        // Made here, so that it is nobody else's file or link.
        words(OpenOptions::new().write(true).create_new(true).open(&setup))?;
        fetch(&file.address, Some(&setup))?;
        let held = words(hold(&setup))?;
        let size = words(held.metadata())?.len();
        if file.size.is_some_and(|expected| expected != size) {
            return Err("The download isn't as long as it should be".into());
        }
        check(held, &sum)?;
        words(fs::copy(&self.program, self.waiting.join(COPY)))?;
        let number = release.number().to_owned();
        Ok(Next { number, sum })
    }

    /// Leaves the copy behind, which does the rest as soon as this one has ended.
    pub(crate) fn start_again(&self) -> Result<(), String> {
        let next = lock(&self.next).clone();
        let next = next.ok_or("No other version is ready")?;
        let started = Tool::program(&self.waiting.join(COPY)).and_then(|tool| {
            tool.arg(FINISH)
                .args([self.waiting.as_os_str(), self.program.as_os_str()])
                .args([&next.number, &next.sum])
                .within(&self.home)
                .launch()
        });
        let started = words(started);
        if let Err(why) = &started {
            // This Maia is on its way out, so the next one says it.
            tell(&self.waiting, next.number, Some(why.clone()));
        }
        started
    }
}

/// Writes down for the next Maia how it went.
fn tell(waiting: &Path, version: String, failed: Option<String>) {
    // Without it the next one says nothing, and is there all the same.
    let _ = save_json(&waiting.join(OUTCOME), &Outcome { version, failed });
}

/// Takes away what an update left in the folder `waiting`, by name.
fn clear(waiting: &Path) {
    for name in [OUTCOME, SETUP, COPY] {
        // It is not there most of the time, and one that stays is in nobody's way.
        let _ = fs::remove_file(waiting.join(name));
    }
}

/// Opens a file that nobody can change until it is closed.
fn hold(file: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(ONLY_READ)
        .open(file)
}

/// Whether the file is a program with this SHA-256. It is held on to.
fn check(mut file: File, wanted: &str) -> Result<File, String> {
    let mut digest = words(Digest::new(Way::Sha256))?;
    let mut buffer = vec![0; 1 << 16];
    let mut is_program = None;
    loop {
        let count = words(file.read(&mut buffer))?;
        let part = buffer.get(..count).unwrap_or_default();
        if part.is_empty() {
            break;
        }
        is_program.get_or_insert_with(|| part.starts_with(b"MZ"));
        words(digest.add(part))?;
    }
    if is_program != Some(true) {
        return Err("The download isn't what it should be".into());
    }
    if hex(&words(digest.end())?) != wanted {
        return Err("The download doesn't match the release's checksum".into());
    }
    Ok(file)
}

fn hex(bytes: &[u8]) -> String {
    let digit = |half: u8| char::from_digit(half.into(), 16).unwrap_or_default();
    let digits = bytes.iter().flat_map(|byte| [byte >> 4, byte & 15]);
    digits.map(digit).collect()
}

/// Whether `program` starts, and is of the version `number`.
fn runs(program: &Path, number: &str) -> bool {
    let answer = Tool::program(program).and_then(|tool| {
        tool.arg("--version")
            .timeout(ANSWERS)
            .most_output(4096)
            .run()
    });
    answer.is_ok_and(|answer| answer.ok() && answer.text().trim() == format!("maia {number}"))
}

/// Puts the new version in place while no Maia runs, tells how that went, and starts the Maia that
/// is there then. This is the copy that was left behind.
pub(crate) fn finish(arguments: &[OsString]) -> Result<(), String> {
    let [waiting, program, number, sum] = arguments else {
        return Err("Maia starts this by itself".into());
    };
    let (waiting, program) = (Path::new(waiting), Path::new(program));
    let text = |word: &OsStr| word.to_str().map(str::to_owned);
    let (Some(version), Some(sum)) = (text(number), text(sum)) else {
        return Err("Maia starts this by itself".into());
    };
    let own = words(std::env::current_exe())?;
    let failed = replace(&own, waiting, program, &version, &sum, &Registry::own()).err();
    tell(waiting, version, failed);
    if session_ends() {
        return Ok(());
    }
    let folder = program.parent().unwrap_or(waiting);
    words(Tool::program(program).and_then(|tool| tool.within(folder).launch()))
}

/// `own` is the program of before, which goes back when the new one does not start.
fn replace(
    own: &Path,
    waiting: &Path,
    program: &Path,
    number: &str,
    sum: &str,
    keys: &Registry,
) -> Result<(), String> {
    // Nobody may be there to answer one, and until then no Maia would be back.
    without_boxes();
    if program.exists() {
        wait_until_closed(program)?;
    }
    // Windows would cut it off in the middle.
    if session_ends() {
        return Err("Windows was shutting down".into());
    }
    let setup = waiting.join(SETUP);
    let held = check(words(hold(&setup))?, sum)?;
    let done = Tool::program(&setup).and_then(|tool| tool.arg("/S").timeout(INSTALLS).run());
    drop(held);
    let done = match done {
        Ok(answer) if answer.ok() => Ok(()),
        Ok(answer) => Err(match answer.status.code() {
            Some(2) => "A file of Maia is in use or can't be written".to_owned(),
            Some(3) => "The new version needs a newer Windows".to_owned(),
            Some(4) => "Something else has the place of Maia".to_owned(),
            _ => "The setup ended before it was done".to_owned(),
        }),
        Err(why) => Err(say::error(&why)),
    };
    // Cut off in the middle it leaves none, or a new one.
    if !is_copy(own, program) {
        if runs(program, number) {
            return Ok(());
        }
        words(put_back(own, program))?;
    }
    list_again(keys, number);
    done.and_then(|()| Err("The new version doesn't start on this computer".into()))
}

/// Whether both files hold the same.
fn is_copy(one: &Path, other: &Path) -> bool {
    let read = |path: &Path| fs::read(path).ok();
    read(one).is_some_and(|bytes| read(other) == Some(bytes))
}

/// Puts a copy of `own` in the place of `program`, which may be held by a scanner or by a start of
/// it that hangs. Such a one cannot be written over, but it can be moved aside.
fn put_back(own: &Path, program: &Path) -> io::Result<()> {
    let [new, aside] = ["maia.new", "maia.old"].map(|name| program.with_file_name(name));
    fs::copy(own, &new)?;
    let begun = Instant::now();
    while let Err(why) = put_over(&new, program) {
        if fs::rename(program, &aside).is_ok() {
            if put_over(&new, program).is_ok() {
                break;
            }
            // Better one that may not start than none.
            let _ = fs::rename(&aside, program);
        }
        if begun.elapsed() > PUTS_BACK {
            return Err(why);
        }
        std::thread::sleep(LOOK);
    }
    // The next setup deletes it where this cannot yet.
    let _ = fs::remove_file(&aside);
    Ok(())
}

/// Has the installed apps of Windows say the version of this Maia again, where the setup wrote
/// `number`. Folders can only be opened in a Maia that is listed as what it is.
fn list_again(keys: &Registry, number: &str) {
    const NAME: &str = "DisplayVersion";
    if keys.text(ENTRY, NAME).ok().flatten().as_deref() == Some(number) {
        // Without it the old one works all the same.
        let _ = keys.set_text(ENTRY, NAME, VERSION);
    }
}

/// Whether nothing runs `program`: Windows refuses to have one written to that runs. Only asking to
/// add to its end is allowed even then.
fn is_free(program: &Path) -> io::Result<()> {
    OpenOptions::new().write(true).open(program).map(drop)
}

/// Waits until no window of Maia is left, for as long as one takes to close.
fn wait_until_closed(program: &Path) -> Result<(), String> {
    let begun = Instant::now();
    loop {
        match is_free(program) {
            Ok(()) => return Ok(()),
            Err(_) if begun.elapsed() < CLOSES => std::thread::sleep(LOOK),
            Err(why) if is_in_use(&why) => return Err("Another window of Maia is open".into()),
            Err(why) => return Err(say::error(&why)),
        }
    }
}

/// How the last update went, told once. `version` is that of the Maia that runs.
pub(crate) fn outcome(waiting: &Path, version: &str) -> Option<Went> {
    let file = waiting.join(OUTCOME);
    if !file.is_file() {
        return is_free(&waiting.join(COPY))
            .is_err_and(|why| is_in_use(&why))
            .then_some(Went::Waits);
    }
    let told: Outcome = load_json(&file).or_default();
    // The copy started this Maia and is about to end.
    let begun = Instant::now();
    clear(waiting);
    while waiting.join(COPY).exists() && begun.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(LOOK);
        clear(waiting);
    }
    // It goes when nothing else is in it.
    let _ = fs::remove_dir(waiting);
    match told.failed {
        Some(why) => Some(Went::Badly(format!(
            "Maia is not updated to {}: {why}",
            told.version
        ))),
        None if told.version == version => Some(Went::Well(told.version)),
        None => None,
    }
}

#[cfg(test)]
mod tests;
