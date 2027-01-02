//! The first page of a text as the Finder shows it in place of an icon: a white sheet with round
//! corners and a shadow. Quick Look makes it, in a program of its own, so nothing in the file is read
//! in this one.
//!
//! It answers through a block, which is what Objective-C calls a function that holds something. The
//! layout of one is written down for whoever makes them by hand ("Block Implementation
//! Specification", the ABI of Clang), and this is the only one in Maia.

use std::ffi::c_void;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use objc2::encode::{Encoding, RefEncode};
use objc2::msg_send;
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::NSURL;

use super::super::desktop::url_of;
use super::{LARGEST, Picture, Size, draw, straighten};
use crate::work::Cancel;

/// One that takes longer is given up on.
const PATIENCE: Duration = Duration::from_secs(10);
/// How soon it is seen that nobody wants it any more.
const GLANCE: Duration = Duration::from_millis(50);
/// What is wanted of a file: its contents, not the icon of its kind.
const CONTENTS: usize = 1 << 2;
/// The dots to a point that the page is made for. It decides how fine its border is.
const DOTS: f64 = 2.0;
/// The block holds something that is counted, and says how.
const COUNTS: i32 = 1 << 25;

#[link(name = "QuickLookThumbnailing", kind = "framework")]
unsafe extern "C" {}

unsafe extern "C" {
    static _NSConcreteStackBlock: [*const c_void; 32];
}

/// What the answer goes to.
type Told = SyncSender<Option<Picture>>;

#[repr(C)]
struct Block {
    class: *const c_void,
    flags: i32,
    nothing: i32,
    call: extern "C" fn(*const Block, *const AnyObject, *const AnyObject),
    about: &'static About,
    told: *const Told,
}

#[repr(C)]
struct About {
    nothing: usize,
    size: usize,
    copied: extern "C" fn(*mut Block, *const Block),
    dropped: extern "C" fn(*const Block),
}

static ABOUT: About = About {
    nothing: 0,
    size: size_of::<Block>(),
    copied,
    dropped,
};

// SAFETY: this is how the runtime of Objective-C writes a pointer to a block.
unsafe impl RefEncode for Block {
    const ENCODING_REF: Encoding = Encoding::Block;
}

/// Whoever copies the block holds what is in it once more.
extern "C" fn copied(_: *mut Block, from: *const Block) {
    // SAFETY: the system gives the block that it copies. What that points at was made by
    // `Arc::into_raw` and is held by it, so it lives.
    unsafe { Arc::increment_strong_count((*from).told) };
}

/// A copy is gone, and holds nothing any more.
extern "C" fn dropped(block: *const Block) {
    // SAFETY: each copy held it once, which ends here; the system calls this once for each.
    unsafe { Arc::decrement_strong_count((*block).told) };
}

/// The page is there, or is nil beside what went wrong. This runs on a thread of the system.
extern "C" fn answered(block: *const Block, page: *const AnyObject, _: *const AnyObject) {
    // SAFETY: the system calls a block that it holds, which holds the sender.
    let told = unsafe { &*(*block).told };
    // SAFETY: it is the object that the method is documented to answer with, or nil, and lives until
    // this function ends.
    let page = unsafe { page.as_ref() };
    let picture = page.and_then(|page| autoreleasepool(|_| drawn(page)));
    // Nobody waits for it any more when this fails.
    _ = told.try_send(picture);
}

fn drawn(page: &AnyObject) -> Option<Picture> {
    // SAFETY: the object has this method since macOS 10.15, which gives an image; an image has a size.
    let (image, size) = unsafe {
        let image: Option<Retained<AnyObject>> = msg_send![page, NSImage];
        let image = image?;
        let size: Size = msg_send![&*image, size];
        (image, size)
    };
    let mut rgba = Vec::new();
    let size = draw(&image, size, DOTS, &mut rgba)?;
    let mut picture = Picture { size, rgba };
    straighten(&mut picture.rgba);
    Some(picture)
}

/// The first page of the text at `path` in a square of `side` pixels, with what is around the sheet
/// left clear. `None` when there is none, when it takes too long and once `cancel` says so. Blocks.
pub fn page(path: &Path, side: u32, cancel: &Cancel) -> Option<Picture> {
    autoreleasepool(|_| {
        let points = f64::from(side.clamp(1, LARGEST)) / DOTS;
        let request = request(&*url_of(path)?, points)?;
        let class = AnyClass::get(c"QLThumbnailGenerator")?;
        // SAFETY: the class has this method since macOS 10.15, which gives the one that all share.
        let maker: Option<Retained<AnyObject>> = unsafe { msg_send![class, sharedGenerator] };
        let maker = maker?;
        let (tell, told) = sync_channel(1);
        // This holds it as long as the function runs, and each copy of the block for itself.
        let tell: Arc<Told> = Arc::new(tell);
        let block = Block {
            class: (&raw const _NSConcreteStackBlock).cast(),
            flags: COUNTS,
            nothing: 0,
            call: answered,
            about: &ABOUT,
            told: Arc::as_ptr(&tell),
        };
        // SAFETY: the object has this method, which takes a request and a block. The block is laid
        // out as the system wants it and lives while the method runs; what it keeps is a copy.
        unsafe {
            let _: () = msg_send![
                &*maker,
                generateBestRepresentationForRequest: &*request,
                completionHandler: &raw const block
            ];
        }
        let end = Instant::now() + PATIENCE;
        loop {
            match told.recv_timeout(GLANCE) {
                Ok(picture) => return picture,
                Err(RecvTimeoutError::Timeout)
                    if Instant::now() < end && !cancel.is_cancelled() => {}
                Err(_) => break,
            }
        }
        // SAFETY: the object has this method, which takes a request that it was given.
        let _: () = unsafe { msg_send![&*maker, cancelRequest: &*request] };
        None
    })
}

/// What is asked for: the contents of the file as an icon, in a square of `points`.
fn request(file: &NSURL, points: f64) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"QLThumbnailGenerationRequest")?;
    let size = Size {
        width: points,
        height: points,
    };
    // SAFETY: the class has these methods since macOS 10.15, with the types that are written here.
    unsafe {
        let new: Allocated<AnyObject> = msg_send![class, alloc];
        let request: Option<Retained<AnyObject>> = msg_send![
            new,
            initWithFileAtURL: file,
            size: size,
            scale: DOTS,
            representationTypes: CONTENTS
        ];
        let request = request?;
        let _: () = msg_send![&*request, setIconMode: true];
        Some(request)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_text_has_a_white_page_with_nothing_around_it() {
        let folder = std::env::temp_dir().join(format!("maia page {}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let text = folder.join("a text.txt");
        fs::write(&text, "Some words that go on for a while.\n".repeat(60)).unwrap();
        let made = page(&text, 128, &Cancel::new());
        let none = page(&folder.join("nothing.txt"), 128, &Cancel::new());
        let gone = Cancel::new();
        gone.cancel();
        let unwanted = page(&text, 128, &gone);
        fs::remove_dir_all(&folder).unwrap();
        let made = made.unwrap();
        assert_eq!(made.size, [128; 2]);
        let (dots, _) = made.rgba.as_chunks::<4>();
        let at = |x: usize, y: usize| dots[y * 128 + x];
        assert_eq!(at(1, 64)[3], 0, "left of the sheet");
        // macOS 26 has it all white, and macOS 15 draws it as 251.
        let edge = at(64, 118);
        assert!(
            edge[3] == 255 && edge.iter().all(|part| *part >= 250),
            "its lower edge: {edge:?}"
        );
        let is_dark = |dot: &&[u8; 4]| dot[3] == 255 && dot[0] < 220;
        assert!(dots.iter().filter(is_dark).count() > 100, "words");
        assert_eq!(none, None);
        assert!(unwanted.is_none_or(|made| made.size == [128; 2]));
    }
}
