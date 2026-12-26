//! The search by meaning of the window: it runs while the setting is on, whether or not anyone
//! is searching, so that the files are read by the time they are asked for.

use std::path::Path;
use std::sync::Arc;

use maia_find::meaning::{self, Local, Meaning, Phase, Settings, Shrink, Shrunk};
use maia_media::picture;

use crate::app::App;

/// What finding things keeps while no sheet is open.
#[derive(Default)]
pub struct Kept {
    meaning: Option<Meaning>,
    /// The settings it was started with.
    made_for: Option<(String, bool)>,
    /// How it stood when it was last looked at.
    phase: Option<(Phase, usize, usize)>,
    /// Where Ollama is, when that is not to be found out.
    pub ollama: Option<Local>,
    /// What was searched for in code last.
    pub code: Option<(maia_find::code::Query, bool)>,
    /// Whether the space used is shown as a map.
    pub space_as_map: bool,
    /// A tag that is being changed on every file.
    pub(in crate::find) tag: Option<crate::find::tags::Work>,
}

impl App {
    /// The engine, while the person wants it.
    pub(in crate::find) fn meaning(&self) -> Option<&Meaning> {
        self.find.meaning.as_ref()
    }

    pub(super) fn meaning_mut(&mut self) -> Option<&mut Meaning> {
        self.find.meaning.as_mut()
    }

    /// Whether it stands otherwise than when this was last asked.
    pub(super) fn meaning_moved(&mut self) -> bool {
        let now = self
            .meaning()
            .map(|engine| (engine.phase(), engine.index().files(), engine.waiting()));
        let moved = now != self.find.phase;
        self.find.phase = now;
        moved
    }

    /// Starts and stops it as the settings say.
    pub(crate) fn follow_meaning(&mut self) {
        let settings = &self.settings;
        let wanted = settings.semantic_search.then_some((
            settings.semantic_folders.as_str(),
            settings.semantic_pictures,
        ));
        let now = self.find.made_for.as_ref();
        if wanted == now.map(|(folders, pictures)| (folders.as_str(), *pictures)) {
            return;
        }
        let made_for = wanted.map(|(folders, pictures)| (folders.to_owned(), pictures));
        let around = &self.engines.around;
        // The one before has to let go of the index first.
        self.find.meaning = None;
        self.find.meaning = made_for.as_ref().map(|(folders, pictures)| {
            let settings = Settings {
                folders: meaning::folders(folders, &around.folders.home),
                pictures: pictures.then(|| Arc::new(shrink) as Shrink),
                on_battery: Arc::new(|| on_battery(Path::new("/sys/class/power_supply"))),
                ollama: self.find.ollama.unwrap_or_else(ollama),
                index: around.state.join("meaning"),
                home: around.folders.home.clone(),
                tools: around.tools.clone(),
            };
            Meaning::start(settings, self.engines.bell.wake())
        });
        self.find.made_for = made_for;
    }
}

/// Where the person's Ollama listens.
fn ollama() -> Local {
    let told = std::env::var("OLLAMA_HOST").ok();
    told.and_then(|told| Local::parse(&told))
        .unwrap_or_default()
}

/// A picture as the model gets it.
fn shrink(path: &Path, most: u32) -> Option<Shrunk> {
    let picture = picture::load(path, most)?;
    let [width, height] = picture.size;
    Some(Shrunk {
        bytes: picture::encode_png(&picture.pixels, &[])?,
        width,
        height,
    })
}

/// Whether a battery is being drained. A desktop has none, and a laptop on its charger fills it.
fn on_battery(supplies: &Path) -> bool {
    let supplies = std::fs::read_dir(supplies).into_iter().flatten().flatten();
    supplies.into_iter().any(|supply| {
        let is = |file: &str, what: &str| {
            std::fs::read_to_string(supply.path().join(file)).is_ok_and(|text| text.trim() == what)
        };
        is("type", "Battery") && is("status", "Discharging")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_testkit::TempFolder;

    #[test]
    fn only_a_battery_that_drains_counts() {
        let folder = TempFolder::new();
        let supply = |name: &str, kind: &str, status: &str| {
            let at = folder.path().join(name);
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("type"), format!("{kind}\n")).unwrap();
            std::fs::write(at.join("status"), format!("{status}\n")).unwrap();
        };
        assert!(!on_battery(folder.path()), "a desktop");
        supply("AC", "Mains", "Discharging");
        supply("BAT0", "Battery", "Charging");
        assert!(!on_battery(folder.path()));
        supply("BAT0", "Battery", "Discharging");
        assert!(on_battery(folder.path()));
    }
}
