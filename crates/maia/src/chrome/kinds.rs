//! The small ring at the foot of a panel: what kinds of things the list is made of.

use std::cell::Cell;
use std::f32::consts::TAU;
use std::rc::Rc;

use maia_fs::kind::Kind;
use maia_ui::Look;
use rune::{Color, El, Shape};

use crate::panel::Panel;
use crate::signs;
use crate::tab::Tab;

/// The size of the ring, and how thick it is.
const SIDE: f32 = 14.0;
const THICK: f32 = 3.0;
/// Items looked at, spread over the list. More would not be seen in a ring this small, and it is
/// counted anew with every letter typed in the filter.
const LOOKED: usize = 20_000;
/// Kinds named when it is pointed at. The others are the smallest.
const NAMED: usize = 8;

/// The kinds of what a list shows, from the most to the fewest, with their shares.
type Shares = Rc<[(Kind, f32)]>;

/// The shares of the list a panel drew last, by its tab and version.
#[derive(Default)]
pub struct Kinds(Cell<Option<(u64, u64, Shares)>>);

impl Kinds {
    fn of(&self, tab: &Tab) -> Shares {
        let known = self.0.take();
        let is_new =
            |(id, version, _): &(u64, u64, Shares)| (*id, *version) == (tab.id, tab.version);
        let known = known
            .filter(is_new)
            .unwrap_or_else(|| (tab.id, tab.version, shares(tab)));
        let shares = Rc::clone(&known.2);
        self.0.set(Some(known));
        shares
    }
}

fn shares(tab: &Tab) -> Shares {
    let items = &tab.view.items;
    let step = items.len().div_ceil(LOOKED).max(1);
    let mut counts = Kind::ALL.map(|kind| (kind, 0_u16));
    let mut all = 0_u16;
    for item in items.iter().step_by(step).filter_map(|id| tab.item(*id)) {
        let kind = item.kind();
        if let Some((_, count)) = counts.iter_mut().find(|(known, _)| *known == kind) {
            *count += 1;
            all += 1;
        }
    }
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let there = counts.iter().filter(|(_, count)| *count > 0);
    let shares = there.map(|(kind, count)| (*kind, f32::from(*count) / f32::from(all)));
    shares.collect()
}

fn color(look: &Look, kind: Kind) -> Color {
    if kind == Kind::Folder {
        // The front of a folder, as lists draw it.
        let c = &look.colors;
        c.accent.mix(Color::WHITE, if c.dark { 0.12 } else { 0.38 })
    } else {
        signs::of_kind(kind).color(look)
    }
}

/// "Pictures 45%".
fn said((kind, share): (Kind, f32)) -> String {
    let percent = (share * 100.0).round();
    if percent < 1.0 {
        format!("{} under 1%", kind.plural())
    } else {
        format!("{} {percent}%", kind.plural())
    }
}

/// The ring of what the tab in front of `panel` lists; nothing where that is nothing, or no files.
pub(super) fn ring(look: &Look, panel: &Panel) -> Option<El> {
    let tab = panel.tab();
    if crate::place::is_drawn(&tab.path) || tab.view.items.is_empty() {
        return None;
    }
    let shares = panel.kinds.of(tab);
    let mut shape = Shape::new();
    let mut from = 0.0;
    for (kind, share) in shares.iter() {
        let (ink, to) = (color(look, *kind), from + share);
        if *share >= 1.0 {
            // One outline all the way round would close over the middle.
            shape = shape
                .fill(slice(0.0, 0.52), ink)
                .fill(slice(0.5, 1.02), ink);
        } else {
            shape = shape.fill(slice(from, to), ink);
        }
        from = to;
    }
    let names: Vec<String> = shares.iter().take(NAMED).copied().map(said).collect();
    let ring = rune::el()
        .key("kinds")
        .size(SIDE, SIDE)
        .shape(shape)
        .role("img")
        .label(names.join(", "));
    Some(helped(look, ring, names))
}

/// `words` about what the tab in front of `panel` lists, which say its kinds when they are pointed
/// at: for a foot without the ring.
pub(super) fn told(look: &Look, panel: &Panel, words: El) -> El {
    let tab = panel.tab();
    if crate::place::is_drawn(&tab.path) || tab.view.items.is_empty() {
        return words;
    }
    let shares = panel.kinds.of(tab);
    let names = shares.iter().take(NAMED).copied().map(said);
    helped(look, words, names.collect())
}

/// `el`, which says each of `names` in a line of its own when it is pointed at.
fn helped(look: &Look, el: El, names: Vec<String>) -> El {
    let mut names = names.into_iter();
    match names.next().filter(|_| look.tooltips) {
        Some(first) => names.fold(el.help(first), El::help_row).help_above(),
        None => el,
    }
}

/// A ring as much of which is in the accent as `share` says, for work that goes on.
pub(super) fn share(look: &Look, share: f32) -> El {
    let c = &look.colors;
    let share = share.clamp(0.02, 0.98);
    let shape = Shape::new()
        .fill(slice(0.0, share), c.accent)
        .fill(slice(share, 1.0), c.press);
    rune::el().size(SIDE, SIDE).shape(shape).a11y_hidden()
}

/// The outline of the ring from one share of it to another, from the top on and clockwise.
fn slice(from: f32, to: f32) -> Vec<[f32; 2]> {
    /// Corners of a whole circle.
    const STEPS: f32 = 48.0;
    let steps = (((to - from) * STEPS).ceil() as u16).max(1);
    let point = |step: u16, radius: f32| {
        let turn = (from + (to - from) * f32::from(step) / f32::from(steps)) * TAU;
        let (across, down) = turn.sin_cos();
        [SIDE / 2.0 + radius * across, SIDE / 2.0 - radius * down]
    };
    let outside = (0..=steps).map(|step| point(step, SIDE / 2.0));
    let inside = (0..=steps).rev();
    outside
        .chain(inside.map(|step| point(step, SIDE / 2.0 - THICK)))
        .collect()
}
