//! Putting a newer Maia in the place of Maia.app.
//!
//! The application is taken out of the disk image of the release, checked, and left beside the
//! installed one. When Maia closes, the program of before stays behind without a window: it has both
//! change places, starts the new one and waits until that is there. `swap` has the steps, and here
//! is what macOS does in them.
//!
//! Maia is not replaced while it lies on a disk image, where macOS runs what was not moved out of
//! the downloads yet, in a folder that the person may not write to, and when Homebrew put it there.
//! The page of the release opens then.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use maia_base::files;
use maia_base::own::desktop::opening;
use maia_base::own::{digest, programs};
use maia_base::say;
use maia_base::tool::{Tool, Tools};
use maia_base::work::lock;
use serde::Deserialize;

use super::folders::{MAIA, installed};
use super::shell::open_address;
use crate::program::Program;
use crate::sys::downloads::{Download, SUMS, hex, wanted};
pub(crate) use crate::sys::downloads::{Files, Listed};
use crate::sys::swap::{Mac, Next, PROGRAM, Place, Stopped, has_both_processors};
use crate::update::fetch::Fetch;
use crate::update::{FINISH, Release, State, Went};

/// The version of this Maia, and so of the program that stays behind.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where Homebrew writes down what it put into the applications.
const HOMEBREW: [&str; 2] = ["/opt/homebrew/Caskroom/maia", "/usr/local/Caskroom/maia"];

/// How long opening a disk image, looking through an application and a first start may take.
const LONGEST: Duration = Duration::from_mins(3);
/// How long closing a disk image may take. Something may look into it just then.
const CLOSES: Duration = Duration::from_secs(30);

impl Files {
    /// The disk image, which is one for both processors.
    fn image(&self) -> Option<&Download> {
        self.0
            .iter()
            .find(|file| file.name.ends_with("-macos-universal.dmg"))
    }

    /// Whether that is among them, with its sum.
    pub(crate) fn are_complete(&self) -> bool {
        self.image().is_some_and(|file| {
            let own = format!("{}.sha256", file.name);
            self.get(&own).or(self.get(SUMS)).is_some()
        })
    }
}

/// What puts a release in place.
#[derive(Clone)]
pub(crate) struct Means {
    /// The installed application, where it can be replaced.
    app: Option<PathBuf>,
    home: PathBuf,
    /// Where the download waits.
    waiting: PathBuf,
    real: Real,
    next: Arc<Mutex<Option<Next>>>,
}

/// The application that `program` is in, when it may be replaced.
fn replaceable(program: &Path) -> Option<PathBuf> {
    let app = installed(program)?;
    let is_folder = fs::symlink_metadata(app).is_ok_and(|about| about.is_dir());
    let may_write = files::may_write(app) && files::may_write(app.parent()?);
    let is_homebrews = HOMEBREW.iter().any(|cask| Path::new(cask).exists());
    if !is_folder || !may_write || is_homebrews {
        return None;
    }
    // The system says of a program that runs where it really is.
    fs::canonicalize(app).ok()
}

impl Means {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "other systems keep all of it"
    )]
    pub(crate) fn new(program: Program, home: &Path, waiting: PathBuf, tools: Tools) -> Self {
        Self {
            app: replaceable(&program.file),
            home: home.to_owned(),
            waiting,
            real: Real { tools },
            next: Arc::default(),
        }
    }

    pub(crate) fn replaces_itself(&self) -> bool {
        self.app.is_some()
    }

    /// Gets the application of `release` ready for when Maia has closed. Where it cannot be put in
    /// place, the page of the release opens. `installing` hears when it is here, as looking through
    /// it takes longer than the download can.
    pub(crate) fn apply(
        &self,
        release: Release,
        fetch: &Fetch,
        installing: &dyn Fn(&str),
    ) -> State {
        let Some(app) = &self.app else {
            return self.show(release);
        };
        let place = self.real.place(app, &self.waiting);
        // What was made ready before makes room, and has its turn end.
        *lock(&self.next) = None;
        let next = place.get_ready(release.number(), |image| {
            download(&release, image, fetch)?;
            installing(&release.version);
            Ok(())
        });
        match next {
            Ok(next) => {
                *lock(&self.next) = Some(next);
                State::Ready(release.version)
            }
            Err(Stopped::NoPlace) => self.show(release),
            Err(Stopped::Why(why)) => State::Failed(why),
        }
    }

    fn show(&self, release: Release) -> State {
        match open_address(&self.real.tools, &release.page()) {
            Ok(()) => State::Available(release),
            Err(why) => State::Failed(say::error(&why)),
        }
    }

    /// Leaves the program of before behind, which does the rest as soon as this one has ended. Until
    /// then no other window touches what is ready.
    pub(crate) fn start_again(&self) -> Result<(), String> {
        let next = lock(&self.next);
        let (Some(next), Some(app)) = (next.as_ref(), &self.app) else {
            return Err("No other version is ready".into());
        };
        let started = Tool::program(&app.join(PROGRAM)).and_then(|tool| {
            tool.input_file(next.hand_over()?)
                .arg(FINISH)
                .args([self.waiting.as_os_str(), app.as_os_str()])
                .args([&next.number, &next.sum])
                .within(&self.home)
                .launch()
        });
        started.map_err(|why| {
            let why = say::error(&why);
            // This Maia is on its way out, so the next one says it.
            let place = self.real.place(app, &self.waiting);
            place.tell(&next.number, why.clone());
            why
        })
    }
}

/// Gets the disk image of `release` into the file `to`, and compares it with every sum that the
/// release has for it.
fn download(release: &Release, to: &Path, fetch: &Fetch) -> Result<(), String> {
    let file = release.files.image();
    let file = file.ok_or("The latest release has no build for this system")?;
    let sum = wanted(release, file, fetch)?;
    fetch(&file.address, Some(to))?;
    let size = fs::symlink_metadata(to).map_err(|why| say::error(&why))?;
    if file.size.is_some_and(|expected| expected != size.len()) {
        return Err("The download isn't as long as it should be".into());
    }
    if sum_of(to)? != sum {
        return Err("The download doesn't match the release's checksum".into());
    }
    Ok(())
}

/// The SHA-256 of the file, in hexadecimal.
fn sum_of(file: &Path) -> Result<String, String> {
    let sum = File::open(file).and_then(digest::sha256);
    let sum = sum.map_err(|why| say::error(&why))?;
    Ok(hex(&sum))
}

/// Puts the new version in place while no window of Maia is open, and starts the Maia that is there
/// then. This is the program of before, without a window.
pub(crate) fn finish(arguments: &[OsString]) -> Result<(), String> {
    let wrong = || "Maia starts this by itself".to_owned();
    let [waiting, app, number, sum] = arguments else {
        return Err(wrong());
    };
    let (Some(number), Some(sum)) = (number.to_str(), sum.to_str()) else {
        return Err(wrong());
    };
    let real = Real {
        tools: Tools::system(),
    };
    let place = real.place(Path::new(app), Path::new(waiting));
    let turn = io::stdin().as_fd().try_clone_to_owned().map(File::from);
    let turn = turn.ok().filter(|turn| place.is_turn(turn));
    place.finish(&turn.ok_or_else(wrong)?, number, sum, VERSION)
}

/// How the last update went, told once. `version` is that of the Maia that runs.
pub(crate) fn outcome(waiting: &Path, version: &str) -> Option<Went> {
    // Most of the time there is nothing, and that is all that is looked at.
    if !waiting.is_dir() {
        return None;
    }
    let app = replaceable(&std::env::current_exe().ok()?)?;
    let real = Real {
        tools: Tools::system(),
    };
    real.place(&app, waiting).outcome(version)
}

/// What an application says of itself, as `packaging/macos/Info.plist` has it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct About {
    #[serde(rename = "CFBundleIdentifier")]
    id: String,
    #[serde(rename = "CFBundleExecutable")]
    program: String,
    #[serde(rename = "CFBundleShortVersionString")]
    version: String,
    #[serde(rename = "LSMinimumSystemVersion")]
    needs: String,
}

/// The Mac that Maia runs on.
#[derive(Clone)]
struct Real {
    tools: Tools,
}

impl Real {
    fn place<'a>(&'a self, app: &'a Path, waiting: &'a Path) -> Place<'a, Self> {
        Place {
            mac: self,
            app,
            waiting,
        }
    }

    /// What a program of the system says to `arguments`, or what it complains of.
    fn ask(
        &self,
        name: &str,
        arguments: &[&str],
        path: Option<&Path>,
        patience: Duration,
    ) -> Result<String, String> {
        let answer = self.tools.tool(name).and_then(|tool| {
            let tool = tool.args(arguments).args(path).env("LC_ALL", "C");
            tool.timeout(patience)
                .most_output(1 << 16)
                .run()?
                .or_complaint()
        });
        let answer = answer.map_err(|why| say::error(&why))?;
        Ok(String::from_utf8_lossy(&answer).trim().to_owned())
    }

    fn about(&self, app: &Path) -> Result<About, String> {
        let arguments = ["-convert", "json", "-o", "-", "--"];
        let list = app.join("Contents/Info.plist");
        let text = self.ask("plutil", &arguments, Some(&list), LONGEST)?;
        serde_json::from_str(&text).map_err(|_| "The new version doesn't say what it is".into())
    }
}

/// Whether a disk is open at `at`: what is in it is then on another one than the folder above.
fn is_open(at: &Path) -> bool {
    let disk = |path: &Path| fs::metadata(path).map(|about| about.dev()).ok();
    at.parent().is_some_and(|above| disk(at) != disk(above))
}

/// Whether the macOS called `has` is `needs` or later. Both are numbers with points.
fn is_enough(has: &str, needs: &str) -> bool {
    let numbers = |text: &str| -> Vec<u32> {
        let parts = text.split('.').map(|part| part.parse().unwrap_or(0));
        let mut parts: Vec<u32> = parts.collect();
        parts.resize(3, 0);
        parts
    };
    numbers(has) >= numbers(needs)
}

impl Mac for Real {
    fn open_image(&self, image: &Path, at: &Path) -> Result<(), String> {
        let (Some(at), Some(image)) = (at.to_str(), image.to_str()) else {
            return Err("The folder for updates has a name that macOS can't open".into());
        };
        // It is not shown in the Finder nor opened there, and nothing can be written to it.
        let options = ["attach", "-nobrowse", "-readonly", "-noautoopen", "-verify"];
        let options = [&options[..], &["-mountpoint", at, image]].concat();
        self.ask("hdiutil", &options, None, LONGEST)
            .map(drop)
            .map_err(|why| format!("The disk image doesn't open: {why}"))
    }

    fn close_image(&self, at: &Path) -> Result<(), String> {
        let mut said = Ok(String::new());
        // Something may look into it just now, such as a search. Nothing is ever written to it, so in
        // the end it can be closed all the same.
        for options in [&["detach"][..], &["detach"], &["detach", "-force"]] {
            if !is_open(at) {
                return Ok(());
            }
            said = self.ask("hdiutil", options, Some(at), CLOSES);
            if said.is_err() {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        if is_open(at) {
            let why = said.err().unwrap_or_default();
            return Err(format!("The disk image doesn't close: {why}"));
        }
        Ok(())
    }

    fn check(&self, app: &Path, number: &str) -> Result<(), String> {
        let about = self.about(app)?;
        if (about.id.as_str(), about.program.as_str()) != (MAIA, "maia") {
            return Err("What was downloaded isn't Maia".into());
        }
        if about.version != number {
            return Err("What was downloaded is another version".into());
        }
        let has = self.ask("sw_vers", &["-productVersion"], None, LONGEST)?;
        if !is_enough(&has, &about.needs) {
            return Err(format!("The new version needs macOS {}", about.needs));
        }
        let program = app.join(PROGRAM);
        let mut start = vec![];
        let read = File::open(&program).and_then(|file| file.take(4096).read_to_end(&mut start));
        if read.is_err() || !has_both_processors(&start) {
            return Err("The new version isn't for every Mac".into());
        }
        // That nothing was changed or added since it was packed, and that it calls itself Maia. Who
        // packed it is not in this signature: for that there are the checksums of the release.
        let is_maia = format!("=identifier \"{MAIA}\"");
        let options = ["--verify", "--deep", "--strict", "-R", &is_maia];
        self.ask("codesign", &options, Some(app), LONGEST)
            .map_err(|_| "The new version's signature doesn't fit it".to_owned())?;
        let said = Tool::program(&program).and_then(|tool| {
            let tool = tool.arg("--version").timeout(LONGEST);
            tool.most_output(4096).run()
        });
        let is_it = |text: String| text.trim() == format!("maia {number}");
        if !said.is_ok_and(|answer| answer.ok() && is_it(answer.text())) {
            return Err("This release doesn't run on this system; Maia is unchanged".into());
        }
        Ok(())
    }

    fn number(&self, app: &Path) -> Option<String> {
        let about = self.about(app).ok()?;
        (about.id == MAIA).then_some(about.version)
    }

    fn sum(&self, file: &Path) -> Result<String, String> {
        sum_of(file)
    }

    fn runs(&self, app: &Path) -> bool {
        !programs::of_file(&app.join(PROGRAM)).is_empty()
    }

    fn is_new(&self, app: &Path) {
        // Without it macOS finds out when it starts.
        let _ = opening::register(app);
    }

    fn start(&self, app: &Path) -> Result<Box<dyn FnMut() -> bool>, String> {
        // macOS starts it, as from the Finder, so that it stands for itself there. `open` ends when
        // it does.
        let opened = self.tools.tool("open").and_then(|tool| {
            let tool = tool.args(["-n", "-W"]).arg(app);
            tool.start(Stdio::null(), Stdio::null(), Stdio::null())
        });
        let mut opened = opened.map_err(|why| say::error(&why))?;
        Ok(Box::new(move || {
            matches!(opened.child.try_wait(), Ok(None))
        }))
    }

    fn open(&self, app: &Path) -> Result<(), String> {
        let opened = self.tools.tool("open");
        let opened = opened.and_then(|tool| tool.args(["-n"]).arg(app).run()?.or_complaint());
        opened.map(drop).map_err(|why| say::error(&why))
    }
}

#[cfg(test)]
mod tests;
