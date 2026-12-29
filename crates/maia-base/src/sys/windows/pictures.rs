//! What the system knows of files that Maia has no reader for: the small pictures its own file
//! manager shows, and how long a film is. Codecs and programs that are installed add to it.
//!
//! It loads their code, most of it into a process apart. Such code can hang, so it is asked from
//! a thread of its own, which is left behind when it does.

use std::fs::{self, Metadata};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{PROPERTYKEY, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP,
};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_Image_HorizontalSize, PKEY_Image_VerticalSize, PKEY_Media_Duration,
    PKEY_Video_FrameHeight, PKEY_Video_FrameWidth,
};
use windows::Win32::UI::Shell::{
    IShellItem2, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_INCACHEONLY,
    SIIGBF_THUMBNAILONLY,
};
use windows::core::Interface;

use super::apartment::Apartment;
use super::wide;
use crate::files;
use crate::work::{self, Cancel};

/// Threads that may ask at once. What hangs takes one for good.
const MOST_ASKING: usize = 8;
/// The largest side of a picture. It is more than anybody asks for.
const LARGEST: u32 = 8192;
/// How often one that waits looks whether it is still wanted.
const LOOK: Duration = Duration::from_millis(20);

/// Red, green, blue and alpha, one byte each, rows from the top. Not multiplied by the alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Width and height.
    pub size: [u32; 2],
    /// Its pixels.
    pub rgba: Vec<u8>,
}

/// What a file says about itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Said {
    /// How long it plays, in seconds.
    pub duration: Option<f64>,
    /// Width and height, of a film or a picture.
    pub size: Option<[u32; 2]>,
}

/// The small picture of the file at `path`, no larger than `side`. `None` when the system has no
/// better one than an icon, or needs longer than `patience`. Of a file that is kept elsewhere it
/// gives one that was made before: another would fetch the file.
pub fn of(path: &Path, side: u32, patience: Duration, cancel: &Cancel) -> Option<Picture> {
    ask(path, patience, cancel, move |item, is_elsewhere| {
        let pictures: IShellItemImageFactory = item.cast().ok()?;
        let side = i32::try_from(side).ok()?;
        let mut flags = SIIGBF_THUMBNAILONLY;
        if is_elsewhere {
            flags |= SIIGBF_INCACHEONLY;
        }
        // SAFETY: the item lives through the call; the bitmap it answers with is ours.
        let bitmap = unsafe { pictures.GetImage(SIZE { cx: side, cy: side }, flags) }.ok()?;
        Bitmap(bitmap).read()
    })
}

/// What the file at `path` says about itself, as far as the system can read it in `patience`.
pub fn said(path: &Path, patience: Duration, cancel: &Cancel) -> Option<Said> {
    /// Its unit, in one second.
    const TICKS: f64 = 1e7;
    ask(path, patience, cancel, |item, is_elsewhere| {
        if is_elsewhere {
            return None;
        }
        let number = |key: PROPERTYKEY| {
            // SAFETY: the item and the key live through the call.
            unsafe { item.GetUInt32(&raw const key) }.ok()
        };
        let length = PKEY_Media_Duration;
        let film = number(PKEY_Video_FrameWidth).zip(number(PKEY_Video_FrameHeight));
        let picture = || number(PKEY_Image_HorizontalSize).zip(number(PKEY_Image_VerticalSize));
        // SAFETY: as above.
        let ticks = unsafe { item.GetUInt64(&raw const length) };
        Some(Said {
            duration: ticks.ok().map(|ticks| ticks as f64 / TICKS),
            size: film.or_else(picture).map(<[u32; 2]>::from),
        })
    })
}

/// Has `question` answered about the file at `path`, on another thread.
fn ask<T: Send + 'static>(
    path: &Path,
    patience: Duration,
    cancel: &Cancel,
    question: impl FnOnce(&IShellItem2, bool) -> Option<T> + Send + 'static,
) -> Option<T> {
    static ASKING: AtomicUsize = AtomicUsize::new(0);
    // Pipes and devices would be waited for.
    let about = fs::metadata(path).ok().filter(Metadata::is_file)?;
    let is_elsewhere = files::is_elsewhere(&about);
    let path = super::disk::whole(path).ok()?;
    let most = (&ASKING, MOST_ASKING);
    aside("system pictures", most, patience, cancel, move || {
        let _apartment = Apartment::enter()?;
        let item = item(&path).ok()?;
        question(&item, is_elsewhere)
    })
}

/// Has `question` answered on a thread called `name`, unless as many as `most` says are at it
/// already: it counts them.
pub(super) fn aside<T: Send + 'static>(
    name: &str,
    most: (&'static AtomicUsize, usize),
    patience: Duration,
    cancel: &Cancel,
    question: impl FnOnce() -> Option<T> + Send + 'static,
) -> Option<T> {
    /// Counts one thread for as long as it runs.
    struct Asking(&'static AtomicUsize);
    impl Drop for Asking {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::AcqRel);
        }
    }
    let (count, most) = most;
    let asking = count.fetch_add(1, Ordering::AcqRel);
    let one = Asking(count);
    if asking >= most {
        return None;
    }
    let (tell, told) = sync_channel(1);
    work::start(name, move || {
        let answer = question();
        // Before it is told: whoever has the answer may ask the next at once.
        drop(one);
        // Nobody may wait for it any more.
        let _ = tell.send(answer);
    })?;
    let begun = Instant::now();
    loop {
        match told.recv_timeout(LOOK) {
            Ok(answer) => return answer,
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if cancel.is_cancelled() || begun.elapsed() > patience {
            return None;
        }
    }
}

fn item(path: &Path) -> io::Result<IShellItem2> {
    // This call is one of the few that do not take the longer way to write a path.
    let name = wide::text(wide::plain(path).as_os_str())?;
    // SAFETY: the text ends in a nul and lives through the call.
    unsafe { SHCreateItemFromParsingName(wide::pointer(&name), None) }
        .map_err(|error| wide::error(&error))
}

/// A picture of the system that is given back.
pub(super) struct Bitmap(pub(super) HBITMAP);

impl Bitmap {
    /// Its pixels, of one whose colours were multiplied by the alpha.
    fn read(&self) -> Option<Picture> {
        let mut picture = self.read_raw()?;
        straighten(&mut picture.rgba);
        Some(picture)
    }

    /// Its pixels, of one whose colours are plain, as in an icon.
    pub(super) fn read_plain(&self) -> Option<Picture> {
        let mut picture = self.read_raw()?;
        let (pixels, _) = picture.rgba.as_chunks_mut::<4>();
        let is_solid = pixels.iter().all(|[.., alpha]| *alpha == 0);
        for pixel in pixels {
            let [blue, green, red, alpha] = *pixel;
            *pixel = [red, green, blue, if is_solid { 255 } else { alpha }];
        }
        Some(picture)
    }

    /// Its pixels as the system has them: blue, green, red and alpha.
    fn read_raw(&self) -> Option<Picture> {
        let mut about = BITMAP::default();
        // SAFETY: the bitmap is ours, and the structure as large as is said.
        let known = unsafe {
            GetObjectW(
                self.0.into(),
                size_of::<BITMAP>() as i32,
                Some((&raw mut about).cast()),
            )
        };
        let (width, height) = (u32::try_from(about.bmWidth), u32::try_from(about.bmHeight));
        let (width, height) = (width.ok()?, height.ok()?);
        // One of a single pixel stands for none.
        if known == 0 || !(2..=LARGEST).contains(&width.max(height)) || width.min(height) == 0 {
            return None;
        }
        let mut wanted = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: about.bmWidth,
                // Less than nothing: rows from the top.
                biHeight: -about.bmHeight,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..BITMAPINFOHEADER::default()
            },
            ..BITMAPINFO::default()
        };
        let mut pixels = vec![0_u8; width as usize * height as usize * 4];
        // SAFETY: the room holds as many rows of as many pixels of four bytes as are asked for,
        // the structure says so, and the device is given back.
        let rows = unsafe {
            let device = CreateCompatibleDC(None);
            let rows = GetDIBits(
                device,
                self.0,
                0,
                height,
                Some(pixels.as_mut_ptr().cast()),
                &raw mut wanted,
                DIB_RGB_COLORS,
            );
            let _ = DeleteDC(device);
            rows
        };
        if u32::try_from(rows) != Ok(height) {
            return None;
        }
        Some(Picture {
            size: [width, height],
            rgba: pixels,
        })
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: it is ours, and nothing holds it any more.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// From blue, green, red and alpha, with the colours multiplied by it, to the usual order and
/// plain colours. Many pictures say nothing in the alpha, which means that all of it is there.
fn straighten(pixels: &mut [u8]) {
    let (pixels, _) = pixels.as_chunks_mut::<4>();
    let is_solid = pixels.iter().all(|[.., alpha]| *alpha == 0);
    for pixel in pixels {
        let [blue, green, red, alpha] = *pixel;
        let plain = |colour: u8| {
            let plain = u32::from(colour) * 255 / u32::from(alpha.max(1));
            u8::try_from(plain).unwrap_or(u8::MAX)
        };
        *pixel = match alpha {
            _ if is_solid => [red, green, blue, 255],
            0 => [0; 4],
            _ => [plain(red), plain(green), plain(blue), alpha],
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_come_in_the_usual_order() {
        let mut solid = [1, 2, 3, 0, 4, 5, 6, 0];
        straighten(&mut solid);
        assert_eq!(solid, [3, 2, 1, 255, 6, 5, 4, 255]);
        let mut clear = [0, 50, 100, 100, 9, 9, 9, 0];
        straighten(&mut clear);
        assert_eq!(clear, [255, 127, 0, 100, 0, 0, 0, 0]);
    }

    #[test]
    fn what_is_no_picture_has_none_and_nobody_waits() {
        let path = std::env::temp_dir().join(format!("maia-no-film-{}.mp4", std::process::id()));
        fs::write(&path, "no film").unwrap();
        let begun = Instant::now();
        let patience = Duration::from_secs(20);
        assert_eq!(of(&path, 64, patience, &Cancel::new()), None);
        let nothing = Said::default();
        let said = said(&path, patience, &Cancel::new()).unwrap_or_default();
        assert_eq!(
            (said.duration.unwrap_or(0.0), said.size),
            (0.0, nothing.size)
        );
        let cancel = Cancel::new();
        cancel.cancel();
        let _ = of(&path, 64, patience, &cancel);
        assert!(begun.elapsed() < patience);
        assert_eq!(
            of(&path.with_extension("gone"), 64, patience, &cancel),
            None
        );
        fs::remove_file(path).unwrap();
    }
}
