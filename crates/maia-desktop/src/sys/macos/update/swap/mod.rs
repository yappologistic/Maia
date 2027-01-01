//! The steps of an update: what is done in which order, and what becomes of it when one fails or the
//! computer stops in the midst of it.
//!
//! The new application is made beside the installed one. Both change places in one step of the file
//! system, so that there is always one at the path where the person has Maia, and a whole one. The old
//! one stays until the new one has said from its window that it is there.
//!
//! What macOS does is asked of [`Mac`]. So every step can be made to fail on any system.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use maia_base::files::{self, load_json, private_folder, save_json};
use maia_base::say;
use serde::{Deserialize, Serialize};

use crate::update::Went;

/// The folder beside Maia for what takes its place, and then for the old one. It has no `.app` in it,
/// so macOS does not take it for a second Maia.
const SIDE: &str = ".maia-update";
const NEXT: &str = "next";
/// The application on the disk image of a release, and the program in it.
pub(crate) const APP: &str = "Maia.app";
pub(crate) const PROGRAM: &str = "Contents/MacOS/maia";

/// In the folder of downloads: the image, where it is opened, what the program that is left behind
/// has begun, which the new Maia takes away to say that it is there, and why it is not.
const IMAGE: &str = "Maia.dmg";
const DISK: &str = "disk";
const BEGUN: &str = "begun.json";
const FAILED: &str = "failed.json";

/// An application as large as this, or of more parts, is not Maia.
const LARGEST: u64 = 512 << 20;
const MOST_PARTS: usize = 5_000;

/// How often is looked, at first and when it takes longer.
const LOOK: Duration = Duration::from_millis(100);
const SELDOM: Duration = Duration::from_secs(2);

/// What an update needs of macOS.
pub(crate) trait Mac {
    /// Opens the disk image in the empty folder `at`, for reading only and without showing it.
    fn open_image(&self, image: &Path, at: &Path) -> Result<(), String>;
    /// Closes what is open at `at`, if anything is.
    fn close_image(&self, at: &Path) -> Result<(), String>;
    /// Whether the application at `app` is Maia of the version `number`, whole, and runs here.
    fn check(&self, app: &Path, number: &str) -> Result<(), String>;
    /// The version of the Maia at `app`.
    fn number(&self, app: &Path) -> Option<String>;
    /// The SHA-256 of a file.
    fn sum(&self, file: &Path) -> Result<String, String>;
    /// Whether another Maia of this person runs from `app`.
    fn runs(&self, app: &Path) -> bool;
    /// Tells macOS that another application is at `app`.
    fn is_new(&self, app: &Path);
    /// Starts the application at `app`. What is returned says whether it still runs.
    fn start(&self, app: &Path) -> Result<Box<dyn FnMut() -> bool>, String>;
    /// The same for one that nobody waits for.
    fn open(&self, app: &Path) -> Result<(), String>;
    /// How long it is waited for other windows of Maia to close.
    fn patience(&self) -> Duration {
        Duration::from_secs(60)
    }
    /// Called with each turn that is taken.
    fn has_turn(&self, _: &File) {}
    /// Called before each change of files, with what comes next.
    fn step(&self, _: &'static str) -> io::Result<()> {
        Ok(())
    }
}

/// What the program that is left behind has begun, and how it went.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Note {
    /// The number of the new version.
    version: String,
    /// Why it is not there.
    why: String,
}

/// An application that is ready to be put in place.
#[derive(Debug)]
pub(crate) struct Next {
    pub(crate) number: String,
    /// The SHA-256 of its program, which the signature of all the rest is in.
    pub(crate) sum: String,
    /// The turn: no other window of Maia touches the files of an update while this is there.
    turn: File,
}

impl Next {
    /// The same turn for the program that finishes the update. It is over when nobody has it any more,
    /// so there is no moment between the two in which another Maia could take it.
    pub(crate) fn hand_over(&self) -> io::Result<File> {
        self.turn.try_clone()
    }
}

/// Why no application was made ready.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stopped {
    /// Two folders cannot change places there, or none can be made.
    NoPlace,
    /// For the person.
    Why(String),
}

impl From<String> for Stopped {
    fn from(why: String) -> Self {
        Self::Why(why)
    }
}

/// Where an update happens.
pub(crate) struct Place<'a, M> {
    pub(crate) mac: &'a M,
    /// The installed application.
    pub(crate) app: &'a Path,
    /// Where downloads wait, in Maia's own cache folder.
    pub(crate) waiting: &'a Path,
}

fn words<T>(done: io::Result<T>) -> Result<T, String> {
    done.map_err(|error| say::error(&error))
}

/// Has the names in `folder` reach the disk.
fn keep(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

/// Takes away the folder at `path` with all that is in it. A link there is not followed, nor is
/// anything else taken away than a folder of this person.
fn remove_folder(path: &Path) -> io::Result<()> {
    let about = match fs::symlink_metadata(path) {
        Ok(about) => about,
        Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(why) => return Err(why),
    };
    if !about.is_dir() || about.uid() != rustix::process::getuid().as_raw() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::remove_dir_all(path)
}

fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(why) if why.kind() != io::ErrorKind::NotFound => Err(why),
        _ => Ok(()),
    }
}

/// Ends the turn for all who have it. To close the file is not enough: a program that is just being
/// started has all that is open here until it begins, and the next Maia would leave what it finds.
fn is_over(turn: &File) {
    // Where it cannot be said, it is over with the last who has it.
    let _ = turn.unlock();
}

impl<M: Mac> Place<'_, M> {
    fn side(&self) -> PathBuf {
        self.app.with_file_name(SIDE)
    }

    fn next(&self) -> PathBuf {
        self.side().join(NEXT)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.waiting.join(name)
    }

    /// The turn of this program at the files of an update.
    fn turn(&self) -> Result<File, String> {
        words(private_folder(self.waiting))?;
        let turn = files::turn(self.waiting);
        let turn = turn.ok_or("Another window of Maia is at work on an update")?;
        self.mac.has_turn(&turn);
        Ok(turn)
    }

    /// Takes away all that an update leaves, for whoever has the turn.
    fn clear(&self) -> Result<(), String> {
        let disk = self.at(DISK);
        if disk.exists() {
            self.mac.close_image(&disk)?;
            // Only an empty folder goes this way, never what is on the image.
            words(fs::remove_dir(&disk))?;
        }
        words(self.mac.step("clear"))?;
        words(remove_folder(&self.side()))?;
        for name in [IMAGE, FAILED, BEGUN] {
            words(remove_file(&self.at(name)))?;
        }
        Ok(())
    }

    /// The same when it is over. What stays is in nobody's way, and the next one tries again.
    fn tidy(&self) {
        if self.clear().is_ok() {
            // It goes when nothing else is in it. As long as it is there, somebody has to clear up.
            let _ = fs::remove_dir(self.waiting);
        }
    }

    /// Gets the application of the version `number` ready beside the installed one. `download` puts
    /// the checked image of the release into the file that it is given.
    pub(crate) fn get_ready(
        &self,
        number: &str,
        download: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<Next, Stopped> {
        let turn = self.turn()?;
        match self.make_ready(number, download) {
            Ok(sum) => Ok(Next {
                number: number.to_owned(),
                sum,
                turn,
            }),
            Err(why) => {
                is_over(&turn);
                Err(why)
            }
        }
    }

    /// The same for whoever has the turn. What is returned is the sum of the new program.
    fn make_ready(
        &self,
        number: &str,
        download: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<String, Stopped> {
        self.clear()?;
        // First of all, so that nothing is fetched for nothing.
        if self.make_side().is_err() {
            self.tidy();
            return Err(Stopped::NoPlace);
        }
        let made = self.make_next(number, download);
        made.map_err(|why| {
            self.tidy();
            why.into()
        })
    }

    fn make_next(
        &self,
        number: &str,
        download: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<String, String> {
        let (image, disk, next) = (self.at(IMAGE), self.at(DISK), self.next());
        // Made here, so that it is nobody else's file or link.
        let mut new = OpenOptions::new();
        words(new.write(true).create_new(true).mode(0o600).open(&image))?;
        download(&image)?;
        words(DirBuilder::new().mode(0o700).create(&disk))?;
        let copied = self.mac.open_image(&image, &disk).and_then(|()| {
            words(self.mac.step("copy"))?;
            words(copy(&disk.join(APP), &next))
        });
        // Also when it only seemed not to open.
        let closed = self.mac.close_image(&disk);
        copied.and(closed)?;
        words(fs::remove_dir(&disk).and_then(|()| remove_file(&image)))?;
        self.mac.check(&next, number)?;
        self.mac.sum(&next.join(PROGRAM))
    }

    /// Makes the folder beside Maia, and sees whether two things in it can change places in one step.
    fn make_side(&self) -> io::Result<()> {
        self.mac.step("make")?;
        let side = self.side();
        DirBuilder::new().mode(0o700).create(&side)?;
        let pair = ["one", "other"].map(|name| side.join(name));
        for folder in &pair {
            DirBuilder::new().mode(0o700).create(folder)?;
        }
        let [one, other] = &pair;
        files::swap(one, other)?;
        pair.iter().try_for_each(fs::remove_dir)
    }

    /// Has both applications change places.
    fn swap(&self, step: &'static str) -> Result<(), String> {
        words(self.mac.step(step).and_then(|()| {
            files::swap(&self.next(), self.app)?;
            // It is done. That it is still so after a power cut is not worth undoing it for.
            let _ = keep(&self.side());
            let _ = self.app.parent().map(keep);
            Ok(())
        }))?;
        self.mac.is_new(self.app);
        Ok(())
    }

    /// Whether `given` is the turn that [`Next::hand_over`] gave away.
    pub(crate) fn is_turn(&self, given: &File) -> bool {
        let which = |about: fs::Metadata| (about.dev(), about.ino());
        let (Ok(given_one), Ok(ours)) = (given.metadata(), fs::symlink_metadata(self.waiting))
        else {
            return false;
        };
        // Who has it can take it once more, and nobody else can.
        ours.is_dir() && which(given_one) == which(ours) && given.try_lock().is_ok()
    }

    /// Puts the application that was made ready in place once no window of Maia is left, and starts it.
    /// When that fails, the one from before is there again and is started. `turn` is what the Maia that
    /// made it ready handed over, and `old` its version.
    pub(crate) fn finish(
        &self,
        turn: &File,
        number: &str,
        sum: &str,
        old: &str,
    ) -> Result<(), String> {
        let Err(why) = self.replace(number, sum, old) else {
            self.tidy();
            is_over(turn);
            return Ok(());
        };
        // The old one may be the only one that starts. In doubt both stay, and the next Maia that does
        // start clears up.
        if self.mac.number(&self.next()).is_some_and(|it| it != old) {
            let _ = self.clear();
        }
        self.tell(number, why);
        // The Maia before has it too, and may hang and never end.
        is_over(turn);
        self.mac.open(self.app)
    }

    /// Writes down for the next Maia why it is not of the version `number`.
    pub(crate) fn tell(&self, number: &str, why: String) {
        let version = number.to_owned();
        let note = Note { version, why };
        // Without it the next one says nothing, and is there all the same.
        let _ = private_folder(self.waiting).and_then(|()| save_json(&self.at(FAILED), &note));
    }

    fn replace(&self, number: &str, sum: &str, old: &str) -> Result<(), String> {
        let note = Note {
            version: number.to_owned(),
            why: String::new(),
        };
        words(self.mac.step("note"))?;
        words(save_json(&self.at(BEGUN), &note))?;
        let begun = Instant::now();
        loop {
            while self.mac.runs(self.app) {
                if begun.elapsed() > self.mac.patience() {
                    return Err("Maia was still open after a minute".into());
                }
                std::thread::sleep(LOOK);
            }
            if self.mac.number(self.app).as_deref() != Some(old) {
                return Err("Something else has the place of Maia".into());
            }
            let is = self.mac.sum(&self.next().join(PROGRAM));
            if is.map_err(|why| format!("The new version can't be read any more: {why}"))? != sum {
                return Err("The new version was changed on this computer".into());
            }
            self.swap("swap")?;
            // The person may have started the old one since it was looked for. The new one would leave
            // all to its window and end, as if it did not work.
            if !self.mac.runs(&self.next()) {
                break;
            }
            self.swap("swap back")?;
        }
        if let Err(why) = self.comes_up() {
            return match self.swap("swap back") {
                Ok(()) => Err(why),
                // Better one that may not start than none at all.
                Err(other) => Err(format!("{why}. The version before is not back: {other}")),
            };
        }
        Ok(())
    }

    /// Starts the new one and waits until its window says that it is there. One that hangs is waited
    /// for as long as it runs: the person ends it, and then the old one comes back.
    fn comes_up(&self) -> Result<(), String> {
        words(self.mac.step("start"))?;
        let mut still_runs = self.mac.start(self.app)?;
        let begun = Instant::now();
        loop {
            // In this order: it may say so and end between the two looks. When the person started the
            // new one too, ours has left it to that, which says so in its place.
            let runs = still_runs() || self.mac.runs(self.app);
            if !self.at(BEGUN).exists() {
                return Ok(());
            }
            if !runs {
                return Err("The new version doesn't start on this computer".into());
            }
            std::thread::sleep(if begun.elapsed() < self.mac.patience() {
                LOOK
            } else {
                SELDOM
            });
        }
    }

    /// How the last update went, told once to the Maia that runs, which is of `version`. It answers
    /// the one that waits for it, and takes away what an update left that was cut off.
    pub(crate) fn outcome(&self, version: &str) -> Option<Went> {
        // Most of the time there is nothing, and that is all that is looked at.
        if !self.waiting.is_dir() {
            return None;
        }
        // Somebody else has it while an update goes on. That is not waited for.
        let turn = File::open(self.waiting).ok();
        let turn = turn.filter(|folder| folder.try_lock().is_ok());
        if let Some(turn) = &turn {
            self.mac.has_turn(turn);
        }
        let read = |name| -> Option<Note> {
            let file = self.at(name);
            file.is_file().then(|| load_json(&file).or_default())
        };
        let told = if let Some(note) = read(FAILED) {
            let _ = remove_file(&self.at(FAILED));
            Some(Went::Badly(format!(
                "Maia is not updated to {}: {}",
                note.version, note.why
            )))
        } else if let Some(note) = read(BEGUN) {
            if note.version == version {
                // To take something away works on a full disk too.
                let _ = remove_file(&self.at(BEGUN));
                Some(Went::Well(note.version))
            } else if turn.is_none() {
                Some(Went::Waits)
            } else {
                Some(Went::Badly(format!(
                    "Maia is not updated to {}: it was cut off before it was done",
                    note.version
                )))
            }
        } else {
            None
        };
        if let Some(turn) = turn {
            self.tidy();
            is_over(&turn);
        }
        told
    }
}

/// Copies the application at `from` to `to`, which is not there yet, onto the disk itself. Only
/// plain files, folders and links that stay in it are taken, and of their rights only whether a file
/// can be run.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let mut room = Room {
        bytes: LARGEST,
        parts: MOST_PARTS,
    };
    copy_folder(from, to, 0, &mut room)
}

/// How much more may come.
struct Room {
    bytes: u64,
    parts: usize,
}

/// `depth` is how many folders are above `from` in the application.
fn copy_folder(from: &Path, to: &Path, depth: usize, room: &mut Room) -> io::Result<()> {
    if !fs::symlink_metadata(from)?.is_dir() || depth > 32 {
        return Err(strange());
    }
    DirBuilder::new().mode(0o755).create(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        room.parts = room.parts.checked_sub(1).ok_or_else(strange)?;
        let (one, copy) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_folder(&one, &copy, depth + 1, room)?;
        } else if kind.is_symlink() {
            let target = fs::read_link(&one)?;
            if !stays(&target, depth) {
                return Err(strange());
            }
            std::os::unix::fs::symlink(target, copy)?;
        } else if kind.is_file() {
            copy_file(&one, &copy, room)?;
        } else {
            return Err(strange());
        }
    }
    keep(to)
}

fn copy_file(from: &Path, to: &Path, room: &mut Room) -> io::Result<()> {
    let from = File::open(from)?;
    let about = from.metadata()?;
    room.bytes = room.bytes.checked_sub(about.len()).ok_or_else(strange)?;
    let can_run = about.permissions().mode() & 0o111 != 0;
    let mode = if can_run { 0o755 } else { 0o644 };
    let mut new = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(to)?;
    if io::copy(&mut io::Read::take(from, about.len()), &mut new)? != about.len() {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    // The person's mask may have taken some away.
    new.set_permissions(fs::Permissions::from_mode(mode))?;
    new.sync_all()
}

/// Whether a link to `target`, in a folder `depth` below the top of the application, leads to
/// something in it. It may only go up first and then down: on the way down may be another link, and
/// nobody knows what is above that.
fn stays(target: &Path, depth: usize) -> bool {
    let up = |part: &Component<'_>| matches!(part, Component::ParentDir);
    let down = |part: Component<'_>| matches!(part, Component::Normal(_));
    let ups = target.components().take_while(up).count();
    let mut rest = target.components().skip(ups).peekable();
    ups <= depth && rest.peek().is_some() && rest.all(down)
}

fn strange() -> io::Error {
    io::Error::other("The new version holds something that isn't Maia's")
}

/// Intel and Apple silicon, as macOS numbers them.
const PROCESSORS: [u32; 2] = [0x0100_0007, 0x0100_000c];

/// Whether the program that begins with `start` has a part for each processor that a Mac can have.
/// Such a one begins with a list: a mark, how many parts there are, and five numbers for each, the
/// first of which is the processor.
pub(crate) fn has_both_processors(start: &[u8]) -> bool {
    let mut numbers = start
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| u32::from_be_bytes(*bytes));
    if numbers.next() != Some(0xcafe_babe) {
        return false;
    }
    let count = numbers.next().unwrap_or_default();
    // A class of Java has the same mark, and its version where the count is.
    if count > 8 {
        return false;
    }
    let parts = numbers.step_by(5).take(count as usize);
    let parts: Vec<u32> = parts.collect();
    PROCESSORS.iter().all(|one| parts.contains(one))
}

#[cfg(test)]
mod tests;
