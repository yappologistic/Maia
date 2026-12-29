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

    /// Each as it is in `then` where here it is as in `was`, and as in `otherwise` where it is not.
    fn picked(&self, was: &Self, then: &Self, otherwise: &Self) -> Self {
        fn one<T: PartialEq + Clone>([now, was, then, otherwise]: [&T; 4]) -> T {
            if now == was { then } else { otherwise }.clone()
        }
        let all = [self, was, then, otherwise];
        Self {
            theme: one(all.map(|it| &it.theme)),
            window_ground: one(all.map(|it| &it.window_ground)),
            font_family: one(all.map(|it| &it.font_family)),
            system_icons: one(all.map(|it| &it.system_icons)),
            system_fonts: one(all.map(|it| &it.system_fonts)),
            system_signs: one(all.map(|it| &it.system_signs)),
        }
    }

    /// The same, but each that is as in `was` as it is in `then`.
    fn turned(&self, was: &Self, then: &Self) -> Self {
        self.picked(was, then, self)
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

    /// The rule for two windows, for `self` that [`crate::shared::merged`] made of what both have:
    /// each setting of the style is what the last choice for it says, that of `mine` before that of
    /// `theirs`. As long as nobody chose something else for it with the style on, the setting is as
    /// the style has it, and that choice is what was there before.
    pub(crate) fn with_choices_of(mut self, base: &Self, mine: &Self, theirs: &Self) -> Self {
        // For a file that does not say which theme the style set.
        let theme = if base.windows_style { base } else { &self }.theme.clone();
        let style = |of: &Self| {
            let before = of.before_windows.as_ref();
            before.map_or_else(|| Choices::of_the_style(&theme), |it| it.given(&theme))
        };
        let given = style(&self);
        // What each shows with the style on. One that has it off has no say in that.
        let seen = |of: &Self, otherwise: &Choices| {
            if of.windows_style {
                Choices::of(of).turned(&style(of), &given)
            } else {
                otherwise.clone()
            }
        };
        let there = seen(base, &given);
        let own = seen(mine, &there);
        // The last choice of each. In a file whose switch somebody wrote by hand, turning the style
        // off takes its theme away. That is no choice of another.
        let (was, new, other) = (
            base.wanted(&theme),
            mine.wanted(&theme),
            theirs.wanted(&theme),
        );
        let mut chosen = new.clone();
        if base.windows_style && base.before_windows.is_none() && chosen.theme.is_empty() {
            chosen.theme.clone_from(&was.theme);
        }
        let last = chosen.picked(&was, &other.turned(&was, &new), &new);
        // One that was made with the style on counts too where it is just what was there before.
        let last = own.picked(&given, &last, &own.picked(&there, &last, &new));
        if !self.windows_style {
            self.before_windows = None;
            last.put(&mut self);
            return self;
        }
        // Without it somebody wrote the switch into the file by hand, and nothing can go back.
        let Some(gave) = self.before_windows.take().map(|before| before.gave) else {
            return self;
        };
        let now = own.turned(&there, &seen(theirs, &there));
        let now = now.picked(&given, &given, &last);
        // Under a choice that can be seen there is still what was before the style, for when that
        // choice is taken back.
        let was = |of: &Self| {
            let before = of.before();
            before.map_or_else(|| Choices::of(of), |it| it.was.clone())
        };
        let was = was(mine).turned(&was(base), &was(theirs));
        let was = now.picked(&given, &last, &was);
        now.put(&mut self);
        self.before_windows = Some(Before { was, gave });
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

    /// What a window does with one setting, which goes by the place of its value.
    #[derive(Clone, Copy, Debug)]
    enum Deed {
        Turn,
        Choose(usize),
    }

    /// What such a window has: whether the style is on, and the setting now and before it was.
    #[derive(Clone, Copy, Debug)]
    struct Has {
        on: bool,
        now: usize,
        before: usize,
    }

    impl Has {
        fn done(mut self, deeds: &[Deed]) -> Self {
            for deed in deeds {
                match deed {
                    Deed::Choose(value) => self.now = *value,
                    Deed::Turn if self.on => (self.on, self.now) = (false, self.wants()),
                    Deed::Turn => (self.on, self.before, self.now) = (true, self.now, 0),
                }
            }
            self
        }

        /// Whether that was chosen since there was `base`.
        fn is_new(self, base: Self) -> bool {
            let is_seen = self.on && self.now != 0 && !(base.on && self.now == base.now);
            is_seen || self.wants() != base.wants()
        }

        /// What was there before the style, or would be if it were turned on.
        fn under(self) -> usize {
            if self.on { self.before } else { self.now }
        }

        /// What is there once the style is off.
        fn wants(self) -> usize {
            if self.on && self.now == 0 {
                self.before
            } else {
                self.now
            }
        }
    }

    /// All that a window may do in the moment before it hears of another, with `count` values.
    fn all_deeds(count: usize) -> Vec<Vec<Deed>> {
        let mut all = vec![vec![], vec![Deed::Turn], vec![Deed::Turn, Deed::Turn]];
        for value in (0..count).map(Deed::Choose) {
            all.extend([
                vec![value],
                vec![value, Deed::Turn],
                vec![Deed::Turn, value],
            ]);
        }
        all
    }

    /// The rule: each setting is what the last choice for it says, mine before theirs, and only
    /// hidden by what the style has as long as that is on and nobody chose while it was on. When a
    /// choice that can be seen is taken back, it is as it was before the style.
    #[test]
    fn two_windows_lose_no_choice_whatever_they_do() {
        for (name, values) in values() {
            let count = values.len();
            let starts = (0..count).flat_map(|before| {
                let off = (false, before, before);
                std::iter::once(off).chain((0..count).map(move |now| (true, now, before)))
            });
            for (on, now, before) in starts {
                let has = Has { on, now, before };
                let mut base = Settings::default();
                choose(&mut base, name, &values[before]);
                base.set_windows_style(on, THEME);
                choose(&mut base, name, &values[now]);
                let done = all_deeds(count).into_iter().map(|deeds| {
                    let mut all = base.clone();
                    for deed in &deeds {
                        match deed {
                            Deed::Turn => all.set_windows_style(!all.windows_style, THEME),
                            Deed::Choose(value) => choose(&mut all, name, &values[*value]),
                        }
                    }
                    (has.done(&deeds), all, deeds)
                });
                let done: Vec<_> = done.collect();
                for (mine, ours, first) in &done {
                    for (theirs, others, second) in &done {
                        // Each did something else besides, or there would be nothing to put together.
                        let (mut ours, mut others) = (ours.clone(), others.clone());
                        ours.show_hidden = !base.show_hidden;
                        others.show_ext = !base.show_ext;
                        let mut all = merged(&base, &ours, &others);
                        assert_eq!(all.show_hidden, ours.show_hidden);
                        assert_eq!(all.show_ext, others.show_ext);
                        let what = format!("{name}: {has:?}, {first:?} and {second:?}");
                        // The new one of `of` in mine, else that in theirs, else what was there.
                        let last = |of: &dyn Fn(Has) -> usize| {
                            let all = [of(*mine), of(*theirs)];
                            let new = all.into_iter().find(|one| *one != of(has));
                            new.unwrap_or(of(has))
                        };
                        let on = last(&|it| it.on.into()) == 1;
                        let who = if mine.is_new(has) { mine } else { theirs };
                        let wanted = who.wants();
                        // One that has the style off says nothing of how it looks with it.
                        let is_hidden = on
                            && 0 == last(&|it| match (it.on, has.on) {
                                (true, _) => it.now,
                                (false, true) => has.now,
                                (false, false) => 0,
                            });
                        let seen = if is_hidden { 0 } else { wanted };
                        assert_eq!(all.windows_style, on, "{what}");
                        assert_eq!(all.before_windows.is_some(), on, "{what}");
                        assert_eq!(says(&all, name), values[seen], "{what}");
                        let mut back = all.clone();
                        all.set_windows_style(false, THEME);
                        assert_eq!(says(&all, name), values[wanted], "{what}");
                        if seen != 0 && on {
                            choose(&mut back, name, &values[0]);
                            back.set_windows_style(false, THEME);
                            let under = last(&|it| it.under());
                            assert_eq!(says(&back, name), values[under], "{what}, taken back");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn what_was_written_by_hand_is_no_trouble_for_two_windows() {
        // It is not said which theme the style set.
        let mut base = Settings::default();
        base.theme = "Nord".into();
        base.set_windows_style(true, THEME);
        base.before_windows.as_mut().unwrap().gave.clear();
        let (mut mine, mut theirs) = (base.clone(), base.clone());
        mine.show_hidden = true;
        theirs.show_ext = false;
        let mut all = merged(&base, &mine, &theirs);
        assert_eq!(all.theme, THEME);
        all.set_windows_style(false, THEME);
        assert_eq!(all.theme, "Nord");
        for (one, other) in [(&mine, &theirs), (&theirs, &mine)] {
            let mut chose = one.clone();
            chose.theme = "Dracula".into();
            for (mine, theirs) in [(&chose, other), (other, &chose)] {
                let mut all = merged(&base, mine, theirs);
                assert_eq!(all.theme, "Dracula");
                all.set_windows_style(false, THEME);
                assert_eq!(all.theme, "Dracula");
            }
        }
        // Only the switch was written.
        let mut base = Settings::default();
        base.windows_style = true;
        base.theme = THEME.into();
        // That one turned it off, or off and on, is no choice of a theme, whatever that is.
        for (theme, left) in [(THEME, ""), ("Nord", "Nord")] {
            base.theme = theme.into();
            let mut off = base.clone();
            off.set_windows_style(false, THEME);
            let mut again = off.clone();
            again.set_windows_style(true, THEME);
            let (mut font, mut chose) = (base.clone(), base.clone());
            font.font_family = "Verdana".into();
            chose.theme = "Dracula".into();
            for turned in [&off, &again] {
                for (other, wanted) in [(&font, left), (&chose, "Dracula")] {
                    for (mine, theirs) in [(turned, other), (other, turned)] {
                        let mut all = merged(&base, mine, theirs);
                        let what = format!("{theme}, then {wanted}, {}", all.windows_style);
                        assert_eq!(all.windows_style, turned.windows_style, "{what}");
                        if wanted == "Dracula" {
                            assert_eq!(all.theme, wanted, "{what}");
                        }
                        all.set_windows_style(false, THEME);
                        assert_eq!(all.theme, wanted, "{what}");
                        assert_eq!(all.font_family, other.font_family, "{what}");
                    }
                }
            }
        }
        base.theme = THEME.into();
        let (mut mine, mut theirs) = (base.clone(), base.clone());
        mine.font_family = "Verdana".into();
        theirs.set_windows_style(false, THEME);
        theirs.set_windows_style(true, THEME);
        for all in [merged(&base, &mine, &theirs), merged(&base, &theirs, &mine)] {
            assert_eq!(
                (all.font_family.as_str(), all.theme.as_str()),
                ("Verdana", THEME)
            );
        }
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
        let aside = std::fs::read_to_string(folder.join("config.json.bak")).unwrap();
        assert!(aside.contains("Clouds"), "what was not understood is kept");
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
