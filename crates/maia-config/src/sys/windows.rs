//! Windows: F5 reads a folder again and F6 goes on to the next panel, as in other programs.
//! What has these keys elsewhere, copying and moving to another folder, has them with Alt.

use crate::Command;

pub(super) const CONTROL_APART: bool = false;

/// Commands with other keys than in the list.
pub(crate) const KEYS: &[(Command, &[&str])] = &[
    (Command::Refresh, &["F5", "Ctrl+R", "Alt+R"]),
    (Command::FocusNextPanel, &["F6", "Tab"]),
    (Command::FocusPrevPanel, &["Shift+F6", "Shift+Tab"]),
    (Command::CopyToOther, &["Alt+F5"]),
    (Command::MoveToOther, &["Alt+F6"]),
    (Command::CopyTo, &["Alt+Shift+F5"]),
    (Command::MoveTo, &["Alt+Shift+F6"]),
];
