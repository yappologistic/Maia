//! The style of Windows 11 as one choice, and the way back from it.
//!
//! It is a switch that sets several others: the theme, the ground of the window, the icons, the
//! fonts and the signs. Each of these stays a setting of its own. What they were before is kept in
//! the file with them, so that turning it off gives exactly that back, after a restart too.

use serde::{Deserialize, Serialize};

use crate::settings::{Settings, WindowGround};

/// What was chosen for the settings that belong to the style, before it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    theme: String,
    follow_system_theme: bool,
    window_ground: WindowGround,
    font_family: String,
    system_icons: bool,
    system_fonts: bool,
    system_signs: bool,
}

impl Default for Before {
    fn default() -> Self {
        Self::of(&Settings::default())
    }
}

impl Before {
    fn of(settings: &Settings) -> Self {
        Self {
            theme: settings.theme.clone(),
            follow_system_theme: settings.follow_system_theme,
            window_ground: settings.window_ground,
            font_family: settings.font_family.clone(),
            system_icons: settings.system_icons,
            system_fonts: settings.system_fonts,
            system_signs: settings.system_signs,
        }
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
        self.windows_style = on;
        if on {
            self.before_windows = Some(Before::of(self));
            theme.clone_into(&mut self.theme);
            self.window_ground = WindowGround::Mica;
            self.font_family.clear();
            self.system_icons = true;
            self.system_fonts = true;
            self.system_signs = true;
        } else if let Some(before) = self.before_windows.take() {
            self.theme = before.theme;
            self.follow_system_theme = before.follow_system_theme;
            self.window_ground = before.window_ground;
            self.font_family = before.font_family;
            self.system_icons = before.system_icons;
            self.system_fonts = before.system_fonts;
            self.system_signs = before.system_signs;
        } else if self.theme == theme {
            // Somebody wrote the switch into the file by hand. The rest may be what they want.
            self.theme.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Known;
    use std::path::PathBuf;

    const THEME: &str = "WindowsDark";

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
            // Told twice, and with choices of their own made meanwhile.
            settings.set_windows_style(true, THEME);
            settings.theme = "Dracula".into();
            settings.system_icons = false;
            settings.follow_system_theme = !settings.follow_system_theme;
            settings.set_windows_style(false, THEME);
            assert_eq!(settings, before);
            settings.set_windows_style(false, THEME);
            assert_eq!(settings, before);
        }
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
        // What makes no sense costs only itself: nothing is left of the theme of the style.
        let mut damaged = read(
            r#"{"version":2,"theme":"WindowsDark","windows_style":true,"show_hidden":true,
            "font_family":"Inter","before_windows":{"theme":7}}"#,
        );
        assert!(damaged.show_hidden && damaged.windows_style);
        damaged.set_windows_style(false, THEME);
        assert_eq!(
            (damaged.theme.as_str(), damaged.font_family.as_str()),
            ("", "Inter")
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
