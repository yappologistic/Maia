//! Paints the places that [`crate::slot`] marks when Rune draws a frame of the window.

use rune::compose::{CacheTrim, CpuEffectSite, CpuPaintFrame, EffectCompositor, PaintFrame};

use crate::cpu::{Ground, Painter, Piece, Px};
use crate::model::{Blur, Material, Rim, Tone, brightness};
use crate::slot::{MARK, Slot};

/// Draws the glass of a window. Give it to `App::effect_compositor`; without it a piece of glass
/// is the plain colour it falls back to.
///
/// It does nothing by itself: where no glass is on the window a frame is drawn as if it were not
/// there, and where nothing behind or about the glass changes nothing is painted again.
#[derive(Default)]
pub struct Painting {
    painter: Painter,
    glass: bool,
}

/// More than this is given back as soon as a window rests.
const KEEP: usize = 24 << 20;

impl EffectCompositor for Painting {
    fn render(&mut self, frame: &mut PaintFrame<'_>) {
        frame.prepare_ui();
        frame.draw_ui();
    }

    fn supports_cpu(&self) -> bool {
        true
    }

    fn render_cpu(&mut self, frame: &mut CpuPaintFrame<'_>) {
        self.glass = frame.effect_slots().any(|slot| slot.mark == MARK);
        // The same glass over the same ground is the same picture, which Rune may keep
        frame.effects_unchanged();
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
            return true;
        }
        false
    }

    fn draws_own(&self) -> bool {
        self.glass
    }

    fn partial_frames(&self) -> bool {
        true
    }
}

/// Paints one place, or says that it cannot.
fn paint(painter: &mut Painter, site: &mut CpuEffectSite<'_>) -> Option<()> {
    let ground = site.backdrop?;
    let scale = (site.scale.is_finite() && site.scale > 0.0).then_some(site.scale)?;
    let [left, top, wide, high] = site.instance.rect;
    let whole = |at: f32| {
        let at = at.round();
        #[expect(clippy::cast_possible_truncation, reason = "it is in the range")]
        let whole = at as i32;
        (at.abs() < 100_000.0).then_some(whole)
    };
    let [origin_x, origin_y] = site.origin;
    let (left, top) = (left - origin_x, top - origin_y);
    let (x0, y0) = (whole(left)?, whole(top)?);
    let (x1, y1) = (whole(left + wide)?, whole(top + high)?);
    let radii = site.instance.radii;
    let slot = Slot::of(site.data);
    let (material, behind) = match slot {
        Slot::Piece(look) => {
            let short = wide.min(high) / scale;
            (look.material(short), if look.dark { 0.12 } else { 0.96 })
        }
        Slot::Edge { ground, share } => (veil(ground, share), brightness(ground)),
    };
    let piece = Piece {
        width: usize::try_from(x1 - x0).ok()?,
        height: usize::try_from(y1 - y0).ok()?,
        radii: radii.map(|r| if r.is_finite() { r.abs() } else { 0.0 }),
        smooth: radii.iter().any(|r| *r < 0.0),
        scale,
        material,
    };
    let [gx, gy, width, height] = ground.rect();
    let from = |at: u32| i32::try_from(at).ok();
    let seen = Ground {
        pixels: ground.pixels(),
        stride: ground.stride(),
        width: usize::try_from(width).ok()?,
        height: usize::try_from(height).ok()?,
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
        let line = line.get(columns.clone())?;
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
        for ((to, px), share) in out.as_chunks_mut::<4>().0.iter_mut().zip(line).zip(shares) {
            lay(to, *px, share);
        }
    }
    Some(())
}

/// Lays a pixel of glass over what is there.
fn lay(to: &mut Px, px: Px, share: f32) {
    let [b, g, r, cover] = px;
    if cover == 255 && share >= 1.0 {
        *to = px;
        return;
    }
    let cover = f32::from(cover) / 255.0 * share;
    let over = [b, g, r, 255];
    for (to, c) in to.iter_mut().zip(over) {
        let mixed = f32::from(*to) + (f32::from(c) - f32::from(*to)) * cover;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it lies between two bytes"
        )]
        let mixed = (mixed + 0.5) as u8;
        *to = mixed;
    }
}

/// What a bar lays over the content that goes under it: a blur, and most of the ground's colour.
fn veil(ground: [f32; 3], share: f32) -> Material {
    let through = 1.0 - share;
    Material {
        tone: Tone {
            level: ground.map(|c| c * share),
            ..Tone::grey(0.0, through, through, 0.0)
        },
        rim: Rim {
            level: 0.0,
            slope: 0.0,
            chroma: 0.0,
            share: 0.0,
            around: true,
        },
        blur: Blur {
            middle: 8.0,
            wide: 8.0,
            sharp: [0.0; 2],
            strength: 0.0,
            far: 0.0,
        },
        lens_depth: 0.0,
        lens_reach: 0.0,
        oval: 0.0,
    }
}
