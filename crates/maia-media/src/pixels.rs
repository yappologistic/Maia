//! A picture in memory, the way the interface takes one.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Bytes of one pixel.
pub(crate) const PIXEL: usize = 4;

/// A number that no other picture of this program has: textures are known by it.
pub fn number() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// Pixels as red, green, blue and alpha, one byte each, rows from the top without gaps. The
/// colours are sRGB and not multiplied by their alpha. Cloning shares them.
#[derive(Clone, PartialEq, Eq)]
pub struct Pixels {
    width: u32,
    height: u32,
    rgba: Arc<[u8]>,
}

impl Pixels {
    /// `width` × `height` pixels. `None` when `rgba` is not exactly that many, or none.
    pub fn new(width: u32, height: u32, rgba: impl Into<Arc<[u8]>>) -> Option<Self> {
        let rgba = rgba.into();
        let bytes = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(PIXEL)?;
        (bytes > 0 && bytes == rgba.len()).then_some(Self {
            width,
            height,
            rgba,
        })
    }

    /// Pixels across.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Pixels down.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Width and height.
    pub fn size(&self) -> [u32; 2] {
        [self.width, self.height]
    }

    /// The pixels themselves.
    pub fn rgba(&self) -> &Arc<[u8]> {
        &self.rgba
    }

    /// What it takes in memory.
    pub fn bytes(&self) -> usize {
        self.rgba.len()
    }

    /// One pixel, clear outside the picture.
    pub fn at(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width {
            return [0; 4];
        }
        let index = y as usize * self.width as usize + x as usize;
        let (pixels, _) = self.rgba.as_chunks::<PIXEL>();
        pixels.get(index).copied().unwrap_or_default()
    }

    /// Whether nothing of it can be seen.
    pub fn is_clear(&self) -> bool {
        let (pixels, _) = self.rgba.as_chunks::<PIXEL>();
        pixels.iter().all(|[.., alpha]| *alpha == 0)
    }

    /// Its rows, from the top.
    pub fn rows(&self) -> impl Iterator<Item = &[u8]> {
        self.rgba.chunks_exact(self.width as usize * PIXEL)
    }
}

impl fmt::Debug for Pixels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pixels({} × {})", self.width, self.height)
    }
}
