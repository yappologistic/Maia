//! How the desktop is set to look: light or dark, its accent colour, more contrast.

use std::sync::{Arc, Mutex};

use maia_base::Wake;
use maia_base::work::{self, lock};

use crate::place::Folders;
use crate::sys;

/// Light or dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "they say it themselves")]
pub enum Scheme {
    Light,
    Dark,
}

/// How large the signs and rows of sidebars are, which macOS has a setting for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(missing_docs, reason = "they say it themselves")]
pub enum Sidebar {
    Small,
    #[default]
    Medium,
    Large,
}

/// What the desktop is set to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Appearance {
    /// Whether applications should be light or dark; `None` when there is no preference.
    pub scheme: Option<Scheme>,
    /// The accent colour in sRGB, each part from 0 to 1.
    pub accent: Option<[f32; 3]>,
    /// The accent as Windows has it in light windows and in dark ones, where it says so.
    pub shades: Option<[[f32; 3]; 2]>,
    /// More contrast is asked for.
    pub high_contrast: bool,
    /// The colours of the contrast theme that Windows has on, in the order that
    /// `maia_theme::Theme::in_contrast` takes them.
    pub contrast: Option<[[f32; 3]; 4]>,
    /// Windows may let through what is behind them. Not before the desktop was asked.
    pub translucent: bool,
    /// How large sidebars are drawn. Medium where the desktop has no setting for it.
    pub sidebar: Sidebar,
}

/// Follows the desktop's settings.
#[derive(Clone, Debug)]
pub struct Watch(Arc<Mutex<Appearance>>);

impl Watch {
    /// Starts to follow them on a thread of its own, waking the window at every change. The
    /// first answer comes a moment later; until then nothing is set.
    pub fn start(address: Option<String>, folders: Folders, wake: Wake) -> Self {
        let watch = Self(Arc::default());
        let shared = watch.clone();
        work::start("appearance", move || {
            sys::appearance::follow(&shared, address, &folders, &wake);
        });
        watch
    }

    /// One that always says `now` and asks nobody, for tests and pictures.
    pub fn stand_in(now: Appearance) -> Self {
        Self(Arc::new(Mutex::new(now)))
    }

    /// What is set now.
    pub fn get(&self) -> Appearance {
        *lock(&self.0)
    }

    /// Takes in what is set now, and wakes the window when that is something else. False when
    /// nobody but the one who tells has this any more.
    pub(crate) fn put(&self, now: Appearance, wake: &Wake) -> bool {
        let before = std::mem::replace(&mut *lock(&self.0), now);
        if before != now {
            wake.wake();
        }
        Arc::strong_count(&self.0) > 1
    }
}
