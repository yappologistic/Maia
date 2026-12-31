//! The colours of what stands in a row that is selected.

use crate::{Colors, READABLE, readable};

impl Colors {
    /// The same for all that stands on the ground of what is selected, where that is as loud as
    /// the letters are elsewhere: every ink can be read there.
    #[must_use]
    pub fn on_chosen(&self) -> Self {
        let ground = self.selected;
        let light = self.on_selected.luminance() > ground.luminance();
        let written = |ink| readable(ink, &[ground], READABLE, light);
        Self {
            dark: light,
            desk: ground,
            sheet: ground,
            raised: ground,
            hover: self.on_selected.alpha(0.12),
            press: self.on_selected.alpha(0.2),
            ink: self.on_selected,
            quiet: self.quiet_on_selected,
            faint: self.quiet_on_selected,
            accent_text: self.found_on_selected,
            danger: written(self.danger),
            warn: written(self.warn),
            good: written(self.good),
            ..*self
        }
    }
}
