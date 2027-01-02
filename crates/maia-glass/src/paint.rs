//! Paints the places that [`crate::slot`] marks when Rune draws a frame of the window.

use rune::compose::{CacheTrim, CpuEffectSite, CpuPaintFrame, EffectCompositor, PaintFrame};
use rune::gpu::Device;
use rune::render::{EffectPhase, Instance, Kind, effect_mark};

use crate::card::{Begun, Card};
use crate::cpu::{Ground, Painter, Piece, Px, lit};
use crate::model::{Blur, Material, Rim, Tone, brightness};
use crate::scroll_edge::{Side, Veil};
use crate::slot::{MARK, Slot};

/// Draws the glass of a window. Give it to `App::effect_compositor`; without it a piece of glass
/// is the plain colour it falls back to.
///
/// It does nothing by itself: where no glass is on the window a frame is drawn as if it were not
/// there, and where nothing behind or about the glass changes nothing is painted again.
#[derive(Default)]
pub struct Painting {
    painter: Painter,
    card: Card,
    glass: bool,
    coming: Coming,
    /// Whether the last frame was all glass.
    whole: bool,
}

/// How glass takes the place of the plain colour that stood for it while the programs of the card
/// were made.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Coming {
    /// The next frame can be all glass.
    #[default]
    There,
    /// The last frame was plain.
    Plain,
    /// It has been coming since this moment.
    Since(f64),
}

/// How long that takes, in seconds.
const COMES: f64 = 0.2;

impl Coming {
    /// The share of glass over the plain colour in a frame at `now`.
    fn at(&mut self, now: f64) -> f32 {
        if *self == Self::Plain {
            *self = Self::Since(now);
        }
        let Self::Since(begun) = *self else {
            return 1.0;
        };
        let gone = (now - begun) / COMES;
        // Also where the clock is no number or went backwards
        if !(0.0..1.0).contains(&gone) {
            *self = Self::There;
            return 1.0;
        }
        #[expect(clippy::cast_possible_truncation, reason = "it is between 0 and 1")]
        let gone = gone as f32;
        gone * gone * (3.0 - 2.0 * gone)
    }
}

#[cfg(test)]
impl Painting {
    pub(crate) fn with(card: Card) -> Self {
        Self {
            card,
            ..Self::default()
        }
    }
}

/// More than this is given back as soon as a window rests.
const KEEP: usize = 24 << 20;

impl EffectCompositor for Painting {
    fn render(&mut self, frame: &mut PaintFrame<'_>) {
        self.glass = frame.effect_slots().any(|slot| slot.mark == MARK);
        if !self.glass {
            self.card.rest();
            self.coming = Coming::There;
            frame.prepare_ui();
            frame.draw_ui();
            return;
        }
        let card = &mut self.card;
        let (device, queue) = (frame.device, frame.queue);
        let clear = frame.clear_color();
        let formats = [frame.format, frame.ui.layer_format()];
        match card.begin(device, frame.device_key(), formats) {
            Begun::Ready => {}
            Begun::Waiting => {
                self.coming = Coming::Plain;
                plain(frame);
                return;
            }
            Begun::Refused => {
                self.coming = Coming::There;
                plain(frame);
                return;
            }
        }
        let share = self.coming.at(frame.clock());
        frame.prepare_ui();
        if share >= 1.0 && self.whole {
            frame.effects_unchanged();
        }
        self.whole = share >= 1.0;
        frame
            .ui
            .draw_with_backdrop(frame.encoder, frame.target, clear, &mut |phase, site| {
                if site.mark != MARK {
                    return;
                }
                let placed = Placed::of(site.instance, site.origin);
                match (phase, placed) {
                    (EffectPhase::Backdrop(encoder), Some(placed)) => {
                        card.soften((device, queue), encoder, site, &placed, share);
                    }
                    (EffectPhase::Draw(pass), Some(placed)) => {
                        card.paint((device, queue), pass, site, &placed, share);
                    }
                    // It has no size, or lies where no window is
                    (_, None) => {}
                }
            });
        card.finish();
        if card.missed() {
            self.coming = Coming::Plain;
        }
    }

    fn supports_cpu(&self) -> bool {
        true
    }

    fn render_cpu(&mut self, frame: &mut CpuPaintFrame<'_>) {
        self.glass = frame.effect_slots().any(|slot| slot.mark == MARK);
        // The same glass over the same ground is the same picture, which Rune may keep
        frame.effects_unchanged();
        self.coming = Coming::There;
        let painter = &mut self.painter;
        // What goes wrong is told by the frame itself
        let _painted = frame.draw_ui_with(&mut |site: &mut CpuEffectSite<'_>| {
            if site.mark != MARK || paint(painter, site).is_none() {
                site.paint_fallback();
            }
        });
    }

    fn trim_caches(&mut self, trim: CacheTrim) -> bool {
        if !self.glass
            || matches!(
                trim,
                CacheTrim::Rest { all: true } | CacheTrim::MemoryWarning { .. }
            )
            || self.painter.bytes() > KEEP
        {
            self.painter.clear();
            self.card.rest();
            return true;
        }
        false
    }

    fn release_gpu(&mut self) {
        self.card.clear();
    }

    fn summary(&mut self, _device: &Device) -> Option<String> {
        let why = self.card.failed()?;
        Some(format!("glass is plain, as the card refused it: {why}"))
    }

    /// Until the programs of the card are there, and while glass takes the place of the plain
    /// colour. Both end by themselves.
    fn animating(&self) -> bool {
        self.glass && self.coming != Coming::There
    }

    fn draws_own(&self) -> bool {
        self.glass
    }

    fn partial_frames(&self) -> bool {
        true
    }
}

/// Draws a frame with every piece of glass as the plain colour it falls back to. Rune has all that
/// this takes, so it works where nothing of our own does.
fn plain(frame: &mut PaintFrame<'_>) {
    let fallen = |instance: &Instance| {
        (instance.kind() == Some(Kind::Effect) && effect_mark(instance) == MARK)
            .then(|| instance.effect_fallback_rect())
            .flatten()
            .unwrap_or(*instance)
    };
    let all: Vec<Instance> = frame.instances().iter().map(fallen).collect();
    frame.prepare_ui_lists(&[&all]);
    let clear = frame.clear_color();
    frame.ui.draw(frame.encoder, frame.target, clear);
}

/// A piece of glass and where it lies in the picture that is drawn to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub piece: Piece,
    /// Its left top corner, in pixels.
    pub at: [i32; 2],
    /// The brightness behind a ground that lets light through.
    pub behind: f32,
}

impl Placed {
    /// What `instance` asks for in a picture that begins at `origin` in the window.
    pub(crate) fn of(instance: &Instance, origin: [f32; 2]) -> Option<Self> {
        let scale = instance.params[3];
        let scale = (scale.is_finite() && scale > 0.0).then_some(scale)?;
        let [left, top, wide, high] = instance.rect;
        let whole = |at: f32| {
            let at = at.round();
            #[expect(clippy::cast_possible_truncation, reason = "it is in the range")]
            let whole = at as i32;
            (at.abs() < 100_000.0).then_some(whole)
        };
        let [origin_x, origin_y] = origin;
        let (left, top) = (left - origin_x, top - origin_y);
        let (x0, mut y0) = (whole(left)?, whole(top)?);
        let (x1, mut y1) = (whole(left + wide)?, whole(top + high)?);
        let (material, behind) = match Slot::of(instance.uv) {
            Slot::Piece(look) => {
                let short = wide.min(high) / scale;
                (look.material(short), if look.dark { 0.12 } else { 0.96 })
            }
            Slot::Edge { ground, side, hard } => {
                #[expect(clippy::cast_precision_loss, reason = "a window is not that large")]
                let veil = Veil::new(ground, side, hard, (y1 - y0) as f32, scale);
                let tail = whole(veil.tail())?;
                match side {
                    Side::Top => y1 += tail,
                    Side::Bottom => y0 -= tail,
                }
                (under(veil), brightness(ground))
            }
        };
        let radii = instance.radii;
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let grown = (material.rim.beyond * scale).ceil();
        let more = whole(grown)?;
        let side = |from: i32, to: i32| usize::try_from(to - from + 2 * more).ok();
        // A corner without a radius stays one
        let radius = |r: f32| if r.is_finite() { r.abs() + grown } else { 0.0 };
        Some(Self {
            piece: Piece {
                width: side(x0, x1)?,
                height: side(y0, y1)?,
                radii: radii.map(radius),
                smooth: radii.iter().any(|r| *r < 0.0),
                grown,
                scale,
                material,
            },
            at: [x0 - more, y0 - more],
            behind,
        })
    }
}

/// Paints one place, or says that it cannot.
fn paint(painter: &mut Painter, site: &mut CpuEffectSite<'_>) -> Option<()> {
    let ground = site.backdrop?;
    let Placed { piece, at, behind } = Placed::of(site.instance, site.origin)?;
    let [x0, y0] = at;
    let whole = |side: usize| i32::try_from(side).ok();
    let (x1, y1) = (x0 + whole(piece.width)?, y0 + whole(piece.height)?);
    let [gx, gy, width, height] = ground.rect();
    let from = |at: u32| i32::try_from(at).ok();
    let seen = Ground {
        pixels: ground.pixels(),
        stride: ground.stride(),
        width: usize::try_from(width).ok()?,
        height: usize::try_from(height).ok()?,
        skip: [0; 2],
        at: [x0 - from(gx)?, y0 - from(gy)?],
    };
    let shape = painter.begin(piece, seen, behind)?;
    let [sx, sy, sw, sh] = site.scissor;
    let (left, right) = (x0.max(from(sx)?), x1.min(from(sx + sw)?));
    let (top, foot) = (y0.max(from(sy)?), y1.min(from(sy + sh)?));
    if left >= right {
        return Some(());
    }
    let columns = usize::try_from(left - x0).ok()?..usize::try_from(right - x0).ok()?;
    let skip = usize::try_from(left - from(sx)?).ok()? * 4;
    let opacity = site.opacity.clamp(0.0, 1.0);
    let mut clip = Vec::new();
    for y in top..foot {
        let line = painter.line(shape, usize::try_from(y - y0).ok()?);
        let (pixels, beside) = (
            line.pixels.get(columns.clone())?,
            line.beside.get(columns.clone())?,
        );
        let row = u32::try_from(y).ok()?;
        #[expect(clippy::cast_precision_loss, reason = "a window is not that large")]
        let place = |x: i32| {
            [
                site.origin[0] + x as f32 + 0.5,
                site.origin[1] + y as f32 + 0.5,
            ]
        };
        // What clips is round at its corners at most, so a line that is whole at both ends and
        // whole above and below is whole
        let clear = opacity >= 1.0
            && site.clip_alpha(place(left)) >= 1.0
            && site.clip_alpha(place(right - 1)) >= 1.0;
        clip.clear();
        if !clear {
            clip.extend((left..right).map(|x| site.clip_alpha(place(x)) * opacity));
        }
        let Some(out) = site.target.row_mut(row).and_then(|row| row.get_mut(skip..)) else {
            continue;
        };
        let shares = clip.iter().copied().chain(std::iter::repeat(1.0));
        let glass = pixels.iter().zip(beside).zip(shares);
        for (to, ((px, light), share)) in out.as_chunks_mut::<4>().0.iter_mut().zip(glass) {
            lay(to, *px, &piece.material.rim, *light, share);
        }
    }
    Some(())
}

/// Lays a pixel of glass over what is there, then the light `beside` the glass, and of both only
/// `share`.
pub(crate) fn lay(to: &mut Px, px: Px, rim: &Rim, beside: u8, share: f32) {
    let [b, g, r, cover] = px;
    if cover == 255 && share >= 1.0 {
        *to = px;
        return;
    }
    let over = [b, g, r, 255];
    if beside == 0 {
        mix(to, over, f32::from(cover) / 255.0 * share);
        return;
    }
    let mut both = *to;
    mix(&mut both, over, f32::from(cover) / 255.0);
    lit(&mut both, rim, beside);
    mix(to, both, share);
}

/// Brings `to` nearer to `other` by `share`.
fn mix(to: &mut Px, other: Px, share: f32) {
    for (to, c) in to.iter_mut().zip(other) {
        let mixed = f32::from(*to) + (f32::from(c) - f32::from(*to)) * share;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it lies between two bytes"
        )]
        let mixed = (mixed + 0.5) as u8;
        *to = mixed;
    }
}

/// The blur under `veil`. What the veil itself does is done for each row.
fn under(veil: Veil) -> Material {
    let flat = Material::plain([0.0; 4], [0.0; 4]);
    let [middle, wide] = veil.blur();
    Material {
        tone: Tone::grey(0.0, 1.0, 1.0, 0.0),
        blur: Blur {
            middle,
            wide,
            ..flat.blur
        },
        veil: Some(veil),
        ..flat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the clock says: the share is one of a whole, it grows with the time, and it is
    /// whole at the end of it.
    #[test]
    fn glass_comes_and_has_come() {
        let mut seed = 7_u64;
        let mut roll = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 40) as f64 / (1_u64 << 24) as f64
        };
        for _ in 0..1000 {
            let mut coming = Coming::Plain;
            let begun = roll() * 1e6;
            let (mut now, mut last) = (begun, 0.0);
            while now - begun < COMES {
                let share = coming.at(now);
                assert!((last..=1.0).contains(&share), "{share} after {last}");
                last = share;
                now += roll() * 0.05;
            }
            assert_eq!(coming.at(now), 1.0);
            assert_eq!(coming, Coming::There);
        }
        for now in [f64::NAN, f64::INFINITY, -1.0] {
            let mut coming = Coming::Since(0.0);
            assert_eq!((coming.at(now), coming), (1.0, Coming::There));
        }
    }
}
