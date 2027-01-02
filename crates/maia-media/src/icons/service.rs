//! The icons on the screen, found and drawn away from it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::work::{Pool, lock};

use super::names::{IconNames, SystemIcon};
use super::theme::{IconFolders, Themes};
use crate::picture;
use crate::pixels::{Pixels, number};
use crate::sys;

/// What the icons may take, in bytes of pixels. A screen full of different ones, each of 256
/// pixels a side, is a quarter of it.
const BUDGET: usize = 32 << 20;
/// Icons remembered, those that no theme has included.
const MOST: usize = 4096;
/// Icons waiting to be drawn. More are asked for again on the next frame.
const MOST_WAITING: usize = 1024;
/// How old it has to be that the system gave no icon for it to be asked again when that is drawn
/// next. It may have been busy. Not without end: what hangs in it takes a thread for good.
const AGAIN: [Duration; 2] = [Duration::from_secs(3), Duration::from_secs(30)];
/// The largest side.
const LARGEST: u32 = 512;

/// The side in pixels an icon is drawn at to be shown `side` pixels large. Lists get theirs to
/// the pixel; large ones go in steps, or an animated zoom would draw one for every frame.
pub fn pixels_for(side: f32) -> u32 {
    let exact = side.round().clamp(8.0, LARGEST as f32) as u32;
    if exact <= 64 {
        exact
    } else {
        exact.next_multiple_of(16)
    }
}

/// An icon ready to be shown.
#[derive(Clone, Debug)]
pub struct Icon {
    /// Another number for every one that was drawn: what a texture can be known by.
    pub id: u64,
    /// The picture, at most as large as was asked for.
    pub pixels: Pixels,
}

/// Why the system gives no icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Without {
    /// It has none for that.
    Plain,
    /// It was busy, or did not say why. It may have one later.
    Later,
}

/// What is known of something that was asked for.
enum Asked {
    /// It was looked for, and this is what there is.
    Known(Option<Icon>),
    /// It is being drawn for the first time.
    Coming,
}

impl Asked {
    fn icon(self) -> Option<Icon> {
        match self {
            Self::Known(icon) => icon,
            Self::Coming => None,
        }
    }
}

/// Which theme the icons are from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Source {
    folders: IconFolders,
    theme: Option<String>,
}

/// What an icon is asked for by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Sought {
    Named(IconNames),
    /// For a dark window or a light one.
    OfSystem(SystemIcon, bool),
}

type Key = (Sought, u32);

/// Finds icons in the theme and draws them, on a thread of its own.
#[derive(Debug)]
pub struct Icons {
    shared: Arc<Shared>,
    pool: Pool,
}

#[derive(Debug)]
struct Shared {
    wake: Wake,
    state: Mutex<State>,
    /// What was read of the themes, for the thread that looks in them.
    themes: Mutex<Option<Themes>>,
}

#[derive(Debug, Default)]
struct State {
    source: Source,
    known: HashMap<Key, Known>,
    /// Where the one of the system that was drawn last is in `known`.
    latest: HashMap<SystemIcon, Key>,
    /// Asked for and not drawn yet.
    asked: HashSet<Key>,
    waiting: VecDeque<Key>,
    working: bool,
    looking: bool,
    bytes: usize,
    clock: u64,
    generation: u64,
}

#[derive(Debug)]
struct Known {
    /// None when no theme has it.
    icon: Option<Icon>,
    used: u64,
    /// How often it was looked for.
    tries: usize,
    /// From when on it is worth another look.
    again: Option<Instant>,
}

impl State {
    fn clear(&mut self) {
        self.known.clear();
        self.latest.clear();
        self.asked.clear();
        self.waiting.clear();
        self.bytes = 0;
        self.generation += 1;
    }

    /// Lets a quarter go once there are too many, those not used for the longest time.
    fn make_room(&mut self) {
        if self.bytes <= BUDGET && self.known.len() <= MOST {
            return;
        }
        let mut order: Vec<u64> = self.known.values().map(|known| known.used).collect();
        order.sort_unstable();
        let Some(&oldest) = order.get(order.len() / 4) else {
            return;
        };
        self.known.retain(|_, known| known.used > oldest);
        let known = &self.known;
        self.latest.retain(|_, key| known.contains_key(key));
        let icons = self.known.values().filter_map(|known| known.icon.as_ref());
        self.bytes = icons.map(|icon| icon.pixels.bytes()).sum();
    }
}

impl Icons {
    /// Icons from `theme`, looked for in `folders`. Nothing is read before one is asked for.
    pub fn new(folders: IconFolders, theme: Option<String>, wake: Wake) -> Self {
        let state = State {
            source: Source { folders, theme },
            ..State::default()
        };
        Self {
            shared: Arc::new(Shared {
                wake,
                state: Mutex::new(state),
                themes: Mutex::new(None),
            }),
            pool: Pool::new("icons", 1),
        }
    }

    /// Changes to another theme. All icons are found anew.
    pub fn set_theme(&self, theme: Option<String>) {
        let mut state = lock(&self.shared.state);
        if state.source.theme != theme {
            state.source.theme = theme;
            state.clear();
            drop(state);
            let shared = Arc::clone(&self.shared);
            self.pool.run_first(move || *lock(&shared.themes) = None);
        }
    }

    /// Looks whether icons were installed, replaced or removed, and finds all anew if so. For
    /// the moment the window comes to the front: it takes a few hundred looks at folders, away
    /// from the thread that calls this.
    pub fn refresh(&self) {
        let mut state = lock(&self.shared.state);
        if std::mem::replace(&mut state.looking, true) {
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.pool.run(move || {
            let mut themes = lock(&shared.themes);
            let changed = themes.as_ref().is_some_and(Themes::have_changed);
            if changed {
                *themes = None;
            }
            let mut state = lock(&shared.state);
            state.looking = false;
            if changed {
                state.clear();
                shared.wake.wake();
            }
        });
    }

    /// The icon with the first of `names` that there is, `side` pixels large (see
    /// [`pixels_for`]). None while it is being drawn, which begins with this, and when there
    /// is none: something else has to be shown then. Never blocks.
    pub fn get(&self, names: &IconNames, side: u32) -> Option<Icon> {
        self.ask(Sought::Named(names.clone()), side).icon()
    }

    /// The same of an icon that the system itself has for what is `asked` for. It may be of
    /// another size: the nearest that is sharp.
    pub fn of_system(&self, asked: &SystemIcon, side: u32) -> Option<Icon> {
        self.ask(Sought::OfSystem(asked.clone(), false), side)
            .icon()
    }

    /// The same for a `dark` window or a light one, with the one of another size while this one is
    /// being drawn. So nothing blinks when the size changes or the window turns dark.
    pub fn of_system_soon(&self, asked: &SystemIcon, side: u32, dark: bool) -> Option<Icon> {
        if let Asked::Known(known) = self.ask(Sought::OfSystem(asked.clone(), dark), side) {
            return known;
        }
        let state = lock(&self.shared.state);
        let key = state.latest.get(asked)?;
        state.known.get(key)?.icon.clone()
    }

    fn ask(&self, sought: Sought, side: u32) -> Asked {
        let mut state = lock(&self.shared.state);
        let key = (sought, side.clamp(1, LARGEST));
        state.clock += 1;
        let clock = state.clock;
        let mut so_far = Asked::Coming;
        if let Some(known) = state.known.get_mut(&key) {
            known.used = clock;
            so_far = Asked::Known(known.icon.clone());
            if known.again.is_none_or(|again| Instant::now() < again) {
                return so_far;
            }
        }
        if state.waiting.len() >= MOST_WAITING || !state.asked.insert(key.clone()) {
            return so_far;
        }
        state.waiting.push_back(key);
        if !std::mem::replace(&mut state.working, true) {
            let shared = Arc::clone(&self.shared);
            self.pool.run(move || shared.work());
        }
        so_far
    }

    /// Another number whenever an icon was drawn, or all went.
    pub fn generation(&self) -> u64 {
        lock(&self.shared.state).generation
    }

    /// Whether every icon that was asked for was looked for.
    pub fn is_idle(&self) -> bool {
        !lock(&self.shared.state).working
    }
}

impl Drop for Icons {
    fn drop(&mut self) {
        lock(&self.shared.state).waiting.clear();
    }
}

impl Shared {
    fn work(&self) {
        let mut themes = lock(&self.themes);
        loop {
            let mut state = lock(&self.state);
            let Some(key) = state.waiting.pop_front() else {
                state.working = false;
                return;
            };
            let source = state.source.clone();
            drop(state);
            let (sought, side) = &key;
            let mut may_come = false;
            let icon = match sought {
                Sought::Named(names) => {
                    let themes = themes.get_or_insert_with(|| {
                        Themes::read(&source.folders, source.theme.as_deref())
                    });
                    let mut names = names.0.iter();
                    names.find_map(|name| draw(&themes.find(name, *side)?, *side))
                }
                Sought::OfSystem(asked, dark) => {
                    let icon = seen(sys::icon(asked, *side, *dark));
                    may_come = icon == Err(Without::Later);
                    icon.ok()
                }
            };
            let mut state = lock(&self.state);
            // Taken back meanwhile: it was of another theme.
            if !state.asked.remove(&key) || state.source != source {
                continue;
            }
            state.clock += 1;
            state.generation += 1;
            let used = state.clock;
            let tries = state.known.get(&key).map_or(0, |known| known.tries) + 1;
            let wait = AGAIN.get(tries - 1).filter(|_| may_come);
            let again = wait.map(|wait| Instant::now() + *wait);
            let icon = icon.map(|pixels| Icon {
                id: number(),
                pixels,
            });
            state.bytes += icon.as_ref().map_or(0, |icon| icon.pixels.bytes());
            let known = Known {
                icon,
                used,
                tries,
                again,
            };
            if let (Sought::OfSystem(asked, _), Some(_)) = (&key.0, &known.icon) {
                state.latest.insert(asked.clone(), key.clone());
            }
            state.known.insert(key, known);
            state.make_room();
            drop(state);
            self.wake.wake();
        }
    }
}

/// What the system gave, when there is something to see in it. Nobody says that it never gives an
/// empty picture while the real one is on its way, so that is asked for again like none at all.
fn seen(icon: Result<Pixels, Without>) -> Result<Pixels, Without> {
    icon.and_then(|icon| {
        if icon.is_clear() {
            Err(Without::Later)
        } else {
            Ok(icon)
        }
    })
}

fn draw(path: &Path, side: u32) -> Option<Pixels> {
    let end = path.extension()?.to_str()?;
    let picture = if picture::is_drawing(end) {
        picture::load_drawing(path, side)
    } else {
        picture::load(path, side)
    };
    // Of a drawing that is all letters nothing is left, and an empty place is no icon.
    Some(picture?.pixels).filter(|pixels| !pixels.is_clear())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asks for it until it was looked for `times` times, or for a moment.
    fn looked(icons: &Icons, asked: &SystemIcon, times: u64) -> u64 {
        let end = Instant::now() + Duration::from_secs(10);
        while icons.generation() < times && Instant::now() < end {
            assert!(icons.of_system(asked, 16).is_none());
            std::thread::sleep(Duration::from_millis(5));
        }
        for _ in 0..10 {
            assert!(icons.of_system(asked, 16).is_none());
            std::thread::sleep(Duration::from_millis(5));
        }
        icons.generation()
    }

    #[test]
    fn an_icon_with_nothing_to_see_may_come_later() {
        let one = |alpha| Pixels::new(1, 1, vec![9, 9, 9, alpha]).unwrap();
        assert_eq!(seen(Ok(one(0))), Err(Without::Later));
        assert_eq!(seen(Ok(one(1))), Ok(one(1)));
        assert_eq!(seen(Err(Without::Plain)), Err(Without::Plain));
    }

    #[test]
    fn a_system_that_gave_no_icon_is_asked_again_later_and_not_for_ever() {
        let icons = Icons::new(IconFolders::default(), None, Wake::none());
        let gone = SystemIcon::Own("no such folder/gone.exe".into(), None);
        let all = AGAIN.len() as u64 + 1;
        for times in 1..=all {
            assert_eq!(looked(&icons, &gone, times), times, "not before its time");
            for known in lock(&icons.shared.state).known.values_mut() {
                known.again = known.again.map(|_| Instant::now());
            }
        }
        for _ in 0..10 {
            assert!(icons.of_system(&gone, 16).is_none());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(icons.generation(), all, "it is given up");
    }
}
