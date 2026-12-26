//! macOS: commands are given with Command, which "Ctrl" stands for in all that is written. Some of
//! the keys that come of it belong to the system: Command with Tab, Space, H, M or a backtick, and
//! with Shift and a number, which takes pictures of the screen. Option with a letter types a sign.

use crate::Command;

pub(super) const CONTROL_APART: bool = true;

/// Commands with other keys than in the list.
pub(crate) const KEYS: &[(Command, &[&str])] = &[
    (Command::AddressBar, &["Ctrl+L", "Ctrl+Shift+G"]),
    (Command::Back, &["Ctrl+OpenBracket", "Alt+Left", "Mouse4"]),
    (
        Command::Forward,
        &["Ctrl+CloseBracket", "Alt+Right", "Mouse5"],
    ),
    (Command::Up, &["Ctrl+Up", "Alt+Up", "Backspace"]),
    (Command::Home, &["Ctrl+Shift+H", "Alt+Home"]),
    (Command::Refresh, &["Ctrl+R"]),
    (Command::Activate, &["Enter", "Ctrl+Down"]),
    (Command::OpenTerminal, &["Control+Shift+Backtick"]),
    (Command::SetMark, &["Control+M"]),
    (
        Command::NextTab,
        &["Control+Tab", "Ctrl+Shift+CloseBracket"],
    ),
    (
        Command::PrevTab,
        &["Control+Shift+Tab", "Ctrl+Shift+OpenBracket"],
    ),
    (Command::TerminalPanel, &["Control+Backtick"]),
    (Command::TypesFilter, &["Control+T"]),
    (Command::ToggleHidden, &["Ctrl+Shift+Period"]),
    (Command::ViewDetails, &["Control+1", "Ctrl+0"]),
    (Command::ViewTree, &["Control+2"]),
    (Command::ViewList, &["Control+3"]),
    (Command::ViewMedium, &["Control+4"]),
    (Command::ViewLarge, &["Control+5"]),
    (Command::ViewXL, &["Control+6"]),
    (Command::ViewColumns, &["Control+7"]),
    (Command::ViewStack, &["Control+8"]),
    (Command::OnlyChanged, &["Control+Shift+G"]),
    (Command::AddToShelf, &["Control+S"]),
    (Command::Trash, &["Ctrl+Backspace", "Delete"]),
    (
        Command::DeletePermanent,
        &["Ctrl+Alt+Backspace", "Shift+Delete"],
    ),
    (Command::ToggleSelection, &["Control+Space"]),
];
