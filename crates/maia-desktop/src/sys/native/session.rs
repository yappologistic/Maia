use crate::place::{Display, Session};

/// There is one desktop, and one way to show windows.
pub(crate) fn current() -> Session {
    Session {
        desktops: Vec::new(),
        display: Display::System,
        display_name: String::new(),
        bus: None,
        system_bus: String::new(),
        terminal: None,
        languages: Vec::new(),
    }
}
