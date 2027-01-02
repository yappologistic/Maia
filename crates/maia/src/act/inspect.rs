//! Commands for the preview beside a list.

use maia_config::Command;
use rune::Tx;

use crate::app::App;

/// What the previews do themselves, each as far as it goes for its kind of file.
fn is_for_shows(command: Command) -> bool {
    matches!(
        command,
        Command::InspectorLineNumbers
            | Command::InspectorWrap
            | Command::InspectorSource
            | Command::InspectorBlame
            | Command::InspectorFollow
            | Command::InspectorMinimap
    )
}

impl App {
    pub(super) fn run_inspect(&mut self, command: Command, tx: &mut Tx) -> bool {
        if is_for_shows(command) {
            self.run_in_show(command, tx);
            return true;
        }
        match command {
            Command::FindInPreview => self.find_in_preview(),
            Command::EditInPreview => self.edit_in_preview(),
            Command::ViewPictures => {
                self.view_pictures();
            }
            Command::QuickLook => self.quick_look(),
            _ => return false,
        }
        true
    }

    pub(super) fn can_inspect(&self, command: Command) -> Option<bool> {
        if command == Command::FindInPreview {
            // Until it is open nobody knows what it will show.
            let is_open = self.panels.now().inspector;
            let show = self.inspect.show(self.panels.active());
            return Some(!is_open || show.is_none_or(|show| show.can(command)));
        }
        let show = self.inspect.show(self.panels.active());
        is_for_shows(command).then(|| show.is_some_and(|show| show.can(command)))
    }

    pub(super) fn on_inspect(&self, command: Command) -> Option<bool> {
        if !is_for_shows(command) {
            return None;
        }
        let show = self.inspect.show(self.panels.active())?;
        show.is_on(self, command)
    }
}
