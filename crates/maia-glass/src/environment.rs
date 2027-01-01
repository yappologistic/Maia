//! What glass has to know of the window and the system around it.

/// What decides how glass looks besides what it is: the appearance, and the switches for
/// accessibility in the settings of the system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Environment {
    /// Whether the window is dark.
    pub dark: bool,
    /// Whether the window is the one being worked in. Glass steps back in the others.
    pub active: bool,
    /// "Reduce transparency": glass is as bright whatever is behind it, and has a tint of that at
    /// most.
    pub reduce_transparency: bool,
    /// "Increase contrast": little of what is behind glass is seen, and it has a line around it.
    pub increase_contrast: bool,
    /// "Reduce motion": glass changes at once when it is pressed or a pointer comes over it.
    pub reduce_motion: bool,
    /// How strong the glass is, from 0, where it is a solid colour, to 1, as macOS has it.
    /// Where less transparency is wanted it does not count.
    pub strength: f32,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            dark: false,
            active: true,
            reduce_transparency: false,
            increase_contrast: false,
            reduce_motion: false,
            strength: 1.0,
        }
    }
}
