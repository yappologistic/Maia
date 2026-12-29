use std::time::Duration;

use maia_base::Wake;
use maia_base::own::desktop::look;

use crate::appearance::{Appearance, Scheme, Watch};
use crate::place::Folders;

/// How often the settings are looked at. It costs some microseconds.
const BETWEEN: Duration = Duration::from_secs(1);

/// Tells `watch` what is set, now and whenever it changes, for as long as somebody has it.
pub(crate) fn follow(watch: &Watch, _: Option<String>, _: &Folders, wake: &Wake) {
    while watch.put(now(), wake) {
        std::thread::sleep(BETWEEN);
    }
}

fn now() -> Appearance {
    let now = look();
    let scheme = |dark| if dark { Scheme::Dark } else { Scheme::Light };
    Appearance {
        scheme: now.dark.map(scheme),
        accent: now.accent,
        high_contrast: now.high_contrast,
        translucent: now.translucent,
    }
}
