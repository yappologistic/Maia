//! How the window looks: the theme that is chosen, the one that is tried, and the size of it all.

use std::rc::Rc;

use maia_config::Settings;
use maia_desktop::appearance::Scheme;
use maia_theme::Theme;
use maia_ui::Look;
use rune::Tx;

use crate::app::App;

/// The fonts for words and for code that come with Maia.
pub const FAMILIES: (&str, &str) = ("Google Sans Flex", "JetBrains Mono");

/// The fonts that words are looked for in: the one called `own`, then Maia's for the signs that
/// one does not have, or when nobody has it.
fn families(own: &str) -> String {
    let clean = |letter: &char| !letter.is_control() && !matches!(letter, '"' | '\'' | ',' | '\\');
    let own: String = own.trim().chars().filter(clean).take(NAME).collect();
    if own.is_empty() {
        FAMILIES.0.to_owned()
    } else {
        format!("\"{own}\", {}", FAMILIES.0)
    }
}

/// Letters of the name of a font. None has one half as long.
const NAME: usize = 128;

impl App {
    /// The theme that is chosen, as it is shown now.
    pub fn theme(&self) -> &'static Theme {
        theme(&self.settings, self.dark)
    }

    /// Shows the window in `theme` until it is asked for another; `None` goes back to the one
    /// that is chosen.
    pub fn try_theme(&mut self, theme: Option<&Theme>) {
        let theme = theme.unwrap_or_else(|| self.theme());
        self.look = Rc::new(dress_in(&self.settings, theme));
    }

    /// The desktop is dark, or light. True when the window was not.
    pub fn desktop_is(&mut self, dark: bool) -> bool {
        if self.dark == dark {
            return false;
        }
        self.dark = dark;
        self.look = Rc::new(dress(&self.settings, dark));
        true
    }

    /// Draws words in the font that is set.
    pub(crate) fn poll_font(&mut self, tx: &mut Tx) {
        if self.font != self.settings.font_family {
            self.font.clone_from(&self.settings.font_family);
            tx.set_font_families(families(&self.font), FAMILIES.1);
        }
    }

    pub(crate) fn poll_appearance(&mut self) -> bool {
        let scheme = self.engines.appearance.as_ref().map(|it| it.get().scheme);
        scheme.is_some_and(|scheme| self.desktop_is(scheme == Some(Scheme::Dark)))
    }

    /// How much larger than usual the window is drawn.
    pub fn zoom(&self) -> f32 {
        // The size of the font as people set it: 12 is as drawn.
        (self.settings.font_size / 12.0).clamp(0.6, 2.5)
    }
}

fn theme(settings: &Settings, dark: bool) -> &'static Theme {
    if settings.follow_system_theme {
        maia_theme::following(&settings.theme, dark)
    } else {
        maia_theme::by_id(&settings.theme)
    }
}

/// How the window looks with `settings` on a desktop that is `dark` or not.
pub fn dress(settings: &Settings, dark: bool) -> Look {
    dress_in(settings, theme(settings, dark))
}

fn dress_in(settings: &Settings, theme: &Theme) -> Look {
    let mut colors = theme.colors();
    if !settings.syntax_theme {
        colors.code = theme.plain_code();
    }
    Look {
        round: settings.round_corners,
        still: !settings.animations,
        tooltips: settings.tooltips,
        grounded: settings.rect_buttons,
        room: settings.spacing.clamp(0.7, 1.8),
        ..Look::new(colors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_is_one_name_whatever_is_written() {
        assert_eq!(families(" "), "Google Sans Flex");
        assert_eq!(families("Inter"), "\"Inter\", Google Sans Flex");
        assert_eq!(
            families("a\", serif,\n b"),
            "\"a serif b\", Google Sans Flex"
        );
    }
}
