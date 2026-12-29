//! The style of Windows 11 as one choice, and the way back from it.
//!
//! It is a switch that sets several others: the theme, the ground of the window, the icons, the
//! fonts and the signs. Each of these stays a setting of its own. What they were before is kept in
//! the file with them, after a restart too. Turning the style off gives that back to each of them
//! that is still as the style set it; what the person chose meanwhile stays.
//!
//! The same file can be read on a system that has no such style. There the settings are as if it
//! were off, and the file goes on saying what it said: see [`Settings::without_windows`].

use serde::{Deserialize, Serialize};

use crate::settings::{Settings, WindowGround};

/// The settings that belong to the style.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Choices {
    theme: String,
    window_ground: WindowGround,
    font_family: String,
    system_icons: bool,
    system_fonts: bool,
    system_signs: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self::of(&Settings::default())
    }
}

impl Choices {
    fn of(settings: &Settings) -> Self {
        Self {
            theme: settings.theme.clone(),
            window_ground: settings.window_ground,
            font_family: settings.font_family.clone(),
            system_icons: settings.system_icons,
            system_fonts: settings.system_fonts,
            system_signs: settings.system_signs,
        }
    }

    /// What the style sets.
    fn of_the_style(theme: &str) -> Self {
        Self {
            theme: theme.to_owned(),
            window_ground: WindowGround::Mica,
            font_family: String::new(),
            system_icons: true,
            system_fonts: true,
            system_signs: true,
        }
    }

    /// The same, but each that is as in `was` as it is in `then`.
    fn turned(&self, was: &Self, then: &Self) -> Self {
        fn one<T: PartialEq + Clone>(now: &T, was: &T, then: &T) -> T {
            if now == was { then } else { now }.clone()
        }
        Self {
            theme: one(&self.theme, &was.theme, &then.theme),
            window_ground: one(&self.window_ground, &was.window_ground, &then.window_ground),
            font_family: one(&self.font_family, &was.font_family, &then.font_family),
            system_icons: one(&self.system_icons, &was.system_icons, &then.system_icons),
            system_fonts: one(&self.system_fonts, &was.system_fonts, &then.system_fonts),
            system_signs: one(&self.system_signs, &was.system_signs, &then.system_signs),
        }
    }

    fn put(self, settings: &mut Settings) {
        settings.theme = self.theme;
        settings.window_ground = self.window_ground;
        settings.font_family = self.font_family;
        settings.system_icons = self.system_icons;
        settings.system_fonts = self.system_fonts;
        settings.system_signs = self.system_signs;
    }
}

/// What was chosen for the settings that belong to the style, before it was.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    #[serde(flatten)]
    was: Choices,
    /// The theme that the style set in its place.
    gave: String,
}

impl Before {
    /// What the style set. `theme` is what it would set now, for a file that does not say.
    fn given(&self, theme: &str) -> Choices {
        Choices::of_the_style(if self.gave.is_empty() {
            theme
        } else {
            &self.gave
        })
    }
}

impl Settings {
    /// Turns the style of Windows 11 on or off. `theme` is the one that goes with it, light or
    /// dark as the one that is shown.
    pub fn set_windows_style(&mut self, on: bool, theme: &str) {
        // Told twice, it would keep its own choices as those from before.
        if self.windows_style == on {
            return;
        }
        let mut now = self.wanted(theme);
        self.windows_style = on;
        if on {
            self.before_windows = Some(Before {
                was: now,
                gave: theme.to_owned(),
            });
            now = Choices::of_the_style(theme);
        } else if self.before_windows.take().is_none() && now.theme == theme {
            // Somebody wrote the switch into the file by hand. The rest may be what they want.
            now.theme.clear();
        }
        now.put(self);
    }

    /// What was before the style, while it is on.
    fn before(&self) -> Option<&Before> {
        self.before_windows.as_ref().filter(|_| self.windows_style)
    }

    /// What the settings of the style are without it: what the style set and nobody has changed is as
    /// it was before.
    fn wanted(&self, theme: &str) -> Choices {
        let now = Choices::of(self);
        match self.before() {
            Some(before) => now.turned(&before.given(theme), &before.was),
            None => now,
        }
    }

    /// What these say on a system that has no such style: they come from one that has. That the style
    /// is on is still said, or it would be off for that system once these are written. `theme` is as
    /// in [`Settings::set_windows_style`].
    #[must_use]
    pub fn without_windows(&self, theme: &str) -> Self {
        let mut here = self.clone();
        self.wanted(theme).put(&mut here);
        here
    }

    /// What is written for these where `file` was read by [`Settings::without_windows`]: what is as
    /// it was then stays as it is in `file`, and what was chosen since counts on both systems.
    #[must_use]
    pub fn with_windows_of(&self, file: &Self, theme: &str) -> Self {
        let mut all = self.clone();
        if let Some(before) = file.before().filter(|_| self.windows_style) {
            let (shown, mine) = (file.wanted(theme), Choices::of(self));
            all.before_windows = Some(Before {
                was: mine.turned(&shown, &before.was),
                gave: before.gave.clone(),
            });
            mine.turned(&shown, &Choices::of(file)).put(&mut all);
        }
        all
    }

    /// The rule for two windows, of which one turns the style on or off while the other chooses
    /// something that belongs to it. `self` is what [`crate::shared::merged`] made of what both
    /// have, in which `mine` counts more. What the other chose is no less a choice than what was
    /// there before the style.
    pub(crate) fn with_choices_of(mut self, base: &Self, mine: &Self, theirs: &Self) -> Self {
        let there = Choices::of(theirs);
        match (&base.before_windows, &mut self.before_windows) {
            (Some(before), None) if base.windows_style && !mine.windows_style => {
                let went_back = before.given(&base.theme);
                let went_back = Choices::of(base).turned(&went_back, &before.was);
                let theirs = there.turned(&Choices::of(base), &Choices::of(mine));
                Choices::of(mine).turned(&went_back, &theirs).put(&mut self);
            }
            (None, Some(before)) if !base.windows_style && mine.windows_style => {
                before.was = before.was.turned(&Choices::of(base), &there);
            }
            _ => {}
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Known;
    use crate::shared::merged;
    use serde_json::{Value, json};
    use std::path::PathBuf;

    const THEME: &str = "WindowsDark";
    const OTHER: &str = "WindowsLight";

    fn chosen() -> Settings {
        let mut settings = Settings::default();
        settings.theme = "Nord".into();
        settings.follow_system_theme = false;
        settings.window_ground = WindowGround::Acrylic;
        settings.font_family = "Inter".into();
        settings.system_signs = true;
        settings.font_size = 14.0;
        settings
    }

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("maia-before-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn on_and_off_again_gives_every_setting_back() {
        for before in [Settings::default(), chosen()] {
            let mut settings = before.clone();
            settings.set_windows_style(true, THEME);
            assert_eq!(settings.theme, THEME);
            assert_eq!(settings.window_ground, WindowGround::Mica);
            assert!(settings.system_icons && settings.system_fonts && settings.system_signs);
            // Told twice, and for the other half: nothing has to be known of which it was.
            settings.set_windows_style(true, OTHER);
            settings.set_windows_style(false, OTHER);
            assert_eq!(settings, before);
            settings.set_windows_style(false, THEME);
            assert_eq!(settings, before);
        }
    }

    /// What a person does to the settings, by a name.
    type Choice = (&'static str, fn(&mut Settings));

    /// Something else for each setting that a person may choose while the style is on.
    const CHOSEN: [Choice; 8] = [
        ("theme", |it| {
            it.theme = "Dracula".into();
            it.follow_system_theme = !it.follow_system_theme;
        }),
        ("the other half", |it| it.theme = OTHER.into()),
        ("following", |it| {
            it.follow_system_theme = !it.follow_system_theme;
        }),
        ("ground", |it| it.window_ground = WindowGround::MicaAlt),
        ("font", |it| it.font_family = "Verdana".into()),
        ("icons", |it| it.system_icons = false),
        ("fonts", |it| it.system_fonts = false),
        ("signs", |it| it.system_signs = false),
    ];

    #[test]
    fn what_was_chosen_while_it_is_on_stays_and_only_that() {
        let folder = &folder("chosen");
        for (what, choose) in CHOSEN {
            let mut before = chosen();
            // So that each differs from what is chosen later.
            (before.system_icons, before.system_fonts) = (true, true);
            let mut settings = before.clone();
            settings.set_windows_style(true, THEME);
            choose(&mut settings);
            let mut there = before.clone();
            choose(&mut there);
            assert_ne!(there, before, "{what}");
            let mut again = settings.clone();
            settings.set_windows_style(false, THEME);
            assert_eq!(settings, there, "{what}");
            // The same from the disk.
            Known::<Settings>::load(folder)
                .write(folder, &again, |all| all)
                .unwrap();
            again = Settings::load(folder);
            again.set_windows_style(false, THEME);
            assert_eq!(again, there, "{what}");
            std::fs::remove_dir_all(folder).unwrap();
        }
    }

    #[test]
    fn what_another_window_chose_meanwhile_stays_too() {
        let folder = &folder("windows");
        let keep = |all| all;
        for (what, choose) in CHOSEN {
            for is_first in [true, false] {
                let before = chosen();
                let mut on = before.clone();
                on.set_windows_style(true, THEME);
                let known = Known::<Settings>::load(folder);
                let known = known.write(folder, &on, keep).unwrap();
                let mut off = on.clone();
                off.set_windows_style(false, THEME);
                let mut other = on.clone();
                choose(&mut other);
                let all = if is_first {
                    [&other, &off]
                } else {
                    [&off, &other]
                };
                // Neither has seen what the other did.
                for mine in all {
                    known.write(folder, mine, keep).unwrap();
                }
                let mut there = before;
                choose(&mut there);
                assert_eq!(Settings::load(folder), there, "{what} {is_first}");
                std::fs::remove_dir_all(folder).unwrap();
            }
        }
    }

    #[test]
    fn what_another_window_chose_just_before_it_is_turned_on_is_what_was_there() {
        let folder = &folder("before-on");
        let known = Known::<Settings>::load(folder);
        let known = known.write(folder, &chosen(), |all| all).unwrap();
        let mut other = chosen();
        other.theme = "Dracula".into();
        let mut on = chosen();
        on.set_windows_style(true, THEME);
        for mine in [&other, &on] {
            known.write(folder, mine, |all| all).unwrap();
        }
        let mut now = Settings::load(folder);
        assert!(now.windows_style && now.theme == THEME);
        now.set_windows_style(false, THEME);
        assert_eq!(now, other);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn elsewhere_it_is_as_if_it_were_off_and_the_file_is_as_it_was() {
        for (what, choose) in CHOSEN {
            let before = chosen();
            let mut file = before.clone();
            file.set_windows_style(true, THEME);
            let looks = |settings: &Settings| {
                let mut off = settings.clone();
                off.set_windows_style(false, THEME);
                off
            };
            let here = file.without_windows(THEME);
            assert_eq!(Choices::of(&here), Choices::of(&before));
            assert_eq!(
                here.with_windows_of(&file, THEME),
                file,
                "nothing is written"
            );
            // What is chosen here is seen here, after a restart, and where the file comes from.
            let mut now = here.clone();
            choose(&mut now);
            now.show_hidden = true;
            let written = now.with_windows_of(&file, THEME);
            assert!(written.windows_style && written.show_hidden);
            let again = written.without_windows(THEME);
            assert_eq!(Choices::of(&again), Choices::of(&now), "{what}");
            assert_eq!(looks(&written), looks(&now), "{what}");
            // What the style set and nobody has touched is still on there.
            let untouched = Choices::of(&now) == Choices::of(&here);
            assert_eq!(Choices::of(&written) == Choices::of(&file), untouched);
        }
    }

    /// The settings of the style by their names, each with what the style sets and with others.
    fn values() -> [(&'static str, Vec<Value>); 6] {
        [
            ("theme", vec![json!(THEME), json!("Nord"), json!("Dracula")]),
            (
                "window_ground",
                vec![json!("Mica"), json!("Solid"), json!("Acrylic")],
            ),
            (
                "font_family",
                vec![json!(""), json!("Inter"), json!("Verdana")],
            ),
            ("system_icons", vec![json!(true), json!(false)]),
            ("system_fonts", vec![json!(true), json!(false)]),
            ("system_signs", vec![json!(true), json!(false)]),
        ]
    }

    fn choose(settings: &mut Settings, name: &str, value: &Value) {
        let mut all = serde_json::to_value(&*settings).unwrap();
        all[name] = value.clone();
        *settings = serde_json::from_value(all).unwrap();
    }

    fn says(settings: &Settings, name: &str) -> Value {
        serde_json::to_value(settings).unwrap()[name].clone()
    }

    #[test]
    fn what_is_chosen_elsewhere_stays_chosen_when_something_else_is_written() {
        let folder = &folder("rounds");
        for (name, values) in values() {
            for (before, chosen) in (0..values.len())
                .flat_map(|before| (0..values.len()).map(move |chosen| (before, chosen)))
            {
                let what = format!("{name}: {before}, then {chosen}");
                let mut file = Settings::default();
                choose(&mut file, name, &values[before]);
                file.set_windows_style(true, THEME);
                let mut known = Known::<Settings>::load(folder);
                known = known.write(folder, &file, |all| all).unwrap();
                let mut here = known.value.without_windows(THEME);
                assert_eq!(says(&here, name), values[before], "{what}");
                choose(&mut here, name, &values[chosen]);
                // It is written, what the file says then is taken in, and so again for others.
                for round in 0..3 {
                    here.show_hidden = round == 1;
                    let wrote = here.with_windows_of(&known.value, THEME);
                    known = known.write(folder, &wrote, |all| all).unwrap();
                    let mine = here.with_windows_of(&wrote, THEME);
                    here = merged(&wrote, &mine, &known.value).without_windows(THEME);
                    assert_eq!(says(&here, name), values[chosen], "{what}, {round}");
                }
                let mut there = Settings::load(folder);
                assert!(there.windows_style);
                let on = if chosen == before {
                    &values[0]
                } else {
                    &values[chosen]
                };
                assert_eq!(says(&there, name), *on, "{what}");
                there.set_windows_style(false, THEME);
                assert_eq!(says(&there, name), values[chosen], "{what}");
                std::fs::remove_dir_all(folder).unwrap();
            }
        }
    }

    #[test]
    fn a_choice_that_is_what_the_style_sets_counts_elsewhere_too() {
        // Icons of the desktop turned on by hand, in a file in which the style has them on.
        let mut file = chosen();
        file.set_windows_style(true, THEME);
        let mut here = file.without_windows(THEME);
        assert!(!here.system_icons);
        here.system_icons = true;
        let written = here.with_windows_of(&file, THEME);
        assert!(written.without_windows(THEME).system_icons);
    }

    #[test]
    fn the_way_back_is_there_after_a_restart() {
        let folder = &folder("restart");
        let before = chosen();
        let known = Known::<Settings>::load(folder);
        let mut settings = before.clone();
        settings.set_windows_style(true, THEME);
        known.write(folder, &settings, |all| all).unwrap();
        let known = Known::<Settings>::load(folder);
        let mut settings = known.value.clone();
        assert!(settings.windows_style);
        settings.set_windows_style(false, THEME);
        assert_eq!(settings, before);
        known.write(folder, &settings, |all| all).unwrap();
        assert_eq!(Settings::load(folder), before);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_of_another_version_or_a_damaged_one_can_be_read() {
        let folder = &folder("damaged");
        std::fs::create_dir_all(folder).unwrap();
        let file = folder.join(Settings::FILE);
        let read = |text: &str| {
            std::fs::write(&file, text).unwrap();
            Settings::load(folder)
        };
        // One from before this was there.
        let old = read(r#"{"version":2,"theme":"Nord"}"#);
        assert!(!old.windows_style && old.command_bar && old.before_windows.is_none());
        // A later one kept more, and this one knows what it knows.
        let mut later = read(
            r#"{"version":2,"theme":"WindowsDark","windows_style":true,
            "before_windows":{"theme":"Nord","glow":3}}"#,
        );
        later.set_windows_style(false, THEME);
        assert_eq!(later.theme, "Nord");
        assert_eq!(later.window_ground, WindowGround::Solid);
        // What makes no sense costs only itself, there too.
        let mut damaged = read(
            r#"{"version":2,"theme":"WindowsDark","windows_style":true,"show_hidden":true,
            "window_ground":"Mica","system_icons":true,"system_fonts":true,"system_signs":true,
            "before_windows":{"theme":"Nord","window_ground":"Clouds","font_family":"Inter",
            "system_icons":7,"system_signs":true,"gave":"WindowsDark"}}"#,
        );
        assert!(damaged.show_hidden && damaged.windows_style);
        damaged.set_windows_style(false, THEME);
        assert_eq!(
            Choices::of(&damaged),
            Choices {
                theme: "Nord".into(),
                font_family: "Inter".into(),
                system_signs: true,
                ..Choices::default()
            }
        );
        // Written by hand: nothing is left of the theme of the style.
        for before in ["7", "null"] {
            let mut by_hand = read(&format!(
                r#"{{"version":2,"theme":"WindowsDark","windows_style":true,"font_family":"Inter",
                "before_windows":{before}}}"#
            ));
            assert!(by_hand.windows_style);
            by_hand.set_windows_style(false, THEME);
            let kept = (by_hand.theme.as_str(), by_hand.font_family.as_str());
            assert_eq!(kept, ("", "Inter"));
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
