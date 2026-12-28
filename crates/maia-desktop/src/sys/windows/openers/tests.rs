//! On keys that a test holds in its hand, on every system, and on real ones where there are some.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use super::*;

const MAIA: &str = r"C:\Users\ann\AppData\Local\Programs\Maia\maia.exe";

/// What a value holds. Maia writes texts and numbers, others anything.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Held {
    Text(String),
    Number(u32),
    Other(&'static str),
}

/// Every key by its path with the values in it. The path of a key is there for those above it.
type All = BTreeMap<String, BTreeMap<String, Held>>;

/// Keys that can be cut off: after so many changes nothing is changed any more, as when the
/// program is killed.
#[derive(Debug, Default)]
struct Hand {
    all: RefCell<All>,
    /// What of them is on the disk.
    on_disk: RefCell<All>,
    /// Verbs that are there for everybody, each with its command.
    everybodys: Vec<(String, String)>,
    /// Programs that are no longer there.
    gone: Vec<&'static str>,
    /// After so many changes another Maia turns it on, all at once.
    other: Cell<Option<usize>>,
    /// Whether nothing gets to the disk.
    is_full: Cell<bool>,
    left: Cell<Option<usize>>,
}

fn below<'a>(path: &'a str, key: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(key)?;
    (rest.is_empty() || rest.starts_with('\\')).then_some(rest)
}

impl Hand {
    fn change<T>(&self, change: impl FnOnce(&mut All) -> T) -> io::Result<T> {
        if let Some(left) = self.left.get() {
            let left = left.checked_sub(1).ok_or(io::ErrorKind::Interrupted)?;
            self.left.set(Some(left));
        }
        match self.other.take() {
            Some(0) => Openers::new(self, MAIA).take()?,
            other => self.other.set(other.map(|other| other - 1)),
        }
        Ok(change(&mut self.all.borrow_mut()))
    }

    fn put(&self, key: &str, name: &str, held: Held) {
        let mut all = self.all.borrow_mut();
        let ends = key.match_indices('\\').map(|(at, _)| at);
        for end in ends.chain([key.len()]) {
            all.entry(key.get(..end).unwrap().to_owned()).or_default();
        }
        all.get_mut(key).unwrap().insert(name.to_owned(), held);
    }

    /// These keys, all of them on the disk.
    fn of(all: &All) -> Self {
        Self {
            all: RefCell::new(all.clone()),
            on_disk: RefCell::new(all.clone()),
            ..Self::default()
        }
    }

    /// What is left when the power goes while the file with `key` is as it is on the disk, and the
    /// other one was written since. Windows has the kinds of things in a file of their own.
    fn without_power(&self, key: &str) -> All {
        let is_lost = |path: &str| below(path, KINDS).is_some() == below(key, KINDS).is_some();
        let (all, on_disk) = (self.all.borrow(), self.on_disk.borrow());
        let kept = all.iter().filter(|(path, _)| !is_lost(path));
        let lost = on_disk.iter().filter(|(path, _)| is_lost(path));
        let both = kept.chain(lost);
        both.map(|(path, values)| (path.clone(), values.clone()))
            .collect()
    }

    fn held(&self, key: &str, name: &str) -> Option<Held> {
        self.all.borrow().get(key)?.get(name).cloned()
    }
}

impl Keys for &Hand {
    fn has(&self, key: &str) -> io::Result<bool> {
        Ok(self.all.borrow().contains_key(key))
    }

    fn has_everybody(&self, key: &str) -> io::Result<bool> {
        Ok(self.everybodys.iter().any(|(verb, _)| verb == key))
    }

    fn text_everybody(&self, key: &str, name: &str) -> io::Result<Option<String>> {
        assert_eq!(name, "");
        let verb = key.strip_suffix(r"\command").unwrap();
        let mut verbs = self.everybodys.iter();
        Ok(verbs.find(|it| it.0 == verb).map(|it| it.1.clone()))
    }

    fn is_file(&self, path: &str) -> bool {
        !self.gone.contains(&path)
    }

    fn text(&self, key: &str, name: &str) -> io::Result<Option<String>> {
        Ok(match self.held(key, name) {
            Some(Held::Text(text)) => Some(text),
            _ => None,
        })
    }

    fn number(&self, key: &str, name: &str) -> io::Result<Option<u32>> {
        Ok(match self.held(key, name) {
            Some(Held::Number(number)) => Some(number),
            _ => None,
        })
    }

    fn set_text(&self, key: &str, name: &str, text: &str) -> io::Result<()> {
        self.change(|_| ())?;
        self.put(key, name, Held::Text(text.into()));
        Ok(())
    }

    fn set_number(&self, key: &str, name: &str, number: u32) -> io::Result<()> {
        self.change(|_| ())?;
        self.put(key, name, Held::Number(number));
        Ok(())
    }

    fn unset(&self, key: &str, name: &str) -> io::Result<()> {
        self.change(|all| all.get_mut(key).map(|values| values.remove(name)))?;
        Ok(())
    }

    fn copy_value(&self, from: &str, to: &str) -> io::Result<()> {
        self.change(|_| ())?;
        if let Some(held) = self.held(from, "") {
            self.put(to, "", held);
        } else if let Some(values) = self.all.borrow_mut().get_mut(to) {
            values.remove("");
        }
        Ok(())
    }

    fn copy(&self, from: &str, to: &str) -> io::Result<()> {
        // It is copied value by value, and may end after any.
        let all = self.all.borrow().clone();
        for (path, values) in &all {
            let Some(rest) = below(path, from) else {
                continue;
            };
            for (name, held) in values {
                self.change(|_| ())?;
                self.put(&format!("{to}{rest}"), name, held.clone());
            }
        }
        Ok(())
    }

    fn rename(&self, folder: &str, from: &str, to: &str) -> io::Result<()> {
        let (from, to) = (format!(r"{folder}\{from}"), format!(r"{folder}\{to}"));
        if self.has(&to)? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        self.change(|all| {
            *all = std::mem::take(all)
                .into_iter()
                .map(|(path, values)| match below(&path, &from) {
                    Some(rest) => (format!("{to}{rest}"), values),
                    None => (path, values),
                })
                .collect();
        })
    }

    fn remove(&self, key: &str) -> io::Result<()> {
        // The lowest goes first, and it may end after any.
        let paths: Vec<String> = self.all.borrow().keys().rev().cloned().collect();
        for path in paths.iter().filter(|path| below(path, key).is_some()) {
            self.change(|all| all.remove(path))?;
        }
        Ok(())
    }

    fn flush(&self, key: &str) -> io::Result<()> {
        if self.is_full.get() {
            return Err(io::ErrorKind::StorageFull.into());
        }
        // Killed, a program does nothing any more.
        if self.left.get() != Some(0) {
            let other = if below(key, KINDS).is_some() {
                KEPT
            } else {
                KINDS
            };
            // The other file stays as it was there.
            let now = self.without_power(other);
            *self.on_disk.borrow_mut() = now;
        }
        Ok(())
    }

    fn remove_empty(&self, key: &str) -> io::Result<bool> {
        let all = self.all.borrow().clone();
        let is_empty = all.get(key).is_none_or(BTreeMap::is_empty)
            && all.keys().filter(|path| below(path, key).is_some()).count() <= 1;
        if is_empty && all.contains_key(key) {
            self.change(|all| all.remove(key))?;
        }
        Ok(is_empty)
    }
}

fn text(text: &str) -> Held {
    Held::Text(text.into())
}

fn key(rest: &str) -> String {
    format!(r"{KINDS}\{rest}")
}

/// What a computer may have there before: nothing, a verb of another program beside, a file
/// manager with a verb of its own name, one that has the same verb as Maia, and one that names a
/// list of verbs of which not all are there.
fn befores() -> Vec<Hand> {
    let bare = Hand::default();
    bare.put(r"Software\Classes\.txt", "", text("txtfile"));
    let beside = Hand::default();
    beside.put(&key(r"Directory\shell\Code\command"), "", text("code.exe"));
    beside.put(&key(r"Drive\shell"), "", text(""));
    let named = Hand::default();
    for kind in ["Directory", "Drive"] {
        named.put(&key(&format!(r"{kind}\shell")), "", text("theirs"));
        let command = key(&format!(r"{kind}\shell\theirs\command"));
        named.put(&command, "", text("theirs.exe"));
    }
    let same = Hand::default();
    same.put(
        &key(r"Directory\shell"),
        "",
        Held::Other("open, to be expanded"),
    );
    same.put(
        &key(r"Directory\shell\open"),
        "Icon",
        Held::Other("numbers"),
    );
    same.put(
        &key(r"Directory\shell\open\command"),
        "",
        text("theirs.exe"),
    );
    let delegate = r"Directory\shell\open\command";
    same.put(&key(delegate), DELEGATE, text("{their own}"));
    same.put(&key(r"Directory\shell\open\ddeexec"), "", text("[]"));
    same.put(&key(r"Drive\shell"), "", text("open"));
    same.put(&key(r"Drive\shell\open\command"), "", text("theirs.exe"));
    let keys = PLACES[2].command();
    same.put(&keys, "", text("theirs.exe"));
    same.put(&keys, DELEGATE, text(""));
    // Maia does not say which verb leads there, so what somebody else said stays.
    same.put(&PLACES[2].shell(), "", text("opennewwindow"));
    let listed = Hand::default();
    listed.put(&key(r"Directory\shell"), "", text("theirs,open"));
    listed.put(&key(r"Drive\shell"), "", text("missing theirs"));
    for verb in [r"Directory\shell\theirs", r"Drive\shell\theirs"] {
        let command = key(&format!(r"{verb}\command"));
        listed.put(&command, "", text("theirs.exe"));
    }
    listed.put(&PLACES[2].shell(), "", text(NOTHING));
    vec![bare, beside, named, same, listed]
}

/// What a double click on `place` runs, or what the verb runs when a program asks for it by name.
/// "Explorer" is what Windows takes when nothing is there.
fn runs(hand: &Hand, place: &Place, by_name: bool) -> String {
    let shell = place.shell();
    let verbs = match hand.held(&shell, "") {
        _ if by_name || !place.leads => place.verb.to_owned(),
        Some(Held::Text(leads)) => leads,
        Some(Held::Other(leads)) => leads.to_owned(),
        _ => String::new(),
    };
    // Windows takes the first of them that is there.
    let mut found = verbs.split([',', ' ']).map(|it| format!(r"{shell}\{it}"));
    let found = found.find(|verb| !verb.ends_with('\\') && hand.all.borrow().contains_key(verb));
    let Some(verb) = found else {
        let is_known = by_name || !place.leads || ["", NOTHING].contains(&verbs.as_str());
        assert!(is_known, "Windows takes any verb when {verbs} is missing");
        return "Explorer".into();
    };
    let command = format!(r"{verb}\command");
    match hand.held(&command, DELEGATE) {
        Some(Held::Text(delegate)) if !delegate.is_empty() => return delegate,
        _ => {}
    }
    match hand.held(&command, "") {
        Some(Held::Text(command)) => command,
        other => panic!("{verb} runs {other:?}"),
    }
}

#[test]
fn folders_and_drives_and_the_keys_open_in_maia() {
    for hand in befores() {
        let openers = Openers::new(&hand, MAIA);
        assert!(!openers.is_on().unwrap());
        openers.take().unwrap();
        assert!(openers.is_on().unwrap());
        for by_name in [false, true] {
            let runs = PLACES.each_ref().map(|it| runs(&hand, it, by_name));
            let folder = format!("\"{MAIA}\" \"%1\"");
            assert_eq!(runs, [folder.clone(), folder, format!("\"{MAIA}\"")]);
        }
    }
}

#[test]
fn only_what_has_a_path_is_taken() {
    let hand = Hand::default();
    Openers::new(&hand, MAIA).take().unwrap();
    let folder = key("Folder");
    let all = hand.all.borrow();
    assert!(all.keys().all(|path| below(path, &folder).is_none()));
    assert!(all.keys().all(|path| !path.contains("explore")));
}

#[test]
fn everything_is_as_it_was_after_it_was_given_back() {
    for hand in befores() {
        let before = hand.all.borrow().clone();
        let openers = Openers::new(&hand, MAIA);
        openers.give_back().unwrap();
        assert_eq!(*hand.all.borrow(), before, "nothing was Maia's");
        openers.take().unwrap();
        // Twice, which must not take Maia for what was there before.
        openers.take().unwrap();
        openers.give_back().unwrap();
        assert_eq!(*hand.all.borrow(), before);
        assert!(!openers.is_on().unwrap());
    }
}

/// Fails when a folder, a drive or the keys run nothing or what nobody put there.
fn all_open(hand: &Hand, label: &str) {
    for place in &PLACES {
        for by_name in [false, true] {
            let runs = runs(hand, place, by_name);
            let known = ["Explorer", "theirs.exe", "{their own}"];
            let known = known.contains(&runs.as_str()) || runs.contains(MAIA);
            assert!(known, "{label}: {runs}");
        }
    }
}

#[test]
fn wherever_the_power_goes_folders_open_and_all_can_be_given_back() {
    for (at, before) in befores().iter().enumerate() {
        let before = before.all.borrow().clone();
        let taken = Hand::of(&before);
        Openers::new(&taken, MAIA).take().unwrap();
        let taken = taken.all.borrow().clone();
        for (takes, start) in [(true, &before), (false, &taken)] {
            for steps in 0.. {
                let hand = Hand::of(start);
                hand.left.set(Some(steps));
                let openers = Openers::new(&hand, MAIA);
                let done = if takes {
                    openers.take()
                } else {
                    openers.give_back()
                };
                for lost in [KINDS, KEPT] {
                    let label = format!("computer {at}, takes: {takes}, {steps} steps, {lost}");
                    let left = Hand::of(&hand.without_power(lost));
                    all_open(&left, &label);
                    Openers::new(&left, MAIA).give_back().unwrap();
                    assert_eq!(*left.all.borrow(), before, "{label}");
                }
                if done.is_ok() {
                    break;
                }
            }
        }
    }
}

#[test]
fn what_does_not_get_to_the_disk_is_not_relied_on() {
    for hand in befores() {
        let before = hand.all.borrow().clone();
        let openers = Openers::new(&hand, MAIA);
        hand.is_full.set(true);
        assert!(openers.take().is_err());
        assert!(!openers.is_on().unwrap(), "what was there is not safe yet");
        let kinds = |all: &All| -> All {
            let kinds = all.iter().filter(|it| below(it.0, KINDS).is_some());
            kinds
                .map(|(key, held)| (key.clone(), held.clone()))
                .collect()
        };
        assert_eq!(kinds(&hand.all.borrow()), kinds(&before));

        hand.is_full.set(false);
        openers.take().unwrap();
        hand.is_full.set(true);
        assert!(openers.give_back().is_err());
        // Windows may still have Maia there after the power went, so what was kept has to be too.
        assert!(PLACES.iter().all(|place| openers.is_kept(place).unwrap()));
        hand.is_full.set(false);
        openers.give_back().unwrap();
        assert_eq!(*hand.all.borrow(), before);
    }
}

#[test]
fn wherever_it_is_cut_off_folders_open_and_all_can_be_given_back() {
    for (at, whole) in befores().into_iter().enumerate() {
        let before = whole.all.borrow().clone();
        for takes in [true, false] {
            for steps in 0.. {
                let hand = Hand::default();
                hand.all.borrow_mut().clone_from(&before);
                let openers = Openers::new(&hand, MAIA);
                if !takes {
                    openers.take().unwrap();
                }
                hand.left.set(Some(steps));
                let done = if takes {
                    openers.take()
                } else {
                    openers.give_back()
                };
                hand.left.set(None);
                let label = format!("computer {at}, takes: {takes}, {steps} steps");
                all_open(&hand, &label);
                // Whoever goes on from there comes to the same end.
                let copy = Hand::default();
                copy.all.borrow_mut().clone_from(&hand.all.borrow());
                openers.give_back().unwrap();
                assert_eq!(*hand.all.borrow(), before, "{label}");
                let openers = Openers::new(&copy, MAIA);
                openers.take().unwrap();
                openers.give_back().unwrap();
                assert_eq!(*copy.all.borrow(), before, "{label}, taken again");
                if done.is_ok() {
                    assert!(steps > 10, "it was cut off at all");
                    break;
                }
            }
        }
    }
}

#[test]
fn what_another_program_took_since_is_left_alone() {
    for hand in befores() {
        let openers = Openers::new(&hand, MAIA);
        openers.take().unwrap();
        // One takes the same verb, one makes a verb of its own the one for a double click.
        let theirs = key(r"Directory\shell\open\command");
        hand.put(&theirs, "", text("later.exe"));
        hand.put(&key(r"Drive\shell"), "", text("later"));
        let later = key(r"Drive\shell\later\command");
        hand.put(&later, "", text("later.exe"));
        assert!(openers.is_on().unwrap(), "the keys are Maia's still");
        openers.give_back().unwrap();
        assert!(!openers.is_on().unwrap());
        for place in &PLACES[..2] {
            assert_eq!(runs(&hand, place, false), "later.exe");
        }
        assert_ne!(runs(&hand, &PLACES[1], true), "later.exe");
        assert!(!hand.all.borrow().contains_key(KEPT));
        // Taken again, it is that one which comes back.
        let now = hand.all.borrow().clone();
        openers.take().unwrap();
        assert!(runs(&hand, &PLACES[0], false).contains(MAIA));
        openers.give_back().unwrap();
        assert_eq!(*hand.all.borrow(), now);
    }
}

#[test]
fn a_program_that_was_removed_meanwhile_does_not_come_back() {
    const GONE: &str = r"C:\Files\files.exe";
    let hand = Hand {
        gone: vec![GONE],
        ..Hand::default()
    };
    hand.put(&key(r"Directory\shell"), "", text("theirs"));
    let theirs = format!("\"{GONE}\" \"%1\"");
    let verbs = [r"Directory\shell\theirs", r"Drive\shell\open"].map(key);
    for verb in &verbs {
        hand.put(&format!(r"{verb}\command"), "", text(&theirs));
    }
    hand.put(&key(r"Drive\shell"), "", text("open"));
    let openers = Openers::new(&hand, MAIA);
    openers.take().unwrap();
    // Its uninstaller takes away what it still has.
    (&hand).remove(&verbs[0]).unwrap();
    openers.give_back().unwrap();
    for place in &PLACES {
        for by_name in [false, true] {
            assert_eq!(runs(&hand, place, by_name), "Explorer");
        }
    }
    // One of which nobody can say where it is comes back.
    assert_eq!(program_of(&theirs), Some(GONE));
    for unsure in [
        "files.exe %1",
        r#""%ProgramFiles%\files.exe" "%1""#,
        "\"files.exe\"",
        "\"",
    ] {
        assert_eq!(program_of(unsure), None, "{unsure}");
    }
}

#[test]
fn a_double_click_never_runs_a_program_that_is_gone() {
    const GONE: &str = r"C:\Files\files.exe";
    let theirs = format!("\"{GONE}\" \"%1\"");
    let (shell, verb) = (key(r"Directory\shell"), key(r"Directory\shell\theirs"));
    // The name of the verb, whether everybody has it, and whether its program is gone.
    for led in ["theirs", "theirs,other", "missing theirs other"] {
        for is_everybodys in [false, true] {
            for is_gone in [false, true] {
                let mut hand = Hand::default();
                hand.put(&shell, "", text(led));
                hand.put(
                    &key(r"Directory\shell\other\command"),
                    "",
                    text("other.exe"),
                );
                if is_everybodys {
                    hand.everybodys = vec![(verb.clone(), theirs.clone())];
                } else {
                    hand.put(&format!(r"{verb}\command"), "", text(&theirs));
                }
                hand.gone = if is_gone { vec![GONE] } else { vec![] };
                let openers = Openers::new(&hand, MAIA);
                openers.take().unwrap();
                openers.give_back().unwrap();
                // Its verb is not Maia's to take away, so it must not be named any more.
                let leads = (!is_gone).then(|| text(led));
                let label = format!("{led}, everybody: {is_everybodys}, gone: {is_gone}");
                assert_eq!(hand.held(&shell, ""), leads, "{label}");
            }
        }
    }
}

#[test]
fn a_verb_with_a_space_in_its_name_is_given_back() {
    let hand = Hand::default();
    let shell = key(r"Directory\shell");
    hand.put(&shell, "", text("Open in Files"));
    let command = key(r"Directory\shell\Open in Files\command");
    hand.put(&command, "", text("theirs.exe"));
    let before = hand.all.borrow().clone();
    let openers = Openers::new(&hand, MAIA);
    openers.take().unwrap();
    openers.give_back().unwrap();
    assert_eq!(*hand.all.borrow(), before);
}

#[test]
fn any_maia_can_say_that_it_is_on_and_give_everything_back() {
    let other = r"D:\Downloads\maia.exe";
    for hand in befores() {
        let before = hand.all.borrow().clone();
        Openers::new(&hand, MAIA).take().unwrap();
        let openers = Openers::new(&hand, other);
        assert!(openers.is_on().unwrap());
        openers.give_back().unwrap();
        assert!(!openers.is_on().unwrap());
        assert_eq!(*hand.all.borrow(), before);
    }
    // Where nothing was kept, no Maia did it, and another program may have the same name.
    let hand = Hand::default();
    let command = PLACES[0].command();
    hand.put(&command, "", text(&format!("\"{MAIA}\" \"%1\"")));
    let before = hand.all.borrow().clone();
    let openers = Openers::new(&hand, other);
    assert!(!openers.is_on().unwrap());
    openers.give_back().unwrap();
    assert_eq!(*hand.all.borrow(), before);
}

#[test]
fn two_at_once_never_keep_maia_as_what_was_there_before() {
    for start in befores() {
        for steps in 0.. {
            let hand = Hand::of(&start.all.borrow());
            hand.other.set(Some(steps));
            let openers = Openers::new(&hand, MAIA);
            // One of them may fail, and the other then has to turn it on again.
            let _ = openers.take();
            for place in &PLACES {
                let kept = format!(r"{}\{}\command", place.before(), place.verb);
                let kept = hand.held(&kept, "");
                assert_ne!(kept, Some(text(&openers.command(place))), "{steps}");
            }
            if hand.other.get().is_some() {
                break;
            }
        }
    }
}

#[test]
fn what_is_maias_is_given_back_when_what_was_kept_is_lost() {
    let hand = Hand::default();
    let openers = Openers::new(&hand, MAIA);
    openers.take().unwrap();
    (&hand).remove(KEPT).unwrap();
    openers.take().unwrap();
    openers.give_back().unwrap();
    openers.take().unwrap();
    (&hand).remove(KEPT).unwrap();
    openers.give_back().unwrap();
    let left = hand.all.borrow().clone();
    assert!(
        left.keys().all(|path| below(KINDS, path).is_some()),
        "{left:?}"
    );
}
