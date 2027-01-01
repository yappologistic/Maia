use std::cell::{Cell, RefCell};

use maia_base::tool::Tool;
use maia_testkit::TempFolder;

use super::*;
use crate::testing::put;

const OLD: &str = "0.8.0";
const NEW: &str = "9.9.9";
/// The files of a made-up Maia. Each holds its version, so that a mix of two can be told.
const PARTS: [&str; 3] = [
    PROGRAM,
    "Contents/Info.plist",
    "Contents/Resources/maia.icns",
];

fn make_app(at: &Path, number: &str) {
    for part in PARTS {
        put(&at.join(part), number);
    }
    fs::set_permissions(at.join(PROGRAM), fs::Permissions::from_mode(0o755)).unwrap();
}

/// The version of the application there, when it is whole.
fn whole(app: &Path) -> Option<String> {
    let numbers = PARTS.map(|part| fs::read_to_string(app.join(part)).ok());
    let mode = fs::metadata(app.join(PROGRAM)).ok()?.permissions().mode();
    let [first, rest @ ..] = &numbers;
    (mode & 0o100 != 0 && rest.iter().all(|one| one == first)).then(|| first.clone())?
}

/// A Mac that does what it is told to, in a folder. At each step it can fail, and before each the
/// whole folder is copied: that is what there is when the computer stops there.
struct Fake {
    root: PathBuf,
    shots: Option<PathBuf>,
    steps: Cell<usize>,
    /// The step that fails, and another one.
    fails: Cell<[usize; 2]>,
    /// The new version ends as soon as it is started.
    is_broken: Cell<bool>,
    is_open: Cell<bool>,
    /// The version of an application cannot be read, as when the disk does not answer.
    is_silent: Cell<bool>,
    /// A Maia that the person starts just before this step, and how often it is still found running.
    slips_in: Cell<(&'static str, usize)>,
    patience: Cell<Duration>,
    other: RefCell<Option<Other>>,
    /// Every turn that was taken. A program that is just being started has all open files of ours for a
    /// moment, so a turn is over only when that is said.
    turns: RefCell<Vec<File>>,
    /// What a Maia that was started said of the update.
    said: RefCell<Vec<Option<Went>>>,
}

/// A Maia that the person started. The ones that are started after it leave it to its window.
struct Other {
    number: String,
    looks: usize,
}

impl Fake {
    fn new(root: &Path, shots: Option<PathBuf>) -> Self {
        Self {
            root: root.to_owned(),
            shots,
            steps: Cell::new(0),
            fails: Cell::new([0; 2]),
            is_broken: Cell::new(false),
            is_open: Cell::new(false),
            is_silent: Cell::new(false),
            slips_in: Cell::new(("", 0)),
            patience: Cell::new(Duration::from_millis(20)),
            other: RefCell::default(),
            turns: RefCell::default(),
            said: RefCell::default(),
        }
    }

    fn come(&self) -> Result<(), String> {
        let step = self.steps.get() + 1;
        self.steps.set(step);
        if let Some(shots) = &self.shots {
            copy_all(&self.root, &shots.join(step.to_string()));
        }
        if self.fails.get().contains(&step) {
            return Err(format!("step {step} fails"));
        }
        Ok(())
    }

    /// A Maia at `app` has its window and says how the update went.
    fn says(&self, app: &Path) {
        let paths = [app.to_owned(), self.root.join("cache/updates")];
        let said = self.place(&paths).outcome(&whole(app).unwrap());
        self.said.borrow_mut().push(said);
    }

    fn place<'a>(&'a self, paths: &'a [PathBuf; 2]) -> Place<'a, Self> {
        let [app, waiting] = paths;
        Place {
            mac: self,
            app,
            waiting,
        }
    }
}

impl Mac for Fake {
    fn open_image(&self, _: &Path, at: &Path) -> Result<(), String> {
        make_app(&at.join(APP), NEW);
        std::os::unix::fs::symlink("/Applications", at.join("Applications")).unwrap();
        // As a disk image can open and hdiutil say that it did not.
        self.come()
    }

    fn close_image(&self, at: &Path) -> Result<(), String> {
        self.come()?;
        fs::remove_dir_all(at).unwrap();
        fs::create_dir(at).unwrap();
        Ok(())
    }

    fn check(&self, app: &Path, number: &str) -> Result<(), String> {
        self.come()?;
        let is_it = whole(app).as_deref() == Some(number);
        is_it.then_some(()).ok_or_else(|| "It is not whole".into())
    }

    fn number(&self, app: &Path) -> Option<String> {
        // Before the swap it can be read.
        let is_swapped = whole(&installed(&self.root)[0]).as_deref() == Some(NEW);
        whole(app).filter(|_| !(self.is_silent.get() && is_swapped))
    }

    fn sum(&self, file: &Path) -> Result<String, String> {
        self.come()?;
        words(fs::read_to_string(file))
    }

    fn runs(&self, app: &Path) -> bool {
        // A program is found where its file is now, also when that was moved since.
        let mut other = self.other.borrow_mut();
        if let Some(Other { number, looks }) = &mut *other
            && whole(app).as_ref() == Some(number)
        {
            *looks -= 1;
            if *looks == 0 {
                let of_new = other.take().filter(|it| it.number == NEW);
                drop(other);
                let _ = of_new.map(|_| self.says(app));
            }
            return true;
        }
        self.is_open.get()
    }

    fn is_new(&self, _: &Path) {}

    fn start(&self, app: &Path) -> Result<Box<dyn FnMut() -> bool>, String> {
        self.come()?;
        let number = whole(app).unwrap();
        if number == NEW && self.is_broken.get() {
            return Ok(Box::new(|| false));
        }
        if self.other.borrow().is_some() {
            return Ok(Box::new(|| false));
        }
        self.says(app);
        Ok(Box::new(|| true))
    }

    fn open(&self, app: &Path) -> Result<(), String> {
        self.start(app).map(drop)
    }

    fn patience(&self) -> Duration {
        self.patience.get()
    }

    fn has_turn(&self, turn: &File) {
        self.turns.borrow_mut().push(turn.try_clone().unwrap());
    }

    fn step(&self, step: &'static str) -> io::Result<()> {
        if self.slips_in.get().0 == step {
            let (_, looks) = self.slips_in.take();
            let number = whole(&installed(&self.root)[0]).unwrap();
            *self.other.borrow_mut() = Some(Other { number, looks });
        }
        self.come().map_err(io::Error::other)
    }
}

/// Copies what is at `from` as it is, links too.
fn copy_all(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let (one, copy) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type().unwrap().is_dir() {
            copy_all(&one, &copy);
        } else if let Ok(target) = fs::read_link(&one) {
            std::os::unix::fs::symlink(target, copy).unwrap();
        } else {
            fs::copy(one, copy).unwrap();
        }
    }
}

fn installed(root: &Path) -> [PathBuf; 2] {
    [
        root.join("Applications").join(APP),
        root.join("cache/updates"),
    ]
}

/// An update from the first step to the last. What fails is returned.
fn update(mac: &Fake) -> Result<(), String> {
    let paths = installed(&mac.root);
    let place = mac.place(&paths);
    let next = place.get_ready(NEW, |image| {
        mac.come()?;
        words(fs::write(image, "an image"))
    });
    let next = match next {
        Ok(next) => next,
        Err(Stopped::NoPlace) => return Err("no place".into()),
        Err(Stopped::Why(why)) => return Err(why),
    };
    let (number, sum) = (next.number.clone(), next.sum.clone());
    let turn = words(next.hand_over())?;
    // Maia closes.
    drop(next);
    place.finish(&turn, &number, &sum, OLD)
}

/// The Maia that made `next` ready ends, and with it all that it had open.
fn ends(mac: &Fake, next: Next) {
    drop(next);
    mac.turns.take();
}

fn is_free(mac: &Fake) -> bool {
    let waiting = File::open(&installed(&mac.root)[1]).unwrap();
    let is = waiting.try_lock().is_ok();
    // For a program that is just being started too.
    waiting.unlock().unwrap();
    is
}

fn becomes_free(mac: &Fake) {
    let begun = Instant::now();
    while !is_free(mac) {
        assert!(begun.elapsed() < Duration::from_secs(20), "it never ends");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether nothing is there but Maia.
fn is_tidy(root: &Path) -> bool {
    let beside = fs::read_dir(root.join("Applications")).unwrap().count();
    beside == 1 && !root.join("cache/updates").exists()
}

/// Starts the Maia that is in `root`, and has it updated if it is not.
fn goes_on(root: &Path) -> Option<Went> {
    let [app, waiting] = installed(root);
    let number = whole(&app).expect("there is a whole Maia");
    let mac = Fake::new(root, None);
    let paths = [app.clone(), waiting];
    let said = mac.place(&paths).outcome(&number);
    assert!(is_tidy(root), "the next start clears up");
    if number == OLD {
        update(&mac).unwrap();
        assert_eq!(whole(&app).as_deref(), Some(NEW));
        assert!(is_tidy(root));
    }
    said
}

fn start() -> (TempFolder, Fake) {
    let folder = TempFolder::new();
    let root = folder.path().join("root");
    make_app(&installed(&root)[0], OLD);
    let mac = Fake::new(&root, Some(folder.path().join("shots")));
    (folder, mac)
}

#[test]
fn the_new_one_is_in_place_and_says_so_and_nothing_else_is_left() {
    let (_folder, mac) = start();
    update(&mac).unwrap();
    assert_eq!(
        whole(&installed(&mac.root)[0]).as_deref(),
        Some(NEW),
        "it is there"
    );
    assert!(is_tidy(&mac.root));
    assert_eq!(*mac.said.borrow(), [Some(Went::Well(NEW.into()))]);
}

/// The computer stops, or Maia is ended, before any of the steps.
#[test]
fn whenever_it_stops_there_is_a_whole_maia_that_clears_up_and_can_be_updated() {
    for (is_broken, slips_in) in [(false, ""), (true, ""), (false, "swap")] {
        let (folder, mac) = start();
        mac.is_broken.set(is_broken);
        mac.slips_in.set((slips_in, 2));
        mac.patience.set(Duration::from_secs(60));
        update(&mac).unwrap();
        let steps = mac.steps.get();
        assert!(steps > 12, "only {steps}");
        let (mut seen, mut told) = ([false; 2], 0);
        for step in 1..=steps {
            let root = folder.path().join(format!("shots/{step}"));
            let number = whole(&installed(&root)[0]).expect("a whole one");
            let said = goes_on(&root);
            if number == NEW {
                // Once the one that was started has said it, nobody else does.
                assert!(!matches!(said, Some(Went::Badly(_))), "at {step}");
                told += usize::from(said.is_some());
            } else {
                assert!(!matches!(said, Some(Went::Well(_))), "at {step}");
            }
            seen[usize::from(number == NEW)] = true;
        }
        assert_eq!(seen, [true; 2], "both were there at some time");
        assert_ne!(told, 0);
    }
}

#[test]
fn whatever_fails_there_is_a_whole_maia_that_can_be_updated() {
    for is_broken in [false, true] {
        let steps = {
            let (_folder, mac) = start();
            mac.is_broken.set(is_broken);
            let _ = update(&mac);
            mac.steps.get()
        };
        for step in 1..=steps {
            let (_folder, mac) = start();
            mac.is_broken.set(is_broken);
            mac.fails.set([step, 0]);
            let _ = update(&mac);
            let app = &installed(&mac.root)[0];
            let number = whole(app).unwrap_or_else(|| panic!("none after {step}"));
            let beside = mac.root.join("Applications/.maia-update/next");
            if is_broken && number == NEW {
                // Changing back was what failed.
                assert_eq!(whole(&beside).as_deref(), Some(OLD), "at {step}");
            } else {
                goes_on(&mac.root);
            }
        }
    }
}

#[test]
fn the_one_that_works_is_kept_when_nobody_can_say_which_it_is() {
    let mut kept = 0;
    for step in 1..=20 {
        let (_folder, mac) = start();
        mac.is_broken.set(true);
        mac.is_silent.set(true);
        mac.fails.set([step, 0]);
        let _ = update(&mac);
        if whole(&installed(&mac.root)[0]).as_deref() == Some(NEW) {
            // It does not start, and changing back was what failed.
            let beside = mac.root.join("Applications/.maia-update/next");
            assert_eq!(whole(&beside).as_deref(), Some(OLD), "at {step}");
            kept += 1;
        }
    }
    assert_eq!(kept, 1);
}

#[test]
fn a_maia_that_starts_between_the_old_one_and_the_finisher_takes_nothing_away() {
    let (_folder, mac) = start();
    let paths = installed(&mac.root);
    let place = mac.place(&paths);
    let next = place.get_ready(NEW, |_| Ok(())).unwrap();
    let (sum, turn) = (next.sum.clone(), next.hand_over().unwrap());
    drop(next);
    assert_eq!(place.outcome(OLD), None);
    assert!(place.is_turn(&turn), "it is still ours");
    place.finish(&turn, NEW, &sum, OLD).unwrap();
    assert_eq!(*mac.said.borrow(), [Some(Went::Well(NEW.into()))]);
}

#[test]
fn a_maia_that_the_person_starts_meanwhile_is_not_taken_for_a_new_one_that_fails() {
    // The old one, just before both change places. It is waited for.
    let (_folder, mac) = start();
    mac.slips_in.set(("swap", 3));
    mac.patience.set(Duration::from_secs(60));
    update(&mac).unwrap();
    assert_eq!(*mac.said.borrow(), [Some(Went::Well(NEW.into()))]);
    assert_eq!(
        whole(&installed(&mac.root)[0]).as_deref(),
        Some(NEW),
        "it is in place"
    );
    assert!(is_tidy(&mac.root));
    // And when it does not close.
    let (_folder, mac) = start();
    mac.slips_in.set(("swap", 1000));
    update(&mac).unwrap();
    assert_eq!(whole(&installed(&mac.root)[0]).as_deref(), Some(OLD));
}

#[test]
fn a_new_one_that_the_person_started_answers_too() {
    let (_folder, mac) = start();
    mac.slips_in.set(("start", 3));
    update(&mac).unwrap();
    assert_eq!(*mac.said.borrow(), [Some(Went::Well(NEW.into()))]);
    assert_eq!(whole(&installed(&mac.root)[0]).as_deref(), Some(NEW));
    assert!(is_tidy(&mac.root));
}

#[test]
fn only_what_was_handed_over_is_taken_for_the_turn() {
    let (folder, mac) = start();
    let paths = installed(&mac.root);
    let place = mac.place(&paths);
    let next = place.get_ready(NEW, |_| Ok(())).unwrap();
    assert!(place.is_turn(&next.hand_over().unwrap()));
    let other = File::open(place.waiting).unwrap();
    assert!(!place.is_turn(&other), "somebody else has it");
    assert!(!place.is_turn(&File::open(folder.path()).unwrap()));
}

/// As the Maia that closes does it, with a shell in the place of the finisher.
#[test]
fn the_turn_goes_to_a_program_and_ends_with_it() {
    let (folder, mac) = start();
    let paths = installed(&mac.root);
    let place = mac.place(&paths);
    let next = place.get_ready(NEW, |_| Ok(())).unwrap();
    let go = folder.path().join("go");
    let wait = "until [ -e \"$0\" ]; do sleep 0.02; done";
    let tool = Tool::program(Path::new("/bin/sh")).unwrap();
    let tool = tool.input_file(next.hand_over().unwrap());
    tool.args(["-c", wait]).arg(&go).launch().unwrap();
    ends(&mac, next);
    assert!(!is_free(&mac), "the program has it");
    put(&go, "");
    becomes_free(&mac);
}

#[test]
fn an_old_one_that_does_not_close_is_told_of() {
    let (_folder, mac) = start();
    let paths = installed(&mac.root);
    let place = mac.place(&paths);
    let next = place.get_ready(NEW, |_| Ok(())).unwrap();
    mac.is_open.set(true);
    let turn = next.hand_over().unwrap();
    let went = place.finish(&turn, NEW, &next.sum, OLD);
    assert_eq!(went, Ok(()), "a Maia is opened");
    let said = mac.said.borrow();
    let [Some(Went::Badly(why))] = said.as_slice() else {
        panic!("{said:?}");
    };
    assert!(why.contains("still open"), "{why}");
}

#[test]
fn one_that_does_not_start_gives_way_to_the_old_one_which_says_so() {
    let (_folder, mac) = start();
    mac.is_broken.set(true);
    update(&mac).unwrap();
    assert_eq!(whole(&installed(&mac.root)[0]).as_deref(), Some(OLD));
    assert!(is_tidy(&mac.root));
    let said = mac.said.borrow();
    let [Some(Went::Badly(why))] = said.as_slice() else {
        panic!("{said:?}");
    };
    assert!(why.contains("doesn't start") && why.contains(NEW), "{why}");
}

#[test]
fn what_was_changed_since_it_was_checked_is_not_put_in_place() {
    let says = |change: &dyn Fn(&Fake, &Place<'_, Fake>)| {
        let (_folder, mac) = start();
        let paths = installed(&mac.root);
        let place = mac.place(&paths);
        let next = place.get_ready(NEW, |_| Ok(())).unwrap();
        let (sum, turn) = (next.sum.clone(), next.hand_over().unwrap());
        drop(next);
        change(&mac, &place);
        place.finish(&turn, NEW, &sum, OLD).unwrap();
        assert!(is_tidy(&mac.root));
        let said = mac.said.borrow().clone();
        match said.as_slice() {
            [Some(Went::Badly(why))] => (why.clone(), whole(&paths[0])),
            other => panic!("{other:?}"),
        }
    };
    let (why, there) = says(&|_, place| make_app(&place.next(), "6.6.6"));
    assert!(why.contains("was changed"), "{why}");
    assert_eq!(there.as_deref(), Some(OLD));
    let (why, there) = says(&|_, place| fs::remove_dir_all(place.next()).unwrap());
    assert!(why.contains("can't be read"), "{why}");
    assert_eq!(there.as_deref(), Some(OLD));
    let (why, there) = says(&|_, place| make_app(place.app, "1.0.0"));
    assert!(why.contains("Something else"), "{why}");
    assert_eq!(there.as_deref(), Some("1.0.0"), "it is left alone");
    let (why, there) = says(&|mac, _| mac.is_open.set(true));
    assert!(why.contains("still open"), "{why}");
    assert_eq!(there.as_deref(), Some(OLD));
}

#[test]
fn while_one_is_ready_no_other_window_takes_it_away() {
    let (_folder, mac) = start();
    let paths = installed(&mac.root);
    let place = mac.place(&paths);
    let next = place.get_ready(NEW, |_| Ok(())).unwrap();
    assert_eq!(place.outcome(OLD), None);
    assert!(matches!(
        place.get_ready(NEW, |_| Ok(())),
        Err(Stopped::Why(why)) if why.contains("Another window")
    ));
    assert_eq!(whole(&place.next()).as_deref(), Some(NEW));
    ends(&mac, next);
    becomes_free(&mac);
    assert_eq!(place.outcome(OLD), None, "it was never asked for");
    assert!(is_tidy(&mac.root));
}

#[test]
fn what_is_no_folder_of_ours_is_neither_followed_nor_taken_away() {
    let (folder, mac) = start();
    let others = folder.path().join("others");
    put(&others.join("photo.jpg"), "mine");
    let side = mac.root.join("Applications/.maia-update");
    std::os::unix::fs::symlink(&others, &side).unwrap();
    assert!(update(&mac).is_err());
    assert!(others.join("photo.jpg").exists() && side.is_symlink());
    let [app, waiting] = installed(&mac.root);
    assert_eq!(whole(&app).as_deref(), Some(OLD));
    // The same for where the image is opened.
    fs::remove_file(&side).unwrap();
    fs::create_dir_all(&waiting).unwrap();
    std::os::unix::fs::symlink(others.join("photo.jpg"), waiting.join(IMAGE)).unwrap();
    update(&mac).unwrap();
    let photo = fs::read_to_string(others.join("photo.jpg")).unwrap();
    assert_eq!(photo, "mine");
}

#[test]
fn an_application_is_copied_without_what_could_lead_out_of_it() {
    let folder = TempFolder::new();
    let at = |name: &str| folder.path().join(name);
    make_app(&at("app"), NEW);
    std::os::unix::fs::symlink("../MacOS/maia", at("app/Contents/Resources/link")).unwrap();
    fs::set_permissions(
        at("app/Contents/Info.plist"),
        fs::Permissions::from_mode(0o4666),
    )
    .unwrap();
    copy(&at("app"), &at("copy")).unwrap();
    assert_eq!(whole(&at("copy")).as_deref(), Some(NEW));
    let mode = |name| fs::metadata(at(name)).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode("copy/Contents/Info.plist"), 0o644);
    assert_eq!(mode("copy/Contents/MacOS/maia"), 0o755);
    assert!(at("copy/Contents/Resources/link").is_symlink());
    for (number, target) in ["/etc", "../../..", "sub/../../../../x", "..", "."]
        .iter()
        .enumerate()
    {
        let app = at(&format!("bad{number}"));
        make_app(&app, NEW);
        std::os::unix::fs::symlink(target, app.join("link")).unwrap();
        assert!(copy(&app, &at(&format!("to{number}"))).is_err(), "{target}");
    }
    assert!(stays(Path::new("../../a/b"), 2) && !stays(Path::new("../../a/b"), 1));
    // Each of the two stays in it, and one over the other does not.
    assert!(!stays(Path::new("here/.."), 1));
}

#[test]
fn both_processors_are_looked_for() {
    let program = |processors: &[u32]| -> Vec<u8> {
        let count = processors.len() as u32;
        let parts = processors.iter().flat_map(|one| [*one, 0, 4096, 10, 14]);
        let numbers = [0xcafe_babe, count].into_iter().chain(parts);
        numbers.flat_map(u32::to_be_bytes).collect()
    };
    let [intel, apple] = PROCESSORS;
    assert!(has_both_processors(&program(&[intel, apple])));
    assert!(has_both_processors(&program(&[apple, intel])));
    for other in [vec![], vec![intel], vec![apple], vec![intel, intel]] {
        assert!(!has_both_processors(&program(&other)), "{other:?}");
    }
    assert!(!has_both_processors(b"\xcf\xfa\xed\xfe"));
    let whole = program(&[intel, apple]);
    assert!(!has_both_processors(whole.get(..20).unwrap()));
}
