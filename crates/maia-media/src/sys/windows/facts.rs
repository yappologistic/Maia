//! What films and music say about themselves, as the Explorer has it in its columns.

use std::path::Path;
use std::time::Duration;

use maia_base::own::pictures;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use crate::facts::Fact;

pub(crate) const CAN: bool = true;

const PATIENCE: Duration = Duration::from_secs(10);

pub(crate) fn read(path: &Path, _: &Tools, cancel: &Cancel) -> Fact {
    let said = pictures::said(path, PATIENCE, cancel).unwrap_or_default();
    Fact {
        duration: said.duration.filter(|duration| *duration > 0.0),
        size: said.size,
        ..Fact::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn the_system_knows_how_long_a_sound_is() {
        // Where Windows is only played it knows nothing.
        if maia_testkit::is_played() {
            return;
        }
        let folder = Folder::new();
        let sound = folder.file("a.wav", crate::sys::sound());
        let fact = read(&sound, &Tools::system(), &Cancel::new());
        assert!((fact.duration.unwrap() - 0.5).abs() < 0.05, "{fact:?}");
    }
}
