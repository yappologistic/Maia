//! The style of Windows: off it is not there, on it can be taken back, and its command bar does
//! what it says. A system that has it is played, so all of this runs everywhere.

use maia_base::can;
use maia_config::settings::WindowGround;
use maia_config::{Command, Settings};
use maia_desktop::appearance::{Appearance, Scheme, Watch};
use maia_ui::{Look, Style};

use super::Stage;
use crate::app::App;
use crate::manner;
use crate::options::Options;
use crate::scenes::manner::put_on;

const WIDE: (f32, f32) = (1000.0, 700.0);
const BLUE: [f32; 3] = [0.0, 0.47, 0.83];
const YELLOW: [f32; 3] = [1.0, 0.95, 0.0];

/// A window in the style, on files called so.
fn styled(size: (f32, f32), files: &[&str]) -> Stage {
    let mut stage = Stage::sized(size, files);
    put_on(stage.app(), Scheme::Light, BLUE);
    stage.rest();
    stage
}

/// Has the desktop say this, and the window hear it.
fn desktop(stage: &mut Stage, now: Appearance) {
    stage.app().engines.appearance = Some(Watch::stand_in(now));
    stage.app().poll_appearance();
    stage.rest();
}

fn look(stage: &mut Stage) -> Look {
    (*stage.app().look).clone()
}

/// The button of the command bar for `command`: whether it can be pressed. `None` when there is
/// no such button.
fn works(stage: &Stage, command: Command) -> Option<bool> {
    let end = format!("/bar/{}", command.info().id);
    let elements = stage.window.elements();
    let mut keyed = elements.iter().filter(|el| !el.exiting);
    let button = keyed.find(|el| el.key.as_ref().is_some_and(|key| key.ends_with(&end)));
    button.map(|button| !button.disabled)
}

fn press(stage: &mut Stage, command: Command) {
    let key = format!("{}/bar/{}", stage.app().panels.active(), command.info().id);
    stage.click(&key);
}

fn finding(stage: &mut Stage, text: &str) {
    stage.window.update(|app, _| {
        let options = Options::finding(app, text);
        app.show(options);
    });
    stage.rest();
}

/// Everything on screen: what it is, where it is and what it says.
fn drawn(stage: &Stage) -> Vec<String> {
    let elements = stage.window.elements();
    let said = elements.iter().map(|el| {
        let words = (&el.key, &el.role, &el.label, &el.text);
        format!("{words:?} {:?}", el.rect)
    });
    said.collect()
}

#[test]
fn while_it_is_off_nothing_is_different_whatever_the_desktop_says() {
    let mut stage = Stage::new(&["a.txt", "b/"]);
    let (own, elements) = (look(&mut stage), drawn(&stage));
    assert_eq!(own.style, Style::Own);
    // Where it can be had, and where it cannot.
    for has in [true, false] {
        manner::play(has);
        for high_contrast in [false, true] {
            desktop(
                &mut stage,
                Appearance {
                    accent: Some(YELLOW),
                    high_contrast,
                    ..Appearance::default()
                },
            );
            stage.app().settings_changed();
            stage.rest();
            assert_eq!(look(&mut stage), own);
            assert_eq!(drawn(&stage), elements);
        }
    }
    let zoom = stage.app().settings.font_size / 12.0;
    assert!((stage.app().zoom() - zoom).abs() < 0.001);
}

/// The next start of Maia, on what is in its files.
fn restart(stage: &mut Stage) {
    let around = stage.app().engines.around.clone();
    *stage.app() = App::open(around, &[]);
    stage.rest();
}

/// Presses the switch in Options.
fn switch(stage: &mut Stage) {
    finding(stage, "windows style");
    let switch = stage.called("switch", "Windows style");
    stage.click(&switch);
    stage.press("escape");
    stage.press("escape");
}

#[test]
fn settings_from_a_system_that_has_it_are_as_if_it_were_off_on_one_that_has_not() {
    if can::OWN_LOOK {
        return;
    }
    let mut stage = Stage::new(&["a.txt"]);
    let config = stage.folder.path().join("config");
    let file = config.join(Settings::FILE);
    let mut before = Settings::default();
    before.theme = "Nord".into();
    before.follow_system_theme = false;
    before.font_family = "Inter".into();
    let mut there = before.clone();
    manner::turn(&mut there, true);
    let known = maia_config::Known::<Settings>::load(&config);
    known.write(&config, &there, |all| all).unwrap();
    let written = std::fs::read(&file).unwrap();

    restart(&mut stage);
    let settings = stage.app().settings.clone();
    assert!(!settings.system_icons, "no icon theme of the desktop");
    let shown = |it: &Settings| (it.theme.clone(), it.font_family.clone(), it.window_ground);
    assert_eq!(shown(&settings), shown(&before));
    let now = look(&mut stage);
    assert_eq!(now.style, Style::Own);
    assert_eq!(now.colors, maia_theme::by_id("Nord").colors());
    assert_eq!(works(&stage, Command::Copy), None);
    finding(&mut stage, "colour theme");
    assert!(stage.shows("Nord") && !stage.shows("Windows Dark"));
    stage.press("escape");
    stage.press("escape");
    stage.pause();
    assert_eq!(
        std::fs::read(&file).unwrap(),
        written,
        "nobody chose anything"
    );

    // What is chosen here is written, and nothing else.
    stage.app().settings.show_hidden = true;
    stage.app().settings.theme = "Dracula".into();
    stage.app().keep_settings();
    stage.comes_to("it is written", |_| Settings::load(&config).show_hidden);
    stage.rest();
    let now = Settings::load(&config);
    assert!(now.windows_style && now.system_icons && now.font_family.is_empty());
    assert_eq!(now.theme, "Dracula");
    restart(&mut stage);
    let settings = stage.app().settings.clone();
    assert!(settings.show_hidden && !settings.system_icons);
    let (theme, font) = (settings.theme.as_str(), settings.font_family.as_str());
    assert_eq!((theme, font), ("Dracula", "Inter"));
}

#[test]
fn a_theme_of_the_style_that_is_not_there_is_not_named() {
    if can::OWN_LOOK {
        return;
    }
    // As a file says that somebody wrote by hand, without what was there before.
    let mut stage = Stage::new(&["a.txt"]);
    let own = look(&mut stage);
    stage.app().settings.windows_style = true;
    stage.app().settings.theme = maia_theme::OF_WINDOWS.1.into();
    stage.app().settings_changed();
    assert_eq!(look(&mut stage), own, "the usual theme in the same shade");
    finding(&mut stage, "colour theme");
    assert!(stage.shows(maia_theme::following("", true).name));
    assert!(!stage.shows("Windows Dark"));
}

#[test]
fn the_switch_gives_back_what_was_there_also_after_a_restart() {
    let mut stage = Stage::new(&["a.txt"]);
    manner::play(true);
    let settings = &mut stage.app().settings;
    settings.theme = "Nord".into();
    settings.font_family = "Inter".into();
    settings.system_signs = true;
    settings.system_icons = false;
    settings.window_ground = WindowGround::Solid;
    let before = settings.clone();
    stage.app().settings_changed();
    let own = look(&mut stage);

    switch(&mut stage);
    let on = stage.app().settings.clone();
    assert!(on.windows_style && on.system_icons && on.system_fonts && on.font_family.is_empty());
    assert_eq!(on.theme, maia_theme::OF_WINDOWS.1, "dark as the one before");
    assert_eq!(look(&mut stage).style, Style::Windows);

    // The next start reads it from the disk.
    let config = stage.folder.path().join("config");
    stage.comes_to("it is written", |_| Settings::load(&config).windows_style);
    restart(&mut stage);
    assert_eq!(stage.app().settings, on);
    assert_eq!(look(&mut stage).style, Style::Windows);
    switch(&mut stage);
    assert_eq!(stage.app().settings, before);
    assert_eq!(look(&mut stage), own);
}

#[test]
fn what_is_chosen_while_it_is_on_stays_when_it_is_turned_off() {
    let mut stage = Stage::new(&["a.txt"]);
    let settings = &mut stage.app().settings;
    settings.theme = "Nord".into();
    settings.follow_system_theme = true;
    settings.window_ground = WindowGround::Solid;
    let before = settings.clone();
    manner::play(true);
    let now = |high_contrast| Appearance {
        scheme: Some(Scheme::Dark),
        accent: Some(BLUE),
        high_contrast,
        ..Appearance::default()
    };
    desktop(&mut stage, now(false));
    // The strongest contrast comes and goes meanwhile, and changes no setting.
    for is_strong in [false, true] {
        switch(&mut stage);
        desktop(&mut stage, now(is_strong));
        stage.app().settings.font_family = "Inter".into();
        stage.app().keep_theme(maia_theme::by_id("Day"));
        assert!(!stage.app().settings.follow_system_theme, "it stays light");
        stage.rest();
        desktop(&mut stage, now(!is_strong));
        desktop(&mut stage, now(false));
        switch(&mut stage);
        let mut there = before.clone();
        there.font_family = "Inter".into();
        there.theme = "Day".into();
        there.follow_system_theme = false;
        assert_eq!(stage.app().settings, there);
        assert_eq!(look(&mut stage).colors, maia_theme::by_id("Day").colors());
        stage.app().settings = before.clone();
        stage.app().keep_settings();
        // Nothing was chosen, so all of it goes back.
        desktop(&mut stage, now(is_strong));
        switch(&mut stage);
        desktop(&mut stage, now(!is_strong));
        switch(&mut stage);
        assert_eq!(stage.app().settings, before);
        desktop(&mut stage, now(false));
    }
}

#[test]
fn the_switch_and_the_themes_are_only_shown_where_they_belong() {
    let mut stage = Stage::new(&["a.txt"]);
    for has in [true, false] {
        manner::play(has);
        let has = has || can::OWN_LOOK;
        finding(&mut stage, "windows style");
        assert_eq!(stage.shows("Shapes, colours, icons and font"), has);
        stage.press("escape");
        stage.press("escape");
        stage.run(Command::ChooseTheme);
        stage.write("windows");
        for (name, theme) in [
            ("Windows Light", maia_theme::OF_WINDOWS.0),
            ("Windows Dark", maia_theme::OF_WINDOWS.1),
        ] {
            assert_eq!(maia_theme::by_id(theme).name, name);
            assert_eq!(stage.shows(name), has, "{name}");
        }
        stage.press("escape");
        stage.press("escape");
    }
}

#[test]
fn another_accent_and_more_contrast_are_followed_at_once() {
    let mut stage = styled(WIDE, &["a.txt"]);
    let blue = look(&mut stage);
    let now = |accent, high_contrast| Appearance {
        scheme: Some(Scheme::Light),
        accent: Some(accent),
        high_contrast,
        ..Appearance::default()
    };
    desktop(&mut stage, now(YELLOW, false));
    let yellow = look(&mut stage);
    assert_ne!(yellow.colors.accent, blue.colors.accent);
    assert_eq!(
        (yellow.style, yellow.colors.ink),
        (blue.style, blue.colors.ink)
    );
    // The strongest contrast has a way of its own, which the thin lines of the style are not.
    desktop(&mut stage, now(BLUE, true));
    let strong = look(&mut stage);
    assert_eq!((strong.style, strong.colors.strong), (Style::Own, true));
    assert_eq!(works(&stage, Command::Copy), None);
    desktop(&mut stage, now(BLUE, false));
    assert_eq!(look(&mut stage), blue);
    assert!(works(&stage, Command::Copy).is_some());
}

#[test]
fn the_command_bar_does_what_it_says_and_is_grey_when_it_cannot() {
    let mut stage = styled(WIDE, &["a.txt", "b.txt", "d/"]);
    let of_files = [Command::Cut, Command::Copy, Command::Rename, Command::Trash];
    for command in of_files {
        assert_eq!(works(&stage, command), Some(false), "nothing is chosen");
    }
    stage.select(&["a.txt"]);
    stage.rest();
    for command in of_files {
        assert_eq!(works(&stage, command), Some(true), "{command:?}");
    }
    press(&mut stage, Command::Copy);
    assert!(stage.copied().contains("a.txt"));
    let inside = stage.path("d");
    stage.window.update(|app, _| {
        let id = app.panels.active();
        app.go(id, crate::tab::Moment::new(inside));
    });
    stage.rest();
    stage.comes_to("it can be pasted", |stage| {
        works(stage, Command::Paste) == Some(true)
    });
    press(&mut stage, Command::Paste);
    stage.comes_to("it is pasted", |stage| stage.is("d/a.txt"));
    stage.comes_to("it is listed", |stage| stage.names() == ["a.txt"]);
    stage.select(&["a.txt"]);
    stage.rest();
    press(&mut stage, Command::Trash);
    stage.comes_to("it is in the trash", |stage| !stage.is("d/a.txt"));
    assert!(stage.is("a.txt") && stage.trashed() == 1);
}

#[test]
fn the_command_bar_opens_what_is_new_the_order_and_the_view() {
    let mut stage = styled(WIDE, &["a.txt"]);
    let id = stage.app().panels.active();
    for (button, line) in [("new", "New Folder"), ("sort", "Size"), ("view", "Columns")] {
        assert!(!stage.shows(line) || button == "sort");
        stage.click(&format!("{id}/{button}"));
        assert!(stage.app().over.popup.is_some(), "{button}");
        let lines = stage.labels("menuitem");
        let checked = stage.labels("menuitemcheckbox");
        let has = |line: &str| lines.iter().chain(&checked).any(|it| it.starts_with(line));
        assert!(has(line), "{button}: {lines:?} {checked:?}");
        stage.press("escape");
        assert!(stage.app().over.popup.is_none());
    }
}

#[test]
fn the_command_bar_gives_way_and_can_be_switched_off() {
    // What is said beside a sign takes its room first, and the whole bar goes when it must.
    let words = |stage: &Stage| stage.shows("Sort");
    let wide = styled(WIDE, &["a.txt"]);
    assert!(words(&wide) && works(&wide, Command::Cut).is_some());
    let narrow = styled((700.0, 600.0), &["a.txt"]);
    assert!(!words(&narrow) && works(&narrow, Command::Cut).is_some());
    let narrowest = styled((500.0, 600.0), &["a.txt"]);
    assert_eq!(works(&narrowest, Command::Cut), None);
    let low = styled((1000.0, 320.0), &["a.txt"]);
    assert_eq!(works(&low, Command::Cut), None);

    let mut off = wide;
    off.app().settings.command_bar = false;
    off.app().settings_changed();
    off.rest();
    assert_eq!(works(&off, Command::Cut), None);
    // The way to look at the list in another way is back in the bar of the path.
    let id = off.app().panels.active();
    off.click(&format!("{id}/view"));
    assert!(off.app().over.popup.is_some());
}
