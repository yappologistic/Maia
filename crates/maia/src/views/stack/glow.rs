//! The light behind the card that is out, in the colour of its picture.
//!
//! A faint gradient over a large area goes through a few dozen steps of eight bits and shows them
//! as rings. So the light is a disc with a little noise in how much it covers: the noise is there
//! before the screen rounds, and each step dissolves in grain too fine to see.

use rune::{Color, El, ImageFilter, Pixels};

use super::row::Row;
use crate::app::App;
use crate::inspect::thumbnail;
use crate::tab::Tab;

/// Pixels across the disc.
const ACROSS: u32 = 1024;
/// How far it reaches, for a card's side of 1.
const REACH: f32 = 1.5;

/// The disc, once it is made.
#[derive(Default)]
pub enum Glow {
    #[default]
    None,
    Coming,
    Here(Pixels),
}

impl App {
    /// Has the disc made, which is not done in a frame. Until then there is no light.
    pub(super) fn light_stack(&mut self) {
        if !matches!(self.views.stacks.glow, Glow::None) {
            return;
        }
        self.views.stacks.glow = Glow::Coming;
        self.later(disc, |app, disc, _| {
            app.views.stacks.glow = Glow::Here(disc);
        });
    }
}

/// The light for the item at `at` of `tab`, whose card is the one of `row` that is out.
pub fn glow(app: &App, tab: &Tab, at: usize, row: &Row) -> Option<El> {
    let Glow::Here(disc) = &app.views.stacks.glow else {
        return None;
    };
    let id = *tab.view.items.get(at)?;
    let picture = thumbnail(app, tab, id, &tab.item(id)?, row.side)?;
    let [red, green, blue] = picture.colours.tone?;
    let strength = if app.look.colors.dark { 0.3 } else { 0.2 };
    let far = row.side * REACH;
    let [x, y] = row.place(0).map(|at| at + row.side * 0.5 - far);
    Some(
        rune::el()
            .key("glow")
            .pin(Some(x), Some(y), None, None)
            .size(far * 2.0, far * 2.0)
            .pixels(disc)
            .image_filter(ImageFilter::Nearest)
            .pixels_tint(Color::srgb_u8(red, green, blue).alpha(strength))
            .inert()
            .a11y_hidden(),
    )
}

/// White, covering most in the middle and nothing at the rim.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture, and shares of a byte"
)]
fn disc() -> Pixels {
    const GRAIN: f32 = 8.0 / 255.0;
    let half = ACROSS as f32 / 2.0;
    let mut rgba = Vec::with_capacity((ACROSS * ACROSS * 4) as usize);
    for y in 0..ACROSS {
        for x in 0..ACROSS {
            let [x, y] = [x as f32, y as f32];
            let near = 1.0 - ((x + 0.5 - half).hypot(y + 0.5 - half) / half).min(1.0);
            let light = near * near * (3.0 - 2.0 * near);
            // Interleaved gradient noise: even, and without clumps.
            let noise = (52.982_918 * (0.067_110_56 * x + 0.005_837_15 * y).fract()).fract() - 0.5;
            // None where there is no light, or it would show how far the disc goes.
            let light = light + noise * GRAIN * (light / 0.03).min(1.0);
            let cover = (light.clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba.extend_from_slice(&[255, 255, 255, cover]);
        }
    }
    Pixels::from_rgba(ACROSS, ACROSS, rgba)
}
