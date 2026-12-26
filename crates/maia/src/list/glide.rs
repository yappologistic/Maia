//! Items that glide to where they belong when the order, the groups or the filter of a list
//! change, so that the eye can follow them. Only what is on screen moves, and nothing does when a
//! folder is entered or read, or for people who want things still.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use maia_fs::look::{GroupBy, SortKey};
use maia_fs::view::View;
use maia_ui::Look;
use rune::{Curve, Easing, El, Live, Tx, WakeKey};

use super::{Laid, Mode, lay};
use crate::app::App;
use crate::tab::{Glance, Tab};

/// Seconds it takes: enough to see where things went, and over before the next letter is typed.
const TIME: f32 = 0.15;
/// Screens an item can come from. One from further away would only be a streak: it comes up in
/// its place instead, as one does that was not listed.
const FAR: f64 = 1.5;
/// Items that move at once. No screen shows more, and each is a value of its own.
const MOST: usize = 600;

const SET_OFF: WakeKey = WakeKey::new(36);

/// What a list was arranged by.
#[derive(Clone, Debug, PartialEq)]
pub struct Arranged {
    reads: u64,
    mode: Mode,
    flat: bool,
    order: (SortKey, bool, GroupBy),
    closed: Arc<HashSet<String>>,
    shown: (bool, bool, Vec<String>),
    filter: String,
}

impl Arranged {
    /// How `tab` is arranged now.
    pub fn of(tab: &Tab) -> Self {
        let settings = &tab.settings;
        Self {
            reads: tab.reads(),
            mode: tab.mode(),
            flat: tab.flat,
            order: (settings.sort, settings.desc, settings.group),
            closed: Arc::clone(&tab.closed),
            shown: (
                settings.show_folders,
                settings.show_files,
                settings.only_types.clone(),
            ),
            filter: tab.filter.text.trim().to_owned(),
        }
    }

    /// Whether the same things are only arranged another way in `next`.
    pub fn turns_into(&self, next: &Self) -> bool {
        self != next && (self.reads, self.mode, self.flat) == (next.reads, next.mode, next.flat)
    }
}

/// How far an item is from its place, and how much of it can be seen.
enum Way {
    From(Live<[f32; 2]>),
    Up(Live<f32>),
}

/// Items on their way.
pub struct Glide {
    ways: HashMap<u32, Way>,
    /// Whether they were told to go: they are drawn where they were first.
    is_off: bool,
}

/// Where an item is in a list, across it and down.
fn spot(laid: &Laid, place: usize) -> Option<[f64; 2]> {
    let [down, across] = laid.flow.spot(place)?;
    Some(if laid.along {
        [down, across]
    } else {
        [across, down]
    })
}

/// How far a list will be: where the item the keyboard is at is moved into sight if it has to.
fn scroll_to_be(tab: &Tab, laid: &Laid, long: f64) -> f64 {
    let most = (laid.flow.height() - long).max(0.0);
    let now = f64::from(tab.scroll).min(most);
    let cursor = tab
        .choice
        .cursor
        .filter(|_| tab.glance == Some(Glance::Cursor));
    let span = cursor.and_then(|id| laid.flow.span(tab.view.place(id)?));
    let [from, to] = span.unwrap_or([now, now]);
    if from < now { from } else { now.max(to - long) }
}

impl Glide {
    /// From how `tab` was when it showed `old` to how it is now.
    fn new(tab: &Tab, old: &View, look: &Look, room: [f32; 2]) -> Option<Self> {
        let (was, is) = (super::lay_view(tab, old, look, room), lay(tab, look, room));
        let long = f64::from(if is.along { room[0] } else { room[1] });
        let next = scroll_to_be(tab, &is, long);
        let first = is.flow.nearest(next, 0.0)?;
        let last = is.flow.nearest(next + long, f32::MAX)?;
        let seen: Range<usize> = first..(last + 1).min(first + MOST);
        let moved = f64::from(tab.scroll) - next;
        let ways = tab.view.items.get(seen.clone())?.iter().zip(seen);
        let ways = ways.filter_map(|(id, place)| {
            let to = spot(&is, place)?;
            let from = old.place(*id).and_then(|place| spot(&was, place));
            let from = from.map(|from| {
                let [x, y] = [from[0] - to[0], from[1] - to[1]];
                // The whole list may have moved under them as well.
                if is.along {
                    [x - moved, y]
                } else {
                    [x, y - moved]
                }
            });
            let near = from.filter(|[x, y]| x.hypot(*y) <= long * FAR);
            #[expect(clippy::cast_possible_truncation, reason = "points on a screen")]
            let way = match near.map(|by| by.map(|by| by as f32)) {
                Some([0.0, 0.0]) => return None,
                Some(by) => Way::From(Live::new(by)),
                None => Way::Up(Live::new(0.0)),
            };
            Some((*id, way))
        });
        let ways: HashMap<u32, Way> = ways.collect();
        (!ways.is_empty()).then_some(Self {
            ways,
            is_off: false,
        })
    }
}

/// `el`, the item `id` of the list of `tab`, on its way.
pub(super) fn glides(tab: &Tab, id: u32, el: El) -> El {
    let curve = Curve::tween(TIME, Easing::EASE_OUT);
    match tab.glide.as_ref().and_then(|glide| glide.ways.get(&id)) {
        Some(Way::From(by)) => el.live_offset(by.smooth_with(curve)),
        Some(Way::Up(seen)) => el.live_opacity(seen.smooth_with(curve)),
        None => el,
    }
}

impl App {
    /// Whether items are drawn where they were and set off with the next frame.
    #[cfg(test)]
    pub fn is_about_to_glide(&self) -> bool {
        let mut tabs = self.panels.iter().map(crate::panel::Panel::tab);
        tabs.any(|tab| tab.before.is_some() || tab.glide.as_ref().is_some_and(|it| !it.is_off))
    }

    /// Items of lists that were arranged anew begin where they were, and set off once that is
    /// drawn.
    pub fn poll_glides(&mut self, tx: &mut Tx) {
        let look = std::rc::Rc::clone(&self.look);
        for panel in self.panels.iter_mut() {
            let room = panel.room;
            let tab = panel.tab_mut();
            if let Some(glide) = tab.glide.as_mut().filter(|glide| !glide.is_off) {
                glide.is_off = true;
                for way in glide.ways.values() {
                    match way {
                        Way::From(by) => by.set([0.0; 2]),
                        Way::Up(seen) => seen.set(1.0),
                    };
                }
            }
            let Some(old) = tab.before.take() else {
                continue;
            };
            // It stays as far down as it is. By itself it would follow the row at its top, which can
            // be the last one now.
            let goes = tab
                .glance
                .filter(|to| *to != Glance::Cursor || tab.choice.cursor.is_some());
            if goes.is_none() {
                tab.glance = Some(Glance::To(tab.scroll));
            }
            let moves = !look.still && tab.mode().has_sizes() && room[1] > 0.0;
            tab.glide = moves.then(|| Glide::new(tab, &old, &look, room)).flatten();
            if tab.glide.is_some() {
                tx.wake_after_key(SET_OFF, std::time::Duration::ZERO);
            }
        }
    }
}

impl Tab {
    /// Remembers how the list was when it is only arranged another way by the `view` that comes.
    pub(crate) fn arranges(&mut self) -> Option<Arc<View>> {
        let next = Arranged::of(self);
        let turns = self
            .arranged
            .as_ref()
            .is_some_and(|last| last.turns_into(&next));
        self.arranged = Some(next);
        // Whatever comes in between is there at once.
        self.glide = None;
        turns.then(|| Arc::clone(&self.view))
    }
}
