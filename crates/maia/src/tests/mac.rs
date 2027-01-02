//! The style of macOS. A system that has it is played, so all of this runs everywhere.

mod begins;
mod behind;
mod full;
mod keys;
mod list;
mod opened;
mod path;
mod quick;
mod settings;
mod shade;
mod tiles;
mod turned;
mod under;

use super::Stage;

/// A window of `size` in the style of macOS, over these files.
fn styled(size: (f32, f32), files: &[&str]) -> Stage {
    let mut stage = Stage::sized(size, files);
    crate::scenes::manner::put_on_mac(stage.app(), maia_desktop::appearance::Scheme::Light, false);
    stage.rest();
    stage
}
