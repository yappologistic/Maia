//! More windows. Each is a Maia of its own: one that fails takes nothing with it.

use std::path::PathBuf;

use maia_base::say;
use maia_base::tool::Tool;
use maia_config::Command;

use crate::app::App;
use crate::place;

/// Windows opened at once. More are a slip of the hand.
const MOST: usize = 10;

impl App {
    pub(super) fn run_windows(&mut self, command: Command) -> bool {
        match command {
            Command::NewWindow => {
                let home = self.engines.around.folders.home.clone();
                self.window_on(&[home]);
            }
            Command::OpenInNewWindow => {
                let places = self.places_chosen(MOST).into_iter();
                // A window on a file is one on its folder, with the file chosen.
                let mut places: Vec<PathBuf> = places
                    .map(|mut place| place.cursor.take().unwrap_or(place.path))
                    .collect();
                if places.is_empty() {
                    places.push(self.tab().path.clone());
                }
                self.window_on(&places);
            }
            Command::OpenTabInWindow => {
                let path = self.tab().path.clone();
                let panel = self.panels.active();
                let is_only = self.panels.count() == 1 && self.panels.now().tabs().len() == 1;
                self.window_on(&[path]);
                // The last tab stays: a window that closed for its copy would seem to jump.
                if !is_only {
                    let front = self.panels.now().front();
                    self.close_tab(panel, front);
                }
            }
            _ => return false,
        }
        true
    }

    /// Opens a window for each of `places`.
    pub fn window_on(&mut self, places: &[PathBuf]) {
        let places = places.to_vec();
        let program = self.engines.around.program.clone();
        self.launching.push(self.engines.errand(move || {
            let program = program?;
            let open = |path: &PathBuf| {
                let tool = Tool::program(program.starts())?.arg("--window");
                // Pages of Maia have no place on the disk, and are named as they are.
                let tool = if place::is_drawn(path) || path.is_absolute() {
                    tool.arg(path)
                } else {
                    tool
                };
                tool.launch()
            };
            let failed = places.iter().find_map(|path| open(path).err())?;
            Some(format!(
                "No window could be opened: {}",
                say::error(&failed)
            ))
        }));
    }

    /// Opens the person's terminal in `folder`.
    pub fn terminal_at(&mut self, folder: PathBuf) {
        let launcher = std::sync::Arc::clone(&self.engines.launcher);
        let failed = move || launcher.open_terminal(&folder, None).err();
        self.launching.push(self.engines.errand(failed));
    }
}
