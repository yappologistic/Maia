//! What the window of this program asks of macOS itself. All of it is for the thread that has the
//! window; asked on another one, nothing is done.

use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{ClassType, Encode, Encoding, MainThreadMarker, define_class, msg_send, sel};
use objc2_foundation::{NSArray, NSString};

/// Parts of the style of a window: it has a title bar, its content goes up below that, and it
/// fills the screen.
const TITLED: usize = 1;
const WHOLE: usize = 1 << 15;
const FULL: usize = 1 << 14;
/// A toolbar in one line with the system's three buttons.
const UNIFIED: isize = 3;

/// Whether the windows are to have round corners.
static ROUND: AtomicBool = AtomicBool::new(false);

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
    // It came with the glass of macOS 26, as those corners did.
    if AnyClass::get(c"NSGlassEffectView").is_none() {
        return true;
    }
    ROUND.store(on, Ordering::Relaxed);
    autoreleasepool(|_| {
        let all = windows(main);
        if on && !all.is_empty() {
            listen();
        }
        for window in &all {
            set_toolbar(window, on && style(window) & FULL == 0);
        }
        !all.is_empty()
    })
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

/// Is told from now on when a window begins to fill the screen and when it is back, until the
/// program ends.
fn listen() {
    static LISTENS: Once = Once::new();
    LISTENS.call_once(|| {
        let Some(center) = AnyClass::get(c"NSNotificationCenter") else {
            return;
        };
        let nobody: Option<&AnyObject> = None;
        // SAFETY: the classes have these methods, with the types that are written here. The observer
        // has both methods, for one object. A center does not keep an observer, so this one is given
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
