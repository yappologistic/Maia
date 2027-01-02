//! The options themselves: that none is missing, and that each can be turned and put back.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use maia_config::{Command, Settings};
use maia_ui::Style;

use super::own;
use super::table::{ALL, Deed, Own, Part, listed};
use crate::manner;
use crate::tests::styled;

/// Settings that are set elsewhere: by dragging, or in the editor of a command's keys.
const ELSEWHERE: [&str; 3] = ["version", "readme_height", "hotkeys"];

/// Each setting as it is, by its name.
fn written(settings: &Settings) -> BTreeMap<String, String> {
    let all = format!("{settings:#?}");
    let mut named = BTreeMap::new();
    let mut name = "";
    for line in all.lines() {
        // Four spaces are a field of the settings; more are what is in one.
        let field = line
            .strip_prefix("    ")
            .filter(|line| !line.starts_with(' '));
        if let Some((field, _)) = field.and_then(|line| line.split_once(':')) {
            name = field;
        }
        named
            .entry(name.to_owned())
            .or_insert_with(String::new)
            .push_str(line);
    }
    named.remove("");
    named
}

/// What the one switch sets that is for several options, and where it keeps what they were.
const OF_THE_STYLE: [&str; 7] = [
    "before_windows",
    "system_fonts",
    "system_icons",
    "system_signs",
    "theme",
    "window_ground",
    "windows_style",
];

/// The options that have a setting of their own while the window is in the style of macOS.
const OF_MACOS: [(&str, &str); 7] = [
    ("Colour theme", "mac_theme"),
    ("Follow the desktop", "mac_follow_system_theme"),
    ("Striped rows", "mac_alt_rows"),
    ("Selection boxes", "mac_selection_boxes"),
    ("Folders first", "mac_folders_first"),
    ("Add up folders", "mac_folder_sizes"),
    ("Smooth animations", "style_animations"),
];

#[test]
fn the_style_of_macos_has_its_own_setting_behind_some_options() {
    manner::play(Some(Style::Mac));
    let mut start = Settings::default();
    start.mac_style = true;
    for (title, own) in OF_MACOS {
        let opt = ALL.iter().find(|opt| opt.title == title).unwrap();
        assert!(opt.is_usual(&start), "{title} begins as it comes");
        let mut now = start.clone();
        match &opt.deed {
            Deed::Switch(get, set) => set(&mut now, !get(&start)),
            Deed::Own(Own::Theme) => manner::choose(&mut now, maia_theme::by_id("Night")),
            _ => panic!("{title} is neither a switch nor the theme"),
        }
        let (was, is) = (written(&start), written(&now));
        let changed: Vec<_> = was.keys().filter(|name| was[*name] != is[*name]).collect();
        assert_eq!(changed, [own], "{title}");
        assert!(!opt.is_usual(&now), "{title}");
        opt.put_back(&mut now);
        assert_eq!(now, start, "{title}");
    }
    manner::play(None);
}

#[test]
fn every_setting_has_an_option() {
    let usual = written(&Settings::default());
    let mut reached: BTreeSet<&str> = ELSEWHERE.into();
    let mut twice = Vec::new();
    for opt in ALL {
        let mut now = Settings::default();
        match &opt.deed {
            Deed::Switch(get, set) => {
                let on = get(&now);
                set(&mut now, !on);
            }
            Deed::Choice(names, get, set) => {
                let at = get(&now);
                assert!(at < names.len());
                set(&mut now, (at + 1) % names.len());
                assert_eq!(get(&now), (at + 1) % names.len(), "{}", opt.title);
            }
            Deed::Number(it) => (it.set)(&mut now, it.ends[1]),
            Deed::Text(_, _, set) => set(&mut now, "typed".into()),
            Deed::Own(Own::Theme) => now.theme = "Night".into(),
            Deed::Own(Own::Startup) => now.startup = maia_config::settings::Startup::Home,
            Deed::Own(Own::NewTab) => now.new_tab = maia_config::settings::NewTabShows::Home,
            Deed::Own(Own::Editor) => now.editor = "vi".into(),
            Deed::Own(Own::Actions) => now.custom_actions.clear(),
            Deed::Own(_) => continue,
        }
        let changed = written(&now);
        let of = usual
            .iter()
            .filter(|(name, was)| changed.get(*name) != Some(was));
        let of: Vec<&str> = of.map(|(name, _)| name.as_str()).collect();
        if opt.title == "Windows style" {
            assert_eq!(of, OF_THE_STYLE);
            // The others have an option each, for who wants only that.
            reached.extend(["before_windows", "windows_style"]);
        } else {
            assert_eq!(of.len(), 1, "{} changes {of:?}", opt.title);
            // The icons have one for each system, and views of the source one for each kind.
            if !reached.insert(of[0]) {
                twice.push(opt.title);
            }
        }
        if !matches!(opt.deed, Deed::Own(Own::Actions)) {
            assert!(!opt.is_usual(&now), "{}", opt.title);
            opt.put_back(&mut now);
            assert!(opt.is_usual(&now), "{}", opt.title);
            assert_eq!(written(&now), usual, "{}", opt.title);
        }
    }
    reached.extend(OF_MACOS.map(|(_, own)| own));
    let all: BTreeSet<&str> = usual.keys().map(String::as_str).collect();
    let missing: Vec<&&str> = all.difference(&reached).collect();
    assert!(missing.is_empty(), "no option for {missing:?}");
    assert_eq!(
        twice,
        ["Icons of Windows", "Data as text", "Tables as text"]
    );
}

#[test]
fn no_two_options_are_called_the_same() {
    let names: BTreeSet<&str> = ALL.iter().map(|opt| opt.title).collect();
    assert_eq!(names.len(), ALL.len());
}

#[test]
fn what_is_kept_by_hand_between_two_choices_shows_the_next() {
    let size = ALL.iter().find(|opt| opt.title == "Memory for pictures");
    let Some(Deed::Choice(names, get, _)) = size.map(|opt| &opt.deed) else {
        panic!("it is a choice");
    };
    let at = |megabytes| {
        let mut now = Settings::default();
        now.asset_cache_mb = megabytes;
        names[get(&now)]
    };
    assert_eq!([at(16), at(200), at(4096)], ["32 MB", "256 MB", "2 GB"]);
}

#[test]
fn nothing_said_of_an_option_is_cut_in_the_smallest_window() {
    // Each text with how wide and high it is, in a window that is so wide.
    let texts = |wide: f32, part: Part| {
        let mut stage = styled((wide, 900.0), &["a.txt"]);
        stage.run(Command::Options);
        stage.click(&format!("options/part/{}", part.name()));
        let elements = stage.window.elements();
        let said = elements.iter();
        let said = said.filter_map(|el| Some((el.text.clone()?, [el.rect[2], el.rect[3]])));
        let said: HashMap<_, _> = said.collect();
        for (_, opt) in listed().filter(|(_, opt)| opt.part == part) {
            let (about, _) = own::about(stage.app(), opt);
            assert!(said.contains_key(opt.title), "{}, {wide}", opt.title);
            assert!(
                about.is_empty() || said.contains_key(&*about),
                "{about}, {wide}"
            );
        }
        said
    };
    let mut seen = 0;
    for part in Part::ALL {
        let (small, large) = (texts(420.0, part), texts(1600.0, part));
        let here = || listed().filter(|(_, opt)| opt.part == part);
        let high = here().filter_map(|(_, opt)| Some(large.get(opt.about)?[1]));
        let line = high.fold(f32::INFINITY, f32::min);
        for (_, opt) in here() {
            if let (Some(it), Some(whole)) = (small.get(opt.title), large.get(opt.title)) {
                assert!(it[0] >= whole[0] - 1.0, "{}: {it:?} {whole:?}", opt.title);
                seen += 1;
            }
            // One that could go on has a line left.
            if let Some([_, high]) = small.get(opt.about) {
                assert!((high / line).round() <= 4.0, "{}: {high}", opt.about);
                seen += 1;
            }
        }
    }
    assert!(seen > 60, "{seen}");
}
