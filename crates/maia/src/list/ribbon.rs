//! The years beside the bar of a list in the order of a date, and the month while it is dragged.

use std::cell::Cell;
use std::rc::Rc;

use maia_base::time;
use maia_fs::group::MONTHS;
use maia_fs::listing::Item;
use maia_fs::look::{GroupBy, SortKey};
use maia_ui::{Look, line, style};
use rune::{El, Live, LiveText, PointerEvent, ScrollPos, Tx};

use crate::app::App;
use crate::knowledge::Knowledge;
use crate::panel::Panel;
use crate::panels::Id;
use crate::tab::Tab;

/// How far from the right edge the pointer asks for the years: the width of the bar.
const STRIP: f32 = 16.0;
/// How far the ground of the years reaches from the right edge. The bar itself stays free.
const GROUND: f32 = 68.0;
/// The height of a year, and of the month.
const YEAR: f32 = 18.0;
const MONTH: f32 = 28.0;
/// Lists shorter than this many screens have none: there is little to travel.
const SCREENS: f32 = 2.5;
/// Items looked at to find where the years begin. The rest is looked at only between two of them
/// that are of different years.
const LOOKED: usize = 10_000;

/// Where years begin: the place among the items, and the year.
type Marks = Rc<[(usize, i32)]>;

/// The ribbon of one panel. As long as nobody points at the bar it is only two answers of no.
#[derive(Default)]
pub struct Ribbon {
    /// Whether the pointer is at the bar, and whether the bar is held.
    pointed: bool,
    held: bool,
    /// How high everything listed is, with the room after it.
    long: f32,
    /// The years of the tab with this number and version.
    known: Cell<Option<(u64, u64, Marks)>>,
    /// The month in the middle of the list, and how far down it is said.
    month: Option<(LiveText, Live<[f32; 2]>)>,
}

impl Ribbon {
    /// Whether it is on screen.
    fn is_shown(&self) -> bool {
        self.pointed || self.held
    }
}

/// The key of the list when it is one with years.
fn date_of(tab: &Tab) -> Option<SortKey> {
    let key = tab.settings.sort;
    let grouped = match tab.settings.group {
        GroupBy::None => true,
        GroupBy::Modified => key == SortKey::Modified,
        GroupBy::Created => key == SortKey::Created,
        GroupBy::Accessed => key == SortKey::Accessed,
        GroupBy::Taken => key == SortKey::Taken,
        _ => false,
    };
    let dated = matches!(
        key,
        SortKey::Modified | SortKey::Created | SortKey::Accessed | SortKey::Taken
    );
    // In a tree every folder has an order of its own.
    (dated && grouped && !tab.is_tree() && tab.mode() != super::Mode::Names).then_some(key)
}

/// The moment an item is ordered by.
fn moment(facts: &Knowledge, tab: &Tab, key: SortKey, id: u32, item: &Item<'_>) -> Option<i64> {
    let nanos = match key {
        SortKey::Modified => item.modified(),
        SortKey::Created => item.created(),
        SortKey::Accessed => item.accessed(),
        _ => {
            let path = tab.path_of(id)?;
            return facts.inside_of(item, &path)?.taken;
        }
    };
    nanos.map(|at| at.div_euclid(1_000_000_000))
}

/// Where the years begin among `count` items, of which `year` tells the year.
fn marks(count: usize, year: impl Fn(usize) -> Option<i32>) -> Vec<(usize, i32)> {
    let step = count.div_ceil(LOOKED).max(1);
    let mut marks: Vec<(usize, i32)> = Vec::new();
    let mut last = 0;
    for at in (0..count).step_by(step) {
        let now = year(at);
        if now.is_none() || now == marks.last().map(|(_, year)| *year) {
            last = at;
            continue;
        }
        for at in last..=at {
            if let Some(year) = year(at)
                && marks.last().is_none_or(|(_, known)| *known != year)
            {
                marks.push((at, year));
            }
        }
        last = at;
    }
    marks
}

impl App {
    /// The pointer is over the list of `id`, which is `wide` points wide, or holds its bar.
    pub(super) fn ribbon_pointed(&mut self, id: Id, wide: f32, at: PointerEvent, tx: &mut Tx) {
        let Some(panel) = self.panels.get_mut(id) else {
            return;
        };
        let dated = date_of(panel.tab()).is_some();
        let ribbon = &mut panel.ribbon;
        // The hand that has the bar can go anywhere.
        let held = at.pressing && ribbon.is_shown();
        let pointed = dated && !at.pressing && at.x >= wide - STRIP;
        if (pointed, held) == (ribbon.pointed, ribbon.held) {
            // The pointer goes over a list all the time.
            tx.live_only();
            return;
        }
        (ribbon.pointed, ribbon.held) = (pointed, held);
    }

    /// The pointer left the list.
    pub(super) fn ribbon_left(&mut self, id: Id, tx: &mut Tx) {
        let ribbon = self.panels.get_mut(id).map(|panel| &mut panel.ribbon);
        match ribbon.filter(|ribbon| ribbon.is_shown() && !tx.pressing()) {
            Some(ribbon) => (ribbon.pointed, ribbon.held) = (false, false),
            None => tx.live_only(),
        }
    }

    /// The list moved: the month goes along.
    pub(super) fn ribbon_moved(&mut self, id: Id, at: &ScrollPos) {
        let Some(panel) = self.panels.get_mut(id) else {
            return;
        };
        panel.ribbon.long = at.max[1] + at.viewport[1];
        if panel.ribbon.is_shown() {
            self.say_month(id, at);
        }
    }

    /// The years of `tab`, which `ribbon` belongs to, found once for every order it has.
    fn years_of(&self, tab: &Tab, ribbon: &Ribbon) -> Option<Marks> {
        let key = date_of(tab)?;
        let known = ribbon.known.take();
        let is_new =
            |(id, version, _): &(u64, u64, Marks)| (*id, *version) == (tab.id, tab.version);
        let known = known.filter(is_new).unwrap_or_else(|| {
            let facts = &*self.engines.knowledge;
            let year = |at: usize| {
                let id = *tab.view.items.get(at)?;
                Some(time::local(moment(facts, tab, key, id, &tab.item(id)?)?).year)
            };
            let marks = marks(tab.view.items.len(), year);
            (tab.id, tab.version, marks.into())
        });
        let marks = Rc::clone(&known.2);
        ribbon.known.set(Some(known));
        Some(marks)
    }

    /// Says the month of what is in the middle of the list, beside the bar.
    fn say_month(&mut self, id: Id, at: &ScrollPos) {
        let Some(panel) = self.panels.get(id) else {
            return;
        };
        let (tab, high) = (panel.tab(), at.viewport[1]);
        let Some(key) = date_of(tab) else { return };
        let laid = super::lay(tab, &self.look, panel.room);
        let middle = f64::from(at.offset[1] + high * 0.5 - laid.inset[0]);
        let id_there = laid
            .flow
            .nearest(middle, 0.0)
            .and_then(|place| tab.view.items.get(place).copied());
        let there = id_there.and_then(|id| {
            let there = moment(&self.engines.knowledge, tab, key, id, &tab.item(id)?)?;
            let there = time::local(there);
            let month = MONTHS.get(there.month.checked_sub(1)? as usize)?;
            Some(format!("{month} {}", there.year))
        });
        let share = (at.offset[1] / at.max[1].max(1.0)).clamp(0.0, 1.0);
        let down = [0.0, share * (high - MONTH)];
        let Some(panel) = self.panels.get_mut(id) else {
            return;
        };
        let words = there.unwrap_or_default();
        let (month, place) = panel
            .ribbon
            .month
            .get_or_insert_with(|| (LiveText::new(""), Live::new(down)));
        month.set(words);
        place.snap(down);
    }
}

/// The ribbon of `panel` over the right edge of its list, which is `room` large and begins
/// `above` points down.
pub(super) fn ribbon(app: &App, panel: &Panel, room: [f32; 2], above: f32) -> Option<El> {
    let (look, ribbon, tab) = (&app.look, &panel.ribbon, panel.tab());
    let high = room[1] - above;
    if !ribbon.is_shown() || ribbon.long < high * SCREENS {
        return None;
    }
    let marks = app.years_of(tab, ribbon).filter(|marks| marks.len() > 1)?;
    let c = &look.colors;
    let laid = super::lay(tab, look, panel.room);
    let mut low = f32::MIN;
    let years = marks.iter().filter_map(|(place, year)| {
        let [top, _] = laid.flow.span(*place)?;
        #[expect(clippy::cast_possible_truncation, reason = "points on a screen")]
        let down = (top / f64::from(ribbon.long) * f64::from(high)) as f32;
        // One that has no room is left out. The next one stands where it begins.
        let top = down.clamp(4.0, (high - YEAR - 4.0).max(4.0));
        if top < low {
            return None;
        }
        low = top + YEAR + 2.0;
        Some(
            rune::row()
                .key(format!("year/{place}"))
                .pin(None, Some(top), Some(STRIP), None)
                .h(YEAR)
                .gap(6.0)
                .items_center()
                .child(line(year.to_string(), style::META, c.quiet))
                .child(rune::el().size(6.0, 1.0).fill(c.faint)),
        )
    });
    let years: Vec<El> = years.collect();
    let month = ribbon.month.as_ref().filter(|_| ribbon.held);
    let month = month.map(|(words, down)| month_at(look, words, down));
    let ground = rune::el()
        .key("ribbon/ground")
        .pin(None, Some(0.0), Some(STRIP - 2.0), Some(0.0))
        .w(GROUND - STRIP + 2.0)
        .fill(c.sheet)
        .child(
            rune::el()
                .pin(Some(0.0), Some(0.0), None, Some(0.0))
                .w(1.0)
                .fill(c.line),
        );
    Some(
        rune::el()
            .key("ribbon")
            .pin(Some(0.0), Some(above), Some(0.0), Some(0.0))
            .inert()
            .a11y_hidden()
            .transition(if look.still {
                rune::Transition::none()
            } else {
                rune::Transition::opacity()
            })
            .child(ground)
            .children(years)
            .children(month),
    )
}

/// The month beside the place where the bar is.
fn month_at(look: &Look, words: &LiveText, down: &Live<[f32; 2]>) -> El {
    let month = rune::row()
        .key("ribbon/month")
        .size(132.0, MONTH)
        .center()
        .child(line("", style::TEXT, look.colors.ink).live_text_reflow(words));
    look.float(month, style::CONTROL)
        .pin(None, Some(0.0), Some(GROUND + 8.0), None)
        .live_offset(down)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn years_begin_where_they_do_however_long_the_list_is() {
        let year = |at: usize| (at % 7 != 3).then_some(2026 - i32::try_from(at / 33_333).unwrap());
        let found = marks(100_000, year);
        let there = [(0, 2026), (33_333, 2025), (66_666, 2024), (99_999, 2023)];
        for (found, there) in found.iter().zip(there) {
            assert!(
                found.0.abs_diff(there.0) <= 1 && found.1 == there.1,
                "{found:?}"
            );
        }
        assert_eq!(marks(3, |_| None), []);
    }
}
