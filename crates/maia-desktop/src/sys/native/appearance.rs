use maia_base::Wake;
use maia_base::own::desktop::{Changes, look};

use crate::appearance::{Appearance, Scheme, Sidebar, Watch};
use crate::place::Folders;

/// Tells `watch` what is set, now and whenever it changes, for as long as somebody has it.
pub(crate) fn follow(watch: &Watch, _: Option<String>, _: &Folders, wake: &Wake) {
    let mut changes = Changes::default();
    while watch.put(now(), wake) {
        changes.wait();
        // What is set of dates comes with the same word.
        if maia_base::time::read_way() {
            wake.wake();
        }
    }
}

fn now() -> Appearance {
    let now = look();
    let scheme = |dark| if dark { Scheme::Dark } else { Scheme::Light };
    Appearance {
        scheme: now.dark.map(scheme),
        accent: now.accent,
        shades: now.shades,
        high_contrast: now.high_contrast,
        contrast: now.contrast,
        translucent: now.translucent,
        sidebar: match now.sidebar {
            ..0 => Sidebar::Small,
            0 => Sidebar::Medium,
            1.. => Sidebar::Large,
        },
    }
}
