//! Being told that macOS is set to look another way.
//!
//! macOS sends word of each setting to every program, which is taken in by the thread that has the
//! window. So nothing has to be looked at again and again. Without a window nobody would be told.

use std::sync::{Condvar, Mutex, Once, PoisonError};
use std::time::Duration;

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{ClassType, define_class, msg_send, sel};
use objc2_foundation::NSString;

use super::workspace;

/// What other programs send, System Settings first of all.
const FROM_OTHERS: [&str; 4] = [
    "AppleInterfaceThemeChangedNotification",
    "AppleColorPreferencesChangedNotification",
    "AppleAquaColorVariantChanged",
    "AppleSideBarDefaultIconSizeChanged",
];
/// Sent within this program: once the colours of the system are the new ones, and when it comes to
/// the front. Whoever changed a setting comes back from another program, so a look then makes good
/// what nobody sent word of.
const FROM_HERE: [&str; 3] = [
    "NSSystemColorsDidChangeNotification",
    "NSApplicationDidBecomeActiveNotification",
    "kCFLocaleCurrentLocaleDidChangeNotification",
];
/// Sent by the workspace: contrast and transparency.
const FROM_WORKSPACE: &str = "NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification";
/// Has word of others delivered at once. It would wait until this program is in front otherwise.
const AT_ONCE: usize = 4;

/// After word came it is looked again so long after the last time, in turn: the settings are
/// written by another program, and can be there a little later than the word of it.
const AGAIN: [Duration; 2] = [Duration::from_millis(200), Duration::from_secs(1)];
/// A look without any word, should one have been lost, and so that a thread that nobody needs any
/// more ends.
const SELDOM: Duration = Duration::from_secs(60);

/// How often word came.
static CAME: Mutex<u64> = Mutex::new(0);
static BELL: Condvar = Condvar::new();

fn ring() {
    let mut came = CAME.lock().unwrap_or_else(PoisonError::into_inner);
    *came = came.wrapping_add(1);
    drop(came);
    BELL.notify_all();
}

define_class!(
    // SAFETY: NSObject has no rules for those that are made of it, and this one has nothing to drop.
    #[unsafe(super(NSObject))]
    struct Observer;

    impl Observer {
        #[unsafe(method(told:))]
        fn told(&self, _: *mut AnyObject) {
            ring();
        }
    }
);

/// When macOS may be set to look another way.
#[derive(Debug, Default)]
pub struct Changes {
    /// How much word was taken in.
    seen: u64,
    /// How many of [`AGAIN`] are over.
    looked: usize,
}

impl Changes {
    /// Blocks until it is worth it to look again.
    pub fn wait(&mut self) {
        static LISTENS: Once = Once::new();
        LISTENS.call_once(|| {
            autoreleasepool(|_| listen());
        });
        let patience = AGAIN.get(self.looked).copied().unwrap_or(SELDOM);
        let came = CAME.lock().unwrap_or_else(PoisonError::into_inner);
        let (came, _) = BELL
            .wait_timeout_while(came, patience, |came| *came == self.seen)
            .unwrap_or_else(PoisonError::into_inner);
        if *came == self.seen {
            self.looked = self.looked.saturating_add(1);
        } else {
            (self.seen, self.looked) = (*came, 0);
        }
    }
}

/// Has every word of it ring from now on, until the program ends.
fn listen() -> Option<()> {
    // SAFETY: `new` takes nothing and gives an object of the class.
    let observer: Retained<Observer> = unsafe { msg_send![Observer::class(), new] };
    let told = sel!(told:);
    let nobody: Option<&AnyObject> = None;
    let all = AnyClass::get(c"NSDistributedNotificationCenter")?;
    let own = AnyClass::get(c"NSNotificationCenter")?;
    // SAFETY: the classes have these methods, with the types that are written here. The observer
    // has the method that is named, for one object. A center does not keep an observer, so this
    // one is given to the program for good below.
    unsafe {
        let all: Option<Retained<AnyObject>> = msg_send![all, defaultCenter];
        let own: Option<Retained<AnyObject>> = msg_send![own, defaultCenter];
        let desk: Option<Retained<AnyObject>> = msg_send![&*workspace()?, notificationCenter];
        let (all, own, desk) = (all?, own?, desk?);
        for name in FROM_OTHERS {
            let _: () = msg_send![
                &*all,
                addObserver: &*observer,
                selector: told,
                name: &*NSString::from_str(name),
                object: nobody,
                suspensionBehavior: AT_ONCE
            ];
        }
        let here = FROM_HERE.map(|name| (&own, name));
        for (center, name) in here.into_iter().chain([(&desk, FROM_WORKSPACE)]) {
            let _: () = msg_send![
                &**center,
                addObserver: &*observer,
                selector: told,
                name: &*NSString::from_str(name),
                object: nobody
            ];
        }
    }
    let _ = Retained::into_raw(observer);
    Some(())
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn word_is_heard_at_once_and_followed_by_two_more_looks() {
        let mut changes = Changes::default();
        ring();
        let begun = Instant::now();
        changes.wait();
        assert!(begun.elapsed() < Duration::from_millis(150), "it had come");
        assert_eq!(changes.looked, 0);
        changes.wait();
        changes.wait();
        assert_eq!(changes.looked, 2);
        let begun = Instant::now();
        std::thread::scope(|threads| {
            threads.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                ring();
            });
            changes.wait();
        });
        assert!(begun.elapsed() < Duration::from_secs(20), "nobody looks");
    }
}
