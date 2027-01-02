//! The style of Windows: off it is not there, and on it can be taken back. A system that has it is
//! played, so all of this runs everywhere.

use maia_base::can;
use maia_config::settings::WindowGround;
use maia_config::{Command, Settings};
use maia_desktop::appearance::{Appearance, Scheme, Watch};
use maia_theme::contrast;
use maia_ui::{Dots, Look, Style};

use super::command_bar::{WIDE, styled, works};
use super::{FRAME, Stage};
use crate::app::App;
use crate::manner;
use crate::options::Options;

const BLUE: [f32; 3] = [0.0, 0.47, 0.83];
const YELLOW: [f32; 3] = [1.0, 0.95, 0.0];

/// Has the desktop say this, and the window hear it.
fn desktop(stage: &mut Stage, now: Appearance) {
    stage.app().engines.appearance = Some(Watch::stand_in(now));
    stage.app().poll_appearance();
    stage.rest();
}

fn look(stage: &mut Stage) -> Look {
    (*stage.app().look).clone()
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
fn a_picture_is_as_dark_as_was_asked_whatever_the_settings_follow() {
    for (theme, scheme) in [("Nord", Scheme::Light), ("WindowsLight", Scheme::Dark)] {
        let mut stage = Stage::new(&[]);
        stage.app().settings.theme = theme.into();
        stage.app().settings.follow_system_theme = false;
        crate::scenes::manner::put_on(stage.app(), scheme, BLUE);
        assert_eq!(look(&mut stage).colors.dark, scheme == Scheme::Dark);
    }
}

#[test]
fn a_picture_has_the_usual_size_when_none_is_asked_for() {
    let mut stage = Stage::new(&[]);
    let usual = stage.app().settings.font_size;
    crate::scenes::manner::wear(stage.app(), "mac 70%");
    assert!(stage.app().settings.font_size < usual);
    crate::scenes::manner::wear(stage.app(), "mac dark");
    assert_eq!(stage.app().settings.font_size, usual);
}

#[test]
fn while_it_is_off_nothing_is_different_whatever_the_desktop_says() {
    let mut stage = Stage::new(&["a.txt", "b/"]);
    let (own, elements) = (look(&mut stage), drawn(&stage));
    assert_eq!(own.style, Style::Own);
    // Where it can be had, and where it cannot.
    for has in [true, false] {
        manner::play(has.then_some(Style::Windows));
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

#[test]
fn more_contrast_keeps_the_theme_of_macos_and_makes_it_stronger() {
    let (light, dark) = maia_theme::OF_MAC;
    for theme in [light, dark].map(maia_theme::by_id) {
        let dressed = |high_contrast| {
            let now = Appearance {
                accent: Some(YELLOW),
                high_contrast,
                ..Appearance::default()
            };
            manner::Told::of(&now).dress(theme)
        };
        assert!(!dressed(false).is_strong() && dressed(true).is_strong());
        assert_eq!(dressed(true).id, theme.id);
    }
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
    if can::WINDOWS_STYLE {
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
fn a_choice_on_a_system_without_it_stays_when_it_has_been_written() {
    type Choice = (&'static str, fn(&mut Settings));

    if can::WINDOWS_STYLE {
        return;
    }
    // Each is what the style sets as well.
    let choices: [Choice; 6] = [
        ("theme", |it| it.theme = maia_theme::OF_WINDOWS.0.into()),
        ("ground", |it| it.window_ground = WindowGround::Mica),
        ("font", |it| it.font_family.clear()),
        ("icons", |it| it.system_icons = true),
        ("fonts", |it| it.system_fonts = true),
        ("signs", |it| it.system_signs = true),
    ];
    for (name, choose) in choices {
        let mut stage = Stage::new(&["a.txt"]);
        let config = stage.folder.path().join("config");
        let mut there = Settings::default();
        there.font_family = "Inter".into();
        manner::turn(&mut there, true);
        let known = maia_config::Known::<Settings>::load(&config);
        known.write(&config, &there, |all| all).unwrap();
        restart(&mut stage);

        choose(&mut stage.app().settings);
        let mut chosen = stage.app().settings.clone();
        // It is written, and then something else is.
        for shows_hidden in [true, false] {
            stage.app().settings.show_hidden = shows_hidden;
            chosen.show_hidden = shows_hidden;
            stage.app().keep_settings();
            stage.comes_to("it is written", |_| {
                Settings::load(&config).show_hidden == shows_hidden
            });
            let mut now = stage.app().settings.clone();
            // The way back goes along with it.
            now.before_windows.clone_from(&chosen.before_windows);
            assert_eq!(now, chosen, "{name}");
        }
        let mut file = Settings::load(&config);
        assert!(file.windows_style);
        assert_eq!(manner::read(&file).font_family, chosen.font_family);
        // Where it can be had it is on, and what was chosen is there without it too.
        manner::turn(&mut file, false);
        chosen.windows_style = false;
        chosen.before_windows = None;
        assert_eq!(file, chosen, "{name}");
    }
}

#[test]
fn a_theme_of_the_style_that_is_not_there_is_not_named() {
    if can::WINDOWS_STYLE {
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
    manner::play(Some(Style::Windows));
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
    manner::play(Some(Style::Windows));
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
        manner::play(has.then_some(Style::Windows));
        let has = has || can::WINDOWS_STYLE;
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
fn the_buttons_of_a_foot_stand_beside_each_other_as_long_as_they_have_room() {
    let mut stage = styled((420.0, 700.0), &["a.txt"]);
    stage.run(Command::ChooseTheme);
    let [no, yes] = ["themes/no", "themes/yes"].map(|key| stage.rect(key));
    assert_eq!(no[1], yes[1], "{no:?} {yes:?}");
    // They are still as wide as buttons of Windows are.
    assert!(no[2] >= 88.0 - 0.1, "{no:?}");
}

#[test]
fn a_theme_that_is_pointed_at_moves_nothing() {
    let mut stage = styled(WIDE, &["a.txt"]);
    stage.run(Command::ChooseTheme);
    stage.write("high contrast");
    // Without the style everything would have another size, and the card be somewhere else.
    let card = stage.rect("themes/HighContrastDark");
    assert!(!look(&mut stage).colors.strong);
    let [x, y, _, high] = card;
    for along in [3.0, 9.0, 27.0] {
        stage.window.pointer_move(x + along, y + high / 2.0);
        for _ in 0..30 {
            stage.window.frame(FRAME);
            assert!(look(&mut stage).colors.strong, "{along}");
            assert_eq!(stage.rect("themes/HighContrastDark"), card);
        }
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

/// A dark contrast theme is dark in whatever shade Windows says programs should be, and in its colours.
#[test]
fn the_contrast_theme_of_windows_is_followed_with_its_colours() {
    let mut stage = styled(WIDE, &["a.txt"]);
    let (ground, text) = ([0.0, 0.0, 0.2], [1.0, 1.0, 0.0]);
    let strong = Appearance {
        scheme: Some(Scheme::Light),
        high_contrast: true,
        contrast: Some([ground, text, [0.0, 1.0, 1.0], text]),
        ..Appearance::default()
    };
    desktop(&mut stage, strong);
    let colors = look(&mut stage).colors;
    assert!(colors.dark && colors.strong);
    let [_, _, blue, _] = colors.sheet.premul_srgb(1.0);
    assert!((blue - 0.2).abs() < 0.01, "{blue}");
    assert!(contrast(colors.ink, rune::Color::srgb(0xffff00)) < 1.01);
}

/// The strongest contrast is lines instead of shades: panels, the tab in front, buttons and the
/// answers of a question have one, and a drive that is not mounted is read as well as the others.
#[test]
fn with_the_strongest_contrast_there_is_a_line_around_everything() {
    let mut stage = styled(WIDE, &["a.txt"]);
    let edge = |stage: &Stage, key: &str| {
        let elements = stage.window.elements();
        let el = elements.iter().find(|el| el.key.as_deref() == Some(key));
        el.unwrap_or_else(|| panic!("no {key}")).border_color
    };
    let tab = format!("tab/{}", stage.app().tab().id);
    for scheme in [Scheme::Light, Scheme::Dark] {
        let strong = Appearance {
            scheme: Some(scheme),
            high_contrast: true,
            ..Appearance::default()
        };
        desktop(&mut stage, strong);
        let look = look(&mut stage);
        assert!(look.colors.strong);
        assert!(contrast(look.colors.line, look.colors.sheet) >= 3.0);
        for key in ["search", &tab] {
            assert_eq!(edge(&stage, key), Some(look.colors.line), "{key}");
        }
        let edge = look.layer_edge([0.0, 0.0, 9.0, 9.0], Dots::new(1.0));
        assert!(edge.is_some());
    }
    // Elsewhere Maia's own style is as it was: shades, and no lines.
    let own = Stage::sized(WIDE, &["a.txt"]);
    assert_eq!(edge(&own, "search"), None);
}
