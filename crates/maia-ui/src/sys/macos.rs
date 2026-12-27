//! macOS: the signs that its keyboards and menus have.

/// Keys that are written another way than they are called.
pub(crate) const CAPS: &[(&str, &str)] = &[
    ("Ctrl", "⌘"),
    ("Control", "⌃"),
    ("Alt", "⌥"),
    ("Shift", "⇧"),
    ("Enter", "↩"),
    ("Backspace", "⌫"),
    ("Delete", "⌦"),
    ("Del", "⌦"),
    ("Escape", "⎋"),
    ("Esc", "⎋"),
    ("Tab", "⇥"),
    ("Left", "←"),
    ("Right", "→"),
    ("Up", "↑"),
    ("Down", "↓"),
    ("Home", "↖"),
    ("End", "↘"),
    ("PageUp", "⇞"),
    ("PageDown", "⇟"),
];
/// Between keys that are held together.
pub(crate) const TOGETHER: &str = "";
