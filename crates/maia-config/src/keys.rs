//! Keys and what they are bound to, as written in the settings: `Ctrl+Shift+P`, `Alt+Left`,
//! `Mouse4`, or several after each other: `Ctrl+K, Ctrl+T`.

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use crate::commands::Command;
pub use crate::sys::CONTROL_APART;

/// A key by what it types or is called, whatever the layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// One that types a character: in lower case, without Shift.
    Letter(char),
    /// One that does something else.
    Named(&'static str),
    /// F1 to F24.
    Function(u8),
}

/// The keys with a name, and other names they were or are written by.
const NAMED: [(&str, &[&str]); 16] = [
    ("Left", &["ArrowLeft"]),
    ("Right", &["ArrowRight"]),
    ("Up", &["ArrowUp"]),
    ("Down", &["ArrowDown"]),
    ("Enter", &["Return"]),
    ("Escape", &["Esc"]),
    ("Tab", &[]),
    ("Backspace", &[]),
    ("Delete", &["Del"]),
    ("Insert", &["Ins"]),
    ("Home", &[]),
    ("End", &[]),
    ("PageUp", &["PgUp"]),
    ("PageDown", &["PgDn"]),
    ("Space", &[]),
    ("Menu", &["ContextMenu"]),
];

/// Characters that have a name in the settings, since a `+` or a `,` parts what is written there.
const SIGNS: [(&str, char); 15] = [
    ("Backtick", '`'),
    ("Equals", '='),
    ("Plus", '+'),
    ("Minus", '-'),
    ("Comma", ','),
    ("Period", '.'),
    ("Slash", '/'),
    ("Quote", '\''),
    ("Semicolon", ';'),
    ("Colon", ':'),
    ("Backslash", '\\'),
    ("Pipe", '|'),
    ("OpenBracket", '['),
    ("CloseBracket", ']'),
    ("Questionmark", '?'),
];

impl Key {
    /// The key written as `name`.
    pub fn parse(name: &str) -> Option<Self> {
        let mut letters = name.chars();
        if let (Some(letter), None) = (letters.next(), letters.next()) {
            return Some(Self::Letter(letter.to_lowercase().next()?));
        }
        if let Some((_, sign)) = SIGNS.iter().find(|(known, _)| *known == name) {
            return Some(Self::Letter(*sign));
        }
        if let Some(number) = name
            .strip_prefix('F')
            .and_then(|number| number.parse().ok())
        {
            return (1..=24).contains(&number).then_some(Self::Function(number));
        }
        let known = NAMED
            .iter()
            .find(|(known, others)| *known == name || others.contains(&name));
        known.map(|(known, _)| Self::Named(known))
    }

    /// Whether it types something when pressed by itself.
    pub fn types(self) -> bool {
        matches!(self, Self::Letter(_) | Self::Named("Space"))
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Letter(letter) => write!(f, "{}", letter.to_uppercase()),
            Self::Named(name) => f.write_str(name),
            Self::Function(number) => write!(f, "F{number}"),
        }
    }
}

/// What is pressed: a key, or one of the mouse's further buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Input {
    /// A key.
    Key(Key),
    /// 3 for the wheel, 4 and 5 for the ones at the side.
    Mouse(u8),
}

/// A key pressed while others are held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    /// The key that commands are given with is held: Command on macOS, Ctrl elsewhere. It is
    /// written `Ctrl` everywhere, so that the same settings do for each system.
    pub ctrl: bool,
    /// Control is held where it is not that key, on macOS.
    pub control: bool,
    /// Alt is held.
    pub alt: bool,
    /// Shift is held.
    pub shift: bool,
    /// What is pressed.
    pub input: Input,
}

/// Chords pressed one after the other.
pub type Binding = Vec<Chord>;

impl Chord {
    /// `input` by itself.
    pub fn bare(input: Input) -> Self {
        Self {
            ctrl: false,
            control: false,
            alt: false,
            shift: false,
            input,
        }
    }

    /// Whether a field needs it itself: to type, to move in the text, to change it, to be done
    /// or to give up. Everything else is a command there too.
    pub fn edits(self) -> bool {
        const MOVES: [&str; 6] = ["Left", "Right", "Home", "End", "Backspace", "Delete"];
        const PLAIN: [&str; 6] = ["Up", "Down", "Enter", "Escape", "Tab", "Insert"];
        let Input::Key(key) = self.input else {
            return false;
        };
        let commands = self.ctrl || self.control;
        match key {
            // In a field Control goes to the ends of the line, or cuts what is behind.
            Key::Letter(letter) if self.control => letter.is_alphabetic() && !self.shift,
            Key::Letter(letter) if self.ctrl => {
                let same = matches!(letter, 'a' | 'c' | 'v' | 'x' | 'y') && !self.shift;
                !self.alt && (same || letter == 'z')
            }
            // Option goes from word to word.
            Key::Named(name) if MOVES.contains(&name) => CONTROL_APART || !self.alt,
            Key::Named(name) if PLAIN.contains(&name) => !self.alt && !commands,
            // Option types signs of its own.
            key => key.types() && !commands && (CONTROL_APART || !self.alt),
        }
    }

    /// The chord written as `text`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        // The key itself may be a plus: "Ctrl++".
        let (held, last) = match text.strip_suffix("++") {
            Some(held) => (held, "+"),
            None => text
                .rsplit_once('+')
                .filter(|(_, last)| !last.is_empty())
                .unwrap_or(("", text)),
        };
        let input = match last.trim() {
            "MouseMiddle" | "Mouse3" => Input::Mouse(3),
            "Mouse4" => Input::Mouse(4),
            "Mouse5" => Input::Mouse(5),
            key => Input::Key(Key::parse(key)?),
        };
        let mut chord = Self::bare(input);
        for held in held
            .split('+')
            .map(str::trim)
            .filter(|held| !held.is_empty())
        {
            match held {
                "Control" if CONTROL_APART => chord.control = true,
                "Ctrl" | "Control" | "Cmd" => chord.ctrl = true,
                "Shift" => chord.shift = true,
                "Alt" => chord.alt = true,
                _ => return None,
            }
        }
        Some(chord)
    }

    /// Its parts, as keycaps show them.
    pub fn parts(self) -> Vec<String> {
        let held = [
            (self.control, "Control"),
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
        ];
        let held = held
            .into_iter()
            .filter(|(on, _)| *on)
            .map(|(_, name)| name.to_owned());
        held.chain([match self.input {
            Input::Key(key) => key.to_string(),
            Input::Mouse(3) => "MouseMiddle".into(),
            Input::Mouse(button) => format!("Mouse{button}"),
        }])
        .collect()
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.parts().join("+"))
    }
}

/// `binding` as it is written.
pub fn write(binding: &[Chord]) -> String {
    binding
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The binding written as `text`.
pub fn parse(text: &str) -> Option<Binding> {
    text.split(", ").map(Chord::parse).collect()
}

/// What a run of chords comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    /// Nothing.
    None,
    /// The start of something, and the command these keys are for when nothing follows.
    Start(Option<Command>),
    /// A command.
    Command(Command),
}

/// Keys that Finder has for something else than Maia: whose they are otherwise, and what they do in
/// the style of macOS. Those of one command that come later are shown first.
///
/// The numbers show the folder as icons, as a list, in columns or as a stack. Space looks at a file.
/// What is beside the list has the keys that Finder has for its panel of information.
const IN_FINDER: [(&str, Option<Command>, Command); 11] = [
    ("Ctrl+1", Some(Command::Tab1), Command::ViewMedium),
    ("Ctrl+2", Some(Command::Tab2), Command::ViewTree),
    ("Ctrl+3", Some(Command::Tab3), Command::ViewColumns),
    ("Ctrl+4", Some(Command::Tab4), Command::ViewStack),
    ("Ctrl+Y", Some(Command::Redo), Command::QuickLook),
    ("Space", Some(Command::ToggleInspector), Command::QuickLook),
    (
        "Ctrl+I",
        Some(Command::ToggleInspector),
        Command::Properties,
    ),
    ("Ctrl+Alt+I", None, Command::ToggleInspector),
    ("Ctrl+D", Some(Command::ToggleBookmark), Command::Duplicate),
    (
        "Ctrl+Shift+D",
        Some(Command::Duplicate),
        Command::ToggleBookmark,
    ),
    ("Ctrl+Alt+S", None, Command::ToggleSidebar),
];

/// Which keys do what.
#[derive(Clone, Debug)]
pub struct Keymap(Vec<(Command, Vec<Binding>)>);

impl Keymap {
    /// The keys each command comes with, and `chosen` ones, by command, in place of those. What
    /// cannot be read there is passed over. Keys that were chosen for one command are not those
    /// another comes with: a version that is newer than the choice may have given them to it.
    pub fn new(chosen: &BTreeMap<String, Vec<String>>) -> Self {
        let taken: HashSet<Binding> = Command::ALL
            .iter()
            .filter_map(|command| chosen.get(command.info().id))
            .flat_map(|keys| keys.iter().filter_map(|text| parse(text)))
            .collect();
        let keys = Command::ALL.iter().map(|&command| {
            let info = command.info();
            let bindings = if let Some(chosen) = chosen.get(info.id) {
                chosen.iter().filter_map(|text| parse(text)).collect()
            } else {
                let own = info.keys.iter().filter_map(|text| parse(text));
                own.filter(|keys| !taken.contains(keys)).collect()
            };
            (command, bindings)
        });
        Self(keys.collect())
    }

    /// The same with the keys that Finder has for other things: Return gives a file a name, Command
    /// with the arrow down opens it, and the others are in [`IN_FINDER`]. Somebody who chose keys for
    /// one of the commands that would change has those, and the other one as it was.
    pub fn as_in_finder(chosen: &BTreeMap<String, Vec<String>>) -> Self {
        let mut keymap = Self::new(chosen);
        keymap.take_return(chosen);
        // Two commands change their keys, so whose each is has to be looked up before any goes.
        let is_usual = |command: &Command| !chosen.contains_key(command.info().id);
        let given: Vec<_> = IN_FINDER
            .iter()
            .filter(|(_, from, to)| from.iter().all(is_usual) && is_usual(to))
            .filter_map(|(written, from, to)| {
                let keys = parse(written)?;
                let is_theirs = match from {
                    Some(from) => keymap.owner(&keys, *from).is_none(),
                    None => keymap.owner(&keys, *to).is_none(),
                };
                is_theirs.then_some((keys, from.unwrap_or(*to), *to))
            })
            .collect();
        for (keys, from, to) in given {
            keymap.give(&keys, from, to);
        }
        keymap
    }

    /// Makes `keys`, which may be those of `from`, the first ones of `to`.
    fn give(&mut self, keys: &Binding, from: Command, to: Command) {
        for (command, bindings) in &mut self.0 {
            if *command == from || *command == to {
                bindings.retain(|binding| binding != keys);
            }
            if *command == to {
                bindings.insert(0, keys.clone());
            }
        }
    }

    /// Gives Return to the command that gives a name.
    fn take_return(&mut self, chosen: &BTreeMap<String, Vec<String>>) {
        /// Opening has to have a key on every system, also where the style is only tried out.
        const OPENS: &str = "Ctrl+Down";
        let (from, to) = (Command::Activate, Command::Rename);
        let (Some(enter), Some(opens)) = (parse("Enter"), parse(OPENS)) else {
            return;
        };
        let is_free = |binding: &Binding, for_it| {
            let owner = self.owner(binding, for_it);
            owner.is_none_or(|owner| owner == from)
        };
        let is_usual = [from, to]
            .iter()
            .all(|it| !chosen.contains_key(it.info().id));
        if is_usual && is_free(&enter, to) && is_free(&opens, from) {
            self.give(&enter, from, to);
            self.give(&opens, from, from);
        }
    }

    /// The keys of `command`.
    pub fn bindings(&self, command: Command) -> &[Binding] {
        // They lie in the order of the commands.
        self.0
            .get(command as usize)
            .map_or(&[], |(_, bindings)| bindings)
    }

    /// The first key of `command`.
    pub fn first(&self, command: Command) -> Option<&Binding> {
        self.bindings(command).first()
    }

    /// What the chords pressed so far come to. A command wins over the start of a longer run.
    pub fn find(&self, pressed: &[Chord]) -> Match {
        let (mut whole, mut longer) = (None, false);
        for (command, bindings) in &self.0 {
            for binding in bindings {
                if binding == pressed {
                    whole = whole.or(Some(*command));
                } else if binding.starts_with(pressed) {
                    longer = true;
                }
            }
        }
        match whole {
            _ if longer => Match::Start(whole),
            Some(command) => Match::Command(command),
            None => Match::None,
        }
    }

    /// Whether anything is bound to `chord`, or to keys that begin with it.
    pub fn starts(&self, chord: Chord) -> bool {
        let mut all = self.0.iter().flat_map(|(_, bindings)| bindings);
        all.any(|binding| binding.first() == Some(&chord))
    }

    /// The command other than `except` that already has `binding`.
    pub fn owner(&self, binding: &[Chord], except: Command) -> Option<Command> {
        let has = |(command, all): &&(Command, Vec<Binding>)| {
            *command != except && all.iter().any(|known| known == binding)
        };
        self.0.iter().find(has).map(|(command, _)| *command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every command that has other keys in the style of macOS.
    fn changed() -> Vec<Command> {
        let pairs = IN_FINDER
            .iter()
            .flat_map(|(_, from, to)| from.iter().chain([to]).copied());
        pairs.chain([Command::Activate, Command::Rename]).collect()
    }

    #[test]
    fn keys_mean_what_they_mean_in_finder() {
        let (usual, finder) = (
            Keymap::new(&BTreeMap::new()),
            Keymap::as_in_finder(&BTreeMap::new()),
        );
        for (keys, command) in [
            ("Enter", Command::Rename),
            ("Ctrl+Down", Command::Activate),
            ("Space", Command::QuickLook),
            ("Ctrl+Y", Command::QuickLook),
            ("Ctrl+I", Command::Properties),
            ("Ctrl+Alt+I", Command::ToggleInspector),
            ("Ctrl+D", Command::Duplicate),
            ("Ctrl+Shift+D", Command::ToggleBookmark),
            ("Ctrl+Shift+Z", Command::Redo),
            ("Ctrl+Alt+S", Command::ToggleSidebar),
        ] {
            let keys = parse(keys).unwrap();
            assert_eq!(finder.find(&keys), Match::Command(command));
        }
        assert_eq!(finder.first(Command::QuickLook), parse("Space").as_ref());
        assert_eq!(usual.bindings(Command::QuickLook).len(), 0);
        for &command in Command::ALL {
            if !changed().contains(&command) {
                assert_eq!(finder.bindings(command), usual.bindings(command));
            }
        }
    }

    /// Whatever keys a person chose, the style takes none of them, gives none to two commands and
    /// leaves every command that Finder has no keys for as it is.
    #[test]
    fn what_a_person_chose_wins_over_finder() {
        let changed = changed();
        let mut all: Vec<String> = Keymap::new(&BTreeMap::new())
            .0
            .iter()
            .flat_map(|(_, bindings)| bindings.iter().map(|it| write(it)))
            .collect();
        all.extend(IN_FINDER.map(|(keys, ..)| keys.to_owned()));
        all.push("F9".into());
        maia_testkit::cases(3_000, |dice| {
            let mut own: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for _ in 0..=dice.below(4) {
                // Mostly those that the style is about.
                let of = if dice.once_in(4) {
                    Command::ALL
                } else {
                    changed.as_slice()
                };
                let command = of[dice.below(of.len())];
                let count = dice.below(3);
                let keys = (0..count).map(|_| all[dice.below(all.len())].clone());
                own.insert(command.info().id.to_owned(), keys.collect());
            }
            let (finder, usual) = (Keymap::as_in_finder(&own), Keymap::new(&own));
            for &command in Command::ALL {
                let keys = finder.bindings(command);
                if own.contains_key(command.info().id) || !changed.contains(&command) {
                    assert_eq!(keys, usual.bindings(command), "{command:?} with {own:?}");
                }
                for key in keys {
                    let shared = finder.owner(key, command).is_some();
                    let was = usual.bindings(command).contains(key)
                        && usual.owner(key, command).is_some();
                    assert!(
                        !shared || was,
                        "{command:?} and another have {key:?}: {own:?}"
                    );
                }
            }
        });
    }

    /// What Finder shows a folder as with a number, and which tab it is for otherwise.
    const VIEWS: [(&str, Command, Command); 4] = [
        ("Ctrl+1", Command::Tab1, Command::ViewMedium),
        ("Ctrl+2", Command::Tab2, Command::ViewTree),
        ("Ctrl+3", Command::Tab3, Command::ViewColumns),
        ("Ctrl+4", Command::Tab4, Command::ViewStack),
    ];

    #[test]
    fn numbers_choose_the_view_as_in_finder_and_a_choice_wins() {
        let (nothing, usual) = (BTreeMap::new(), Keymap::new(&BTreeMap::new()));
        let finder = Keymap::as_in_finder(&nothing);
        for (at, (keys, tab, view)) in VIEWS.into_iter().enumerate() {
            let keys = parse(keys).unwrap();
            assert_eq!(usual.find(&keys), Match::Command(tab));
            assert_eq!(finder.find(&keys), Match::Command(view));
            assert_eq!(finder.first(view), Some(&keys), "the key that is shown");
            assert!(!finder.bindings(tab).contains(&keys));
            // Its other keys go on.
            assert_eq!(&finder.bindings(view)[1..], usual.bindings(view));
            // A choice for either of the two, or of these keys for anything else.
            let written = write(&keys);
            for (command, own) in [
                (tab, "F9"),
                (view, "F9"),
                (Command::Trash, written.as_str()),
            ] {
                let own = BTreeMap::from([(command.info().id.to_owned(), vec![own.to_owned()])]);
                let (own, usual) = (Keymap::as_in_finder(&own), Keymap::new(&own));
                assert_eq!(own.bindings(tab), usual.bindings(tab));
                assert_eq!(own.bindings(view), usual.bindings(view));
                let (_, _, other) = VIEWS[(at + 1) % VIEWS.len()];
                assert_ne!(
                    own.bindings(other),
                    usual.bindings(other),
                    "the others have them"
                );
            }
        }
    }

    #[test]
    fn what_is_written_reads_back() {
        for (written, shown) in [
            ("Ctrl+Shift+P", "Ctrl+Shift+P"),
            ("Shift+Ctrl+Alt+a", "Ctrl+Alt+Shift+A"),
            ("Ctrl++", "Ctrl++"),
            ("Ctrl+Plus", "Ctrl++"),
            ("+", "+"),
            ("Ctrl+Backtick", "Ctrl+`"),
            ("Alt+ArrowLeft", "Alt+Left"),
            ("Ctrl+-", "Ctrl+-"),
            ("Mouse3", "MouseMiddle"),
            ("F12", "F12"),
            ("Space", "Space"),
            ("Ctrl+é", "Ctrl+É"),
            ("Ctrl+K, Ctrl+T", "Ctrl+K, Ctrl+T"),
        ] {
            let binding = parse(written).unwrap();
            assert_eq!(write(&binding), shown);
            assert_eq!(parse(shown).unwrap(), binding);
        }
        for nonsense in ["", "Hyper+A", "Ctrl+", "F99", "Ctrl+Blah", "Ctrl+K, "] {
            assert_eq!(parse(nonsense), None, "{nonsense}");
        }
    }

    #[test]
    fn chosen_keys_replace_the_ones_a_command_comes_with() {
        let chosen = BTreeMap::from([
            (
                "copy".to_owned(),
                vec!["Ctrl+K, Ctrl+C".to_owned(), "nonsense++x".to_owned()],
            ),
            ("paste".to_owned(), Vec::new()),
        ]);
        let keys = Keymap::new(&chosen);
        let press = |text: &str| keys.find(&parse(text).unwrap());
        assert_eq!(press("Ctrl+C"), Match::None);
        assert_eq!(press("Ctrl+K, Ctrl+C"), Match::Command(Command::Copy));
        assert_eq!(press("Ctrl+V"), Match::None);
        assert_eq!(press("Ctrl+X"), Match::Command(Command::Cut));
        assert_eq!(
            keys.owner(&parse("Ctrl+X").unwrap(), Command::Copy),
            Some(Command::Cut)
        );
        assert_eq!(keys.owner(&parse("Ctrl+X").unwrap(), Command::Cut), None);
    }

    #[test]
    fn keys_that_were_chosen_are_not_lost_to_a_command_that_comes_with_them() {
        // The one that comes with them stands before the other, and behind it.
        for (id, command) in [("quit", Command::Quit), ("copy", Command::Copy)] {
            let theirs = Command::ALL.iter().copied().find(|other| {
                let is_before = (*other as usize) < command as usize;
                *other != command && !other.info().keys.is_empty() && is_before == (id == "quit")
            });
            let theirs = theirs.unwrap();
            let keys = theirs.info().keys[0].to_owned();
            let map = Keymap::new(&BTreeMap::from([(id.to_owned(), vec![keys.clone()])]));
            let binding = parse(&keys).unwrap();
            assert_eq!(map.find(&binding), Match::Command(command), "{keys}");
            assert!(
                !map.bindings(theirs).contains(&binding),
                "{theirs:?} shows {keys}"
            );
        }
    }

    #[test]
    fn a_longer_run_waits_for_the_rest() {
        let chosen = BTreeMap::from([("quit".to_owned(), vec!["Alt+Q, Q".to_owned()])]);
        assert_eq!(
            Keymap::new(&chosen).find(&parse("Alt+Q").unwrap()),
            Match::Start(None)
        );
    }

    #[test]
    fn a_field_keeps_the_keys_that_change_it() {
        let edits = |text| Chord::parse(text).unwrap().edits();
        for own in [
            "a",
            "Shift+A",
            "Space",
            "/",
            "Enter",
            "Escape",
            "Ctrl+C",
            "Ctrl+Shift+Z",
            "Ctrl+Left",
            "Shift+End",
            "Ctrl+Backspace",
            "Tab",
        ] {
            assert!(edits(own), "{own}");
        }
        for command in ["Ctrl+P", "F2", "Mouse4", "Ctrl+Shift+C", "Ctrl+Tab"] {
            assert!(!edits(command), "{command}");
        }
        // Option is for the text there: it types signs and goes from word to word.
        for with_alt in ["Alt+A", "Alt+Left", "Alt+Backspace"] {
            assert_eq!(edits(with_alt), CONTROL_APART, "{with_alt}");
        }
        assert!(!edits("Alt+Up"));
    }
}
