//! Waiting for what is on its way, for pictures and tests.

use std::thread;
use std::time::Duration;

use crate::app::App;
use crate::panel::Panel;

/// Something that never comes keeps nobody longer than this many looks,
const LOOKS: usize = 400;
/// with a while between two.
const WHILE: Duration = Duration::from_millis(5);

/// What is waited for, and whether it is there.
type Part = (&'static str, fn(&mut App) -> bool);

const PARTS: [Part; 11] = [
    ("the lists of tabs", |app| {
        let mut tabs = app.panels.iter().map(Panel::tab);
        !tabs.any(|tab| tab.is_busy() || tab.is_behind())
    }),
    ("a look at the places", |app| !app.sidebar.is_looking()),
    ("the first look at the drives", |app| {
        app.engines.devices.is_known()
    }),
    ("small pictures", |app| app.engines.pictures.is_idle()),
    // Folders are added up once it is known what they are on.
    ("the kinds of drives", |app| app.engines.drives.is_idle()),
    ("the sizes of folders", |app| app.engines.totals.is_idle()),
    ("git", |app| !app.git.is_busy()),
    ("the pages", App::pages_rest),
    ("news of the folders", |app| app.engines.watch.is_quiet()),
    ("the views", App::views_settled),
    ("the previews", App::inspect_settled),
];

impl App {
    /// Waits until everything that is on its way is there. Says what did not come.
    pub fn settle(&mut self) -> Option<&'static str> {
        let mut waits = None;
        for _ in 0..LOOKS {
            waits = self.on_its_way();
            if waits.is_none() {
                break;
            }
            thread::sleep(WHILE);
        }
        waits
    }

    /// Takes in what came, and says what has not yet.
    fn on_its_way(&mut self) -> Option<&'static str> {
        self.poll_watch();
        self.see_devices();
        self.sidebar.poll_marks();
        let (_, due) = self.poll_tabs();
        self.poll_astray();
        self.engines.totals.poll();
        self.poll_statuses();
        self.poll_pictures(self.engines.pictures.density());
        if due.is_some() {
            return Some("lists that are soon read again");
        }
        let part = PARTS.iter().find(|(_, is_there)| !is_there(self));
        part.map(|(what, _)| *what)
    }
}
