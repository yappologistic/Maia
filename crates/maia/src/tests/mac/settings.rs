//! What the style of macOS does to the settings: it has some of its own, and those that every other
//! look uses stay as they are, on every system that reads the file.

use std::collections::BTreeSet;

use maia_config::{Known, Settings};
use maia_desktop::appearance::Scheme;
use maia_testkit::{Dice, TempFolder, cases};
use maia_theme::{OF_MAC, THEMES};
use maia_ui::Style;
use serde_json::{Map, Value};

use crate::manner;
use crate::options::{ALL, Deed, Options};
use crate::scenes::manner::put_on_mac;
use crate::tests::Stage;

/// What the style has a value of its own for.
const APART: [&str; 6] = [
    "Follow the desktop",
    "Striped rows",
    "Selection boxes",
    "Folders first",
    "Add up folders",
    "Smooth animations",
];

/// Whether the setting `name` counts in the style of macOS and not in Maia's own look. That of the
/// animations is one for the styles of all systems.
fn is_of_style(name: &str) -> bool {
    name.starts_with("mac_") || name == "style_animations"
}

/// The settings by the names that they have in the file.
fn fields(of: &Settings) -> Map<String, Value> {
    match serde_json::to_value(of) {
        Ok(Value::Object(fields)) => fields,
        other => panic!("settings are written as fields, not as {other:?}"),
    }
}

/// The same without those that Maia's own look leaves alone.
fn shared(of: &Settings) -> Map<String, Value> {
    let mut all = fields(of);
    all.retain(|name, _| !is_of_style(name));
    all
}

/// The names of what differs between two.
fn changed(one: &Settings, other: &Settings) -> BTreeSet<String> {
    let (one, other) = (fields(one), fields(other));
    let names = one.keys().filter(|name| one[*name] != other[*name]);
    names.cloned().collect()
}

/// One thing that a person does in Options.
#[derive(Clone, Copy, Debug)]
enum Choice {
    /// The option at this place, and what is chosen for it.
    Option(usize, usize),
    /// It is put back to how Maia came.
    Back(usize),
    /// The theme at this place.
    Theme(usize),
}

fn choice(dice: &mut Dice) -> Choice {
    let at = dice.below(ALL.len());
    match dice.below(4) {
        0 => Choice::Theme(dice.below(THEMES.len())),
        1 => Choice::Back(at),
        _ => Choice::Option(at, dice.below(64)),
    }
}

/// Makes the choice, but for the switches that turn a style on and off.
fn choose(settings: &mut Settings, choice: Choice) {
    let is_style = |at: usize| ALL[at].title.ends_with(" style");
    match choice {
        Choice::Theme(at) if manner::is_offered(&THEMES[at]) => {
            manner::choose(settings, &THEMES[at]);
        }
        Choice::Back(at) if !is_style(at) => ALL[at].put_back(settings),
        Choice::Option(at, to) if !is_style(at) => match &ALL[at].deed {
            Deed::Switch(_, set) => set(settings, to % 2 == 0),
            Deed::Choice(names, _, set) => set(settings, to % names.len()),
            Deed::Number(it) => {
                let [least, most] = it.ends;
                (it.set)(settings, least + (most - least) * (to as f32 / 64.0));
            }
            Deed::Text(_, _, set) => set(settings, format!("font {to}")),
            Deed::Own(_) => {}
        },
        _ => {}
    }
}

/// Settings as somebody has them after some choices.
fn some(dice: &mut Dice) -> Settings {
    let mut settings = Settings::default();
    for choice in dice.several(6, choice) {
        choose(&mut settings, choice);
    }
    settings
}

#[test]
fn a_choice_counts_for_the_style_alone_or_for_every_look_and_never_for_both() {
    manner::play(Some(Style::Mac));
    cases(2_000, |dice| {
        let off = some(dice);
        let mut on = off.clone();
        on.mac_style = true;
        let choice = choice(dice);
        let (mut off_then, mut on_then) = (off.clone(), on.clone());
        choose(&mut off_then, choice);
        choose(&mut on_then, choice);
        let (off, on) = (changed(&off, &off_then), changed(&on, &on_then));
        let is_own = |names: &BTreeSet<String>| names.iter().all(|it| is_of_style(it));
        let is_apart = match choice {
            Choice::Theme(_) => true,
            Choice::Option(at, _) | Choice::Back(at) => {
                ALL[at].title == "Colour theme" || APART.contains(&ALL[at].title)
            }
        };
        if is_apart {
            assert!(is_own(&on), "{choice:?} with the style on changes {on:?}");
            let shared = off.iter().all(|it| !is_of_style(it));
            assert!(shared, "{choice:?} with the style off changes {off:?}");
        } else {
            assert_eq!(off, on, "{choice:?}");
        }
    });
    manner::play(None);
}

#[test]
fn turning_it_on_and_off_leaves_what_was_there() {
    manner::play(Some(Style::Mac));
    cases(500, |dice| {
        let before = some(dice);
        let mut now = before.clone();
        now.mac_style = true;
        assert_eq!(changed(&before, &now), ["mac_style".into()].into());
        // What is chosen for the style, and nothing else.
        let own = |choice: &Choice| match choice {
            Choice::Theme(_) => true,
            Choice::Option(at, _) | Choice::Back(at) => APART.contains(&ALL[*at].title),
        };
        for choice in dice.several(12, choice).into_iter().filter(own) {
            choose(&mut now, choice);
        }
        now.mac_style = false;
        assert_eq!(shared(&now), shared(&before));
        assert_eq!(manner::chosen(&now), before.theme);
    });
    manner::play(None);
}

/// A system that has no style of its own. On a Mac and on Windows nothing played is their own.
const NO_STYLE: Option<Style> = Some(Style::Own);

/// Three computers have the same file, and one of them has two windows. Every one reads it, makes
/// a choice and writes it, in any order.
#[test]
fn a_file_goes_between_systems_and_windows_and_each_has_its_own_look() {
    const SYSTEMS: [Option<Style>; 4] = [
        Some(Style::Mac),
        Some(Style::Mac),
        Some(Style::Windows),
        NO_STYLE,
    ];

    struct Window {
        known: Known<Settings>,
        shown: Settings,
    }

    cases(60, |dice| {
        let folder = TempFolder::new();
        let mut windows = SYSTEMS.map(|system| {
            manner::play(system);
            let known = Known::<Settings>::load(folder.path());
            let shown = manner::read(&known.value);
            Window { known, shown }
        });
        for _ in 0..24 {
            let at = dice.below(SYSTEMS.len());
            let window = &mut windows[at];
            manner::play(SYSTEMS[at]);
            // Takes in what the others wrote, or is started again.
            if let Some(newer) = window.known.newer(folder.path()) {
                window.shown = manner::read(&newer.value);
                window.known = newer;
            }
            let was = window.shown.clone();
            let turns = dice.once_in(4);
            if turns && SYSTEMS[at] == Some(Style::Mac) {
                window.shown.mac_style = !window.shown.mac_style;
            } else if turns && SYSTEMS[at] == Some(Style::Windows) {
                let on = !window.shown.windows_style;
                manner::turn(&mut window.shown, on);
            } else {
                let choice = choice(dice);
                choose(&mut window.shown, choice);
            }
            if SYSTEMS[at] != Some(Style::Mac) {
                // Nothing there knows of the style, but for what goes by its own name in Options.
                let own = changed(&was, &window.shown);
                let own: Vec<_> = own.iter().filter(|it| it.starts_with("mac_")).collect();
                let named = ["mac_icons", "mac_fonts", "mac_signs"];
                assert!(own.iter().all(|it| named.contains(&it.as_str())), "{own:?}");
                let worn = manner::worn(&window.shown);
                assert_ne!(worn, Style::Mac);
            }
            let write = manner::written(&window.shown, &window.known.value);
            let written = window.known.write(folder.path(), &write, |all| all);
            window.known = written.expect("the folder can be written in");
            let mut again = manner::read(&window.known.value);
            let start = manner::read(&Settings::load(folder.path()));
            assert_eq!(start, again, "a restart reads the same");
            if SYSTEMS[at] != Some(Style::Windows) {
                // What Windows goes back to is kept in the file, and no other system shows it.
                assert_eq!(
                    again.before_windows.is_some(),
                    window.shown.before_windows.is_some()
                );
                again
                    .before_windows
                    .clone_from(&window.shown.before_windows);
            }
            assert_eq!(again, window.shown, "what was chosen is what is read");
        }
    });
    manner::play(None);
}

#[test]
fn a_file_of_an_older_maia_has_the_style_off_and_ready() {
    cases(200, |dice| {
        let before = some(dice);
        let read = serde_json::from_value::<Settings>(Value::Object(shared(&before)));
        let read = read.expect("it is a file of settings");
        let usual = Settings::default();
        assert_eq!(shared(&read), shared(&before));
        assert!(!read.mac_style);
        let own = |of: &Settings| {
            let mut all = fields(of);
            all.retain(|name, _| is_of_style(name));
            all
        };
        assert_eq!(own(&read), own(&usual));
    });
}

/// An older Maia does not know these settings. It leaves in the file what it does not know.
#[test]
fn a_nonsense_value_costs_that_value_alone() {
    let folder = TempFolder::new();
    let file = folder.path().join(Settings::FILE);
    let text = r#"{"version":2,"theme":"Nord","mac_style":true,"mac_theme":7,"mac_alt_rows":"x"}"#;
    std::fs::write(&file, text).expect("the folder can be written in");
    let read = Settings::load(folder.path());
    assert!(read.mac_style && read.mac_alt_rows && read.mac_theme.is_empty());
    assert_eq!(read.theme, "Nord");
    manner::play(Some(Style::Mac));
    assert_eq!(manner::chosen(&read), OF_MAC.0);
    manner::play(NO_STYLE);
    assert_eq!(
        manner::chosen(&read),
        "Nord",
        "where the style cannot be had"
    );
    manner::play(None);
}

#[test]
fn options_name_the_half_of_the_theme_that_is_seen() {
    let mut stage = Stage::new(&["a.txt"]);
    for (scheme, seen, other) in [
        (Scheme::Dark, "Mac Dark", "Mac Light"),
        (Scheme::Light, "Mac Light", "Mac Dark"),
    ] {
        put_on_mac(stage.app(), scheme, false);
        stage.window.update(|app, _| {
            let options = Options::finding(app, "colour theme");
            app.show(options);
        });
        stage.rest();
        assert!(stage.shows(seen), "{scheme:?}");
        assert!(!stage.shows(other), "{scheme:?}");
    }
}
