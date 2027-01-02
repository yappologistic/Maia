//! What the window of this program asks of macOS itself. All of it is for the thread that has the
//! window; asked on another one, nothing is done.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Once, OnceLock};

use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{ClassType, Encode, Encoding, MainThreadMarker, define_class, msg_send, sel};
use objc2_foundation::{NSArray, NSString};

use crate::Wake;

/// Parts of the style of a window: it has a title bar, its content goes up below that, and it
/// fills the screen.
const TITLED: usize = 1;
const WHOLE: usize = 1 << 15;
const FULL: usize = 1 << 14;
/// A toolbar in one line with the system's three buttons.
const UNIFIED: isize = 3;
/// The button that closes a window, among its buttons.
const CLOSES: usize = 0;
/// The highest that the bars of the system are together. More is none of them.
const BARS: f64 = 200.0;

/// Whether the windows are to have round corners.
static ROUND: AtomicBool = AtomicBool::new(false);
/// How many points the system covers of a window that fills the screen, as the bits of an `f32`,
/// and who is told when that is another number.
static COVERED: AtomicU32 = AtomicU32::new(0);
static TOLD: OnceLock<Wake> = OnceLock::new();

/// A place and a size, as macOS hands them over.
#[derive(Clone, Copy, PartialEq)]
#[repr(C)]
struct Rect {
    at: Pair,
    size: Pair,
}

#[derive(Clone, Copy, PartialEq)]
#[repr(C)]
struct Pair(f64, f64);

const NUMBERS: Encoding = Encoding::Double;
const POINT: Encoding = Encoding::Struct("CGPoint", &[NUMBERS, NUMBERS]);
const SIZE: Encoding = Encoding::Struct("CGSize", &[NUMBERS, NUMBERS]);

// SAFETY: this is what CGRect is on every Mac of 64 bits: four numbers of eight bytes in a row, the
// first two in a CGPoint and the others in a CGSize.
unsafe impl Encode for Rect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[POINT, SIZE]);
}

define_class!(
    // SAFETY: NSObject has no rules for those that are made of it, and this one has nothing to drop.
    #[unsafe(super(NSObject))]
    struct Observer;

    impl Observer {
        /// A window begins to fill the screen. macOS would show its toolbar over the content then.
        #[unsafe(method(fills:))]
        fn fills(&self, told: &AnyObject) {
            if let Some(window) = window_of(told) {
                set_toolbar(&window, false);
            }
        }

        /// It has the size again that it had before.
        #[unsafe(method(returns:))]
        fn returns(&self, told: &AnyObject) {
            if let Some(window) = window_of(told) {
                set_toolbar(&window, ROUND.load(Ordering::Relaxed));
            }
            see_cover();
        }

        /// A window moved: the title bar that comes down over one that fills the screen is a window
        /// too, and says so at each step.
        #[unsafe(method(moves:))]
        fn moves(&self, _told: &AnyObject) {
            see_cover();
        }
    }
);

/// Gives the window the corners of one with a toolbar, or those that it has by itself. macOS 26
/// rounds a window by what is in it: 26 points with a toolbar, 16 without one. So the window gets
/// an empty toolbar, which shows nothing and takes no press. Older systems have one radius for all,
/// and nothing is done there.
///
/// True once there is a window to do it to.
pub fn round(on: bool) -> bool {
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    if on {
        listen();
    }
    // It came with the glass of macOS 26, as those corners did.
    if AnyClass::get(c"NSGlassEffectView").is_none() {
        return true;
    }
    ROUND.store(on, Ordering::Relaxed);
    autoreleasepool(|_| {
        let all = windows(main);
        for window in &all {
            set_toolbar(window, on && style(window) & FULL == 0);
        }
        !all.is_empty()
    })
}

/// How many points at the top of a window that fills the screen the system covers now. While the
/// pointer is at the top of the screen, macOS has its menus there and below them the title bar of
/// the window, over what the window shows. 0 for a window that does not fill the screen.
///
/// It is known from the first time that [`round`] was asked for corners. `wake` is called each time
/// that it is another number, which is at every step while the bars come and go.
pub fn covered(wake: &Wake) -> f32 {
    TOLD.get_or_init(|| wake.clone());
    f32::from_bits(COVERED.load(Ordering::Relaxed))
}

/// Looks how far the bars of the system reach now.
fn see_cover() {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let now = autoreleasepool(|_| {
        let all = windows(main);
        let full = all.iter().filter(|window| style(window) & FULL != 0);
        full.map(|window| cover_of(window)).fold(0.0, f32::max)
    });
    if COVERED.swap(now.to_bits(), Ordering::Relaxed) != now.to_bits()
        && let Some(wake) = TOLD.get()
    {
        wake.wake();
    }
}

/// What is covered of `window`, which fills the screen: as far as the window reaches down that has
/// its title bar there.
fn cover_of(window: &AnyObject) -> f32 {
    // SAFETY: a window has these methods, with the types that are written here, a button has the
    // window it is in, and this is the main thread, which only `see_cover` is past.
    unsafe {
        let button: Option<Retained<AnyObject>> = msg_send![window, standardWindowButton: CLOSES];
        let bar: Option<Retained<AnyObject>> = button.and_then(|it| msg_send![&*it, window]);
        let Some(bar) = bar.filter(|bar| !std::ptr::eq(&raw const **bar, window)) else {
            return 0.0;
        };
        let is_seen: bool = msg_send![&*bar, isVisible];
        let (bar, whole): (Rect, Rect) = (msg_send![&*bar, frame], msg_send![window, frame]);
        let high = whole.at.1 + whole.size.1 - bar.at.1;
        if is_seen && (0.0..=BARS).contains(&high) {
            high as f32
        } else {
            0.0
        }
    }
}

/// The windows of this program that draw their title bar themselves.
fn windows(_: MainThreadMarker) -> Vec<Retained<AnyObject>> {
    let (Some(app), Some(panel)) = (AnyClass::get(c"NSApplication"), AnyClass::get(c"NSPanel"))
    else {
        return Vec::new();
    };
    // SAFETY: the class has this method, which takes nothing and gives the one application. This is
    // the main thread. That has an array of windows.
    let all: Option<Retained<NSArray<AnyObject>>> = unsafe {
        let app: Option<Retained<AnyObject>> = msg_send![app, sharedApplication];
        app.and_then(|app| msg_send![&*app, windows])
    };
    let all = all.map(|all| all.to_vec()).unwrap_or_default();
    let is_own = |window: &Retained<AnyObject>| {
        // SAFETY: every object has this method, which takes a class and gives a BOOL.
        let is_panel: bool = unsafe { msg_send![&**window, isKindOfClass: panel] };
        !is_panel && style(window) & (TITLED | WHOLE) == TITLED | WHOLE
    };
    all.into_iter().filter(is_own).collect()
}

fn style(window: &AnyObject) -> usize {
    // SAFETY: only windows are given to this, and they have this method, which takes nothing and
    // gives an unsigned number.
    unsafe { msg_send![window, styleMask] }
}

fn window_of(told: &AnyObject) -> Option<Retained<AnyObject>> {
    // SAFETY: what is told to the observer is a notification, whose object is the window that sent
    // it.
    unsafe { msg_send![told, object] }
}

/// Gives `window` an empty toolbar, or takes it away. It stays where it is and as large as it is.
fn set_toolbar(window: &AnyObject, on: bool) {
    // SAFETY: a window has these methods, with the types that are written here, and this is the
    // main thread: the callers have asked, and macOS tells an observer of windows there. A new
    // toolbar is made by the method for that, and the window keeps it.
    unsafe {
        let has: Option<Retained<AnyObject>> = msg_send![window, toolbar];
        if has.is_some() == on {
            return;
        }
        let before: Rect = msg_send![window, frame];
        let bar = on.then(toolbar).flatten();
        let _: () = msg_send![window, setToolbar: bar.as_deref()];
        if on {
            let _: () = msg_send![window, setToolbarStyle: UNIFIED];
        }
        let after: Rect = msg_send![window, frame];
        if after != before {
            let _: () = msg_send![window, setFrame: before, display: true];
        }
    }
}

fn toolbar() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"NSToolbar")?;
    let name = NSString::from_str("maia");
    // SAFETY: the class has these methods, with the types that are written here.
    unsafe {
        let new: Allocated<AnyObject> = msg_send![class, alloc];
        let bar: Retained<AnyObject> = msg_send![new, initWithIdentifier: &*name];
        let _: () = msg_send![&*bar, setAllowsUserCustomization: false];
        Some(bar)
    }
}

/// Is told from now on when a window begins to fill the screen, when it is back and when one moves,
/// until the program ends.
fn listen() {
    static LISTENS: Once = Once::new();
    LISTENS.call_once(|| {
        let Some(center) = AnyClass::get(c"NSNotificationCenter") else {
            return;
        };
        let nobody: Option<&AnyObject> = None;
        // SAFETY: the classes have these methods, with the types that are written here. The observer
        // has these methods, for one object. A center does not keep an observer, so this one is given
        // to the program for good.
        unsafe {
            let observer: Retained<Observer> = msg_send![Observer::class(), new];
            let center: Option<Retained<AnyObject>> = msg_send![center, defaultCenter];
            let Some(center) = center else {
                return;
            };
            for (name, what) in [
                ("NSWindowWillEnterFullScreenNotification", sel!(fills:)),
                ("NSWindowDidExitFullScreenNotification", sel!(returns:)),
                ("NSWindowDidMoveNotification", sel!(moves:)),
            ] {
                let _: () = msg_send![
                    &*center,
                    addObserver: &*observer,
                    selector: what,
                    name: &*NSString::from_str(name),
                    object: nobody
                ];
            }
            let _ = Retained::into_raw(observer);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_thread_changes_no_window() {
        // Tests never run on the main thread.
        assert!(!round(true));
        assert!(!ROUND.load(Ordering::Relaxed));
    }
}
