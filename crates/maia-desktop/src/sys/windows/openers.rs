//! Which program opens folders and drives for one person, and giving that back as it was.
//!
//! Windows looks for it under the kind of what is opened. What this takes, and why no more:
//!
//! - `Directory` and `Drive`, which are folders on a disk and disks, and always have a path. The
//!   wider kind `Folder` has all that Explorer shows, the Control Panel and the Recycle Bin too.
//!   It is left alone, so those go on opening in Explorer.
//! - Their verb `open`, for programs ask for it by name, and that it is the one for a double click.
//!   The verb `explore` stays with Explorer.
//! - The verb by which the keys Win+E open a new window of Explorer.
//!
//! All of it is written for this person only. What was there before is kept beside it, in [`KEPT`],
//! in the form that it had: the uninstaller gives it back with a plain copy and needs no Maia
//! that runs. `packaging/windows/setup.nsi` does the same as [`Openers::give_back`] and has to be
//! changed with it.
//!
//! Every write leaves folders that open. Maia's verb is made whole under another name and gets its
//! own in one step, and only then is it the one for a double click; the way back is the other way
//! round. What is kept is complete before anything is changed.
//!
//! Windows has what is kept in one file and the kinds in another, and writes each when it likes. So
//! what the next step relies on is sent to the disk first, for the power may go at any time.
//!
//! Only one program at a time may do this. Whoever calls [`Openers::take`] or
//! [`Openers::give_back`] sees to that, and the uninstaller does.

use std::io;

/// Where the kinds of things are that programs open.
const KINDS: &str = r"Software\Classes";
/// What was there before, a key for each of [`PLACES`]. It is there only while Maia has them.
pub(crate) const KEPT: &str = r"Software\io.github.yappologistic.Maia";
/// What makes what is kept valid. It is written last.
const WHOLE: &str = "Whole";
/// How many of the keys above the verb were made for it, counted from the lowest.
const MADE: &str = "Made";
/// In it is what the key with the verbs had, as far as it was changed.
const BEFORE: &str = "Before";
/// What the program of Maia is called where it is installed.
pub(crate) const NAME: &str = "maia.exe";
/// What the new verb is called until it is whole, and the old one until it is gone.
const NEW: &str = "Maia.new";
const OLD: &str = "Maia.old";
/// A program of another kind that has precedence over the command. Empty, there is none.
const DELEGATE: &str = "DelegateExecute";
/// The verb for a double click while there is none here, as Windows itself has it: the one of
/// `Folder` is taken then, which is Explorer's. With the name of one that is missing it takes any
/// other that is there.
const NOTHING: &str = "none";

/// Something that Maia can open in place of another program.
#[derive(Debug)]
pub(crate) struct Place {
    /// What it is kept under.
    name: &'static str,
    /// The keys above the verb, in [`KINDS`].
    above: &'static str,
    verb: &'static str,
    /// Whether the verb is made the one for a double click.
    leads: bool,
    /// What follows the program in the command.
    arguments: &'static str,
}

/// All that is taken.
pub(crate) const PLACES: [Place; 3] = [
    Place {
        name: "Directory",
        above: r"Directory\shell",
        verb: "open",
        leads: true,
        arguments: " \"%1\"",
    },
    Place {
        name: "Drive",
        above: r"Drive\shell",
        verb: "open",
        leads: true,
        arguments: " \"%1\"",
    },
    Place {
        name: "Keys",
        above: r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell",
        verb: "opennewwindow",
        leads: false,
        arguments: "",
    },
];

/// Where all this is written. `""` is the value of a key that has no name.
pub(crate) trait Keys {
    /// Whether the key is there.
    fn has(&self, key: &str) -> io::Result<bool>;
    /// Whether it is there for everybody on the computer.
    fn has_everybody(&self, key: &str) -> io::Result<bool>;
    /// The text in a value that is there for everybody.
    fn text_everybody(&self, key: &str, name: &str) -> io::Result<Option<String>>;
    /// Whether there is a file at `path`.
    fn is_file(&self, path: &str) -> bool;
    /// The text in a value. `None` when it is not there or is no text.
    fn text(&self, key: &str, name: &str) -> io::Result<Option<String>>;
    /// The number in a value.
    fn number(&self, key: &str, name: &str) -> io::Result<Option<u32>>;
    /// Has a value hold a text, and makes the keys to it.
    fn set_text(&self, key: &str, name: &str, text: &str) -> io::Result<()>;
    /// The same with a number.
    fn set_number(&self, key: &str, name: &str, number: u32) -> io::Result<()>;
    /// Has the value without a name be as the one of `from`, of any kind, or not there.
    fn copy_value(&self, from: &str, to: &str) -> io::Result<()>;
    /// Takes a value away, if it is there.
    fn unset(&self, key: &str, name: &str) -> io::Result<()>;
    /// Copies all below a key.
    fn copy(&self, from: &str, to: &str) -> io::Result<()>;
    /// Gives a key in `folder` another name, in one step.
    fn rename(&self, folder: &str, from: &str, to: &str) -> io::Result<()>;
    /// Takes a key away with all below it, if it is there.
    fn remove(&self, key: &str) -> io::Result<()>;
    /// Takes a key away when nothing is in it; whether it is gone.
    fn remove_empty(&self, key: &str) -> io::Result<bool>;
    /// Has what was written be on the disk: this key and all others that the system has in the same
    /// file. What is in another file may be older then.
    fn flush(&self, key: &str) -> io::Result<()>;
}

/// Has Maia at `program` open folders, and undoes that.
#[derive(Debug)]
pub(crate) struct Openers<K> {
    keys: K,
    program: String,
}

impl<K: Keys> Openers<K> {
    /// For the program at the path `program`. To take anything, it has to be the one that the
    /// uninstaller knows.
    pub(crate) fn new(keys: K, program: &str) -> Self {
        Self {
            keys,
            program: program.to_owned(),
        }
    }

    fn command(&self, place: &Place) -> String {
        place.runs(&self.program)
    }

    /// Whether what stands at `place` is Maia's. Another program may have come after it. Where
    /// something was kept a Maia did that, so any program of its name is one, wherever it is.
    fn is_ours(&self, place: &Place) -> io::Result<bool> {
        let key = place.command();
        let delegate = self.keys.text(&key, DELEGATE)?;
        let command = self.keys.text(&key, "")?;
        let Some(command) = command.filter(|_| delegate.is_none_or(|it| it.is_empty())) else {
            return Ok(false);
        };
        if command.eq_ignore_ascii_case(&self.command(place)) {
            return Ok(true);
        }
        let is_a_maia = program_of(&command).is_some_and(|program| {
            let name = program.rsplit('\\').next().unwrap_or_default();
            name.eq_ignore_ascii_case(NAME) && command == place.runs(program)
        });
        Ok(is_a_maia && self.is_kept(place)?)
    }

    /// Whether anything opens in Maia.
    pub(crate) fn is_on(&self) -> io::Result<bool> {
        for place in &PLACES {
            if self.is_ours(place)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Has all of it open in Maia. When a part of it cannot be, nothing is.
    pub(crate) fn take(&self) -> io::Result<()> {
        let took = PLACES.iter().try_for_each(|place| self.take_one(place));
        if took.is_err() {
            // The first error is the one to tell of.
            let _ = self.give_back();
        }
        took
    }

    /// Gives back all that is Maia's still. What another program took since is left as it is.
    pub(crate) fn give_back(&self) -> io::Result<()> {
        // One that fails is no reason to keep the others.
        let gave = PLACES.each_ref().map(|place| self.give_one_back(place));
        gave.into_iter().collect::<io::Result<()>>()?;
        self.keys.remove_empty(KEPT)?;
        Ok(())
    }

    fn take_one(&self, place: &Place) -> io::Result<()> {
        self.settle(place)?;
        // Once more over itself, what was there before is what is kept already.
        if !(self.is_ours(place)? && self.is_kept(place)?) {
            self.give_one_back(place)?;
            self.keep(place)?;
        }
        let new = format!(r"{}\{NEW}\command", place.shell());
        self.keys.set_text(&new, DELEGATE, "")?;
        self.keys.set_text(&new, "", &self.command(place))?;
        if place.leads && self.keys.has(&place.verb())? {
            self.keys.set_text(&place.shell(), "", NOTHING)?;
        }
        self.swap(place)?;
        if place.leads {
            self.keys.set_text(&place.shell(), "", place.verb)?;
        }
        Ok(())
    }

    fn give_one_back(&self, place: &Place) -> io::Result<()> {
        self.settle(place)?;
        let (is_ours, is_kept) = (self.is_ours(place)?, self.is_kept(place)?);
        if !is_ours && !is_kept {
            return self.keys.remove(&place.kept());
        }
        let shell = place.shell();
        let leads = place.leads && self.leads_for_us(place, is_ours)?;
        // Without one there Maia was on its way, or somebody took its verb away by hand.
        if is_ours || !self.keys.has(&place.verb())? {
            if leads {
                self.keys.set_text(&shell, "", NOTHING)?;
            }
            let before = format!(r"{}\{}", place.before(), place.verb);
            let command = self.keys.text(&format!(r"{before}\command"), "")?;
            if self.keys.has(&before)? && self.still_runs(command.as_deref()) {
                self.keys.copy(&before, &format!(r"{shell}\{NEW}"))?;
            }
            self.swap(place)?;
        }
        if leads {
            if self.still_leads(place)? {
                self.keys.copy_value(&place.before(), &shell)?;
            } else {
                self.keys.unset(&shell, "")?;
            }
        }
        // Without what was kept nobody knows who made them, and an empty key means nothing.
        let made = self.keys.number(&place.kept(), MADE)?;
        let made = made.map_or(usize::MAX, |made| made as usize);
        for key in place.keys_above().take(made) {
            if !self.keys.remove_empty(&key)? {
                break;
            }
        }
        self.keys.flush(KINDS)?;
        self.keys.remove(&place.kept())
    }

    /// Whether the program of a command is there still. One that was removed since would open
    /// nothing, where Explorer does.
    fn still_runs(&self, command: Option<&str>) -> bool {
        let program = command.and_then(program_of);
        program.is_none_or(|program| self.keys.is_file(program))
    }

    /// Whether what was named for a double click is there and runs still. That may be a list of
    /// verbs, and Windows takes the first of them that it finds.
    fn still_leads(&self, place: &Place) -> io::Result<bool> {
        let led = self.keys.text(&place.before(), "")?;
        let Some(led) = led.filter(|led| !led.is_empty() && led != NOTHING) else {
            return Ok(true);
        };
        // All of it first, for a name may have a space in it.
        let verbs = [led.as_str()].into_iter().chain(led.split([',', ' ']));
        for verb in verbs.filter(|verb| !verb.is_empty()) {
            let verb = format!(r"{}\{verb}", place.shell());
            if self.keys.has(&verb)? || self.keys.has_everybody(&verb)? {
                let command = format!(r"{verb}\command");
                let command = match self.keys.text(&command, "")? {
                    None => self.keys.text_everybody(&command, "")?,
                    own => own,
                };
                return Ok(self.still_runs(command.as_deref()));
            }
        }
        Ok(false)
    }

    /// Whether it was Maia that said what a double click does. When somebody else's verb is there
    /// and leads, it is theirs to say.
    fn leads_for_us(&self, place: &Place, is_ours: bool) -> io::Result<bool> {
        let leads = self.keys.text(&place.shell(), "")?;
        Ok(match leads.as_deref() {
            Some(NOTHING) => true,
            Some(verb) if verb == place.verb => is_ours || !self.keys.has(&place.verb())?,
            _ => false,
        })
    }

    /// Takes away what an interrupted change left. Of what was there before a copy is kept.
    fn settle(&self, place: &Place) -> io::Result<()> {
        let shell = place.shell();
        self.keys.remove(&format!(r"{shell}\{OLD}"))?;
        self.keys.remove(&format!(r"{shell}\{NEW}"))
    }

    /// Puts the verb that was made as [`NEW`] in the place of the one there, or nothing when none
    /// was made.
    fn swap(&self, place: &Place) -> io::Result<()> {
        let shell = place.shell();
        if self.keys.has(&place.verb())? {
            self.keys.rename(&shell, place.verb, OLD)?;
        }
        if self.keys.has(&format!(r"{shell}\{NEW}"))? {
            self.keys.rename(&shell, NEW, place.verb)?;
        }
        self.keys.remove(&format!(r"{shell}\{OLD}"))
    }

    fn is_kept(&self, place: &Place) -> io::Result<bool> {
        Ok(self.keys.number(&place.kept(), WHOLE)? == Some(1))
    }

    /// Keeps what is at `place`, which is not Maia's.
    fn keep(&self, place: &Place) -> io::Result<()> {
        let (kept, before) = (place.kept(), place.before());
        let mut made = 0;
        for key in place.keys_above() {
            made += u32::from(!self.keys.has(&key)?);
        }
        self.keys.set_number(&kept, MADE, made)?;
        // It was not Maia's a moment ago. Kept as what was there before, it could never be undone.
        if self.is_ours(place)? {
            return Err(io::Error::other("another Maia turned it on meanwhile"));
        }
        if self.keys.has(&place.verb())? {
            let to = format!(r"{before}\{}", place.verb);
            self.keys.copy(&place.verb(), &to)?;
        }
        if place.leads {
            self.keys.copy_value(&place.shell(), &before)?;
        }
        self.keys.set_number(&kept, WHOLE, 1)?;
        self.keys.flush(&kept)
    }
}

/// The program that `command` starts, when that can be said for sure: a whole path in quotes.
fn program_of(command: &str) -> Option<&str> {
    let (program, _) = command.strip_prefix('"')?.split_once('"')?;
    let is_whole = program.get(1..3) == Some(r":\") && !program.contains('%');
    is_whole.then_some(program)
}

impl Place {
    /// The key with the verbs.
    fn shell(&self) -> String {
        format!(r"{KINDS}\{}", self.above)
    }

    fn verb(&self) -> String {
        format!(r"{}\{}", self.shell(), self.verb)
    }

    fn command(&self) -> String {
        format!(r"{}\command", self.verb())
    }

    /// The command that has `program` open it.
    fn runs(&self, program: &str) -> String {
        format!("\"{program}\"{}", self.arguments)
    }

    fn kept(&self) -> String {
        format!(r"{KEPT}\{}", self.name)
    }

    fn before(&self) -> String {
        format!(r"{}\{BEFORE}", self.kept())
    }

    /// The keys above the verb that may have been made for it, the lowest first.
    fn keys_above(&self) -> impl Iterator<Item = String> {
        let ends = self.above.match_indices('\\').map(|(at, _)| at);
        let ends = [self.above.len()].into_iter().chain(ends.rev());
        ends.filter_map(|end| Some(format!(r"{KINDS}\{}", self.above.get(..end)?)))
    }
}

#[cfg(test)]
#[path = "openers/tests.rs"]
mod tests;
