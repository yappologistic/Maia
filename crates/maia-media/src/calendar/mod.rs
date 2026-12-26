//! The pictures of a folder by the day they were taken, a month at a time.

mod date;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime};

use maia_base::work::{Cancel, CancelOnDrop, start};
use maia_base::{Wake, time};

use crate::facts::Facts;

pub use date::{Date, Month};

/// How often days are sent while dates are still being read: often enough to see it move.
const AGAIN: Duration = Duration::from_millis(250);
/// After this, a picture whose date is still being read goes by when its file changed.
const PATIENCE: Duration = Duration::from_secs(30);

/// A picture to be put on its day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    /// Where it is.
    pub path: Arc<Path>,
    /// When its file was changed, for one that does not say when it was taken.
    pub modified: Option<SystemTime>,
}

/// The pictures of each day, by their place in the list, in the order they were taken.
type Days = BTreeMap<Date, Vec<u32>>;

struct Grouped {
    days: Days,
    done: bool,
}

/// The calendar: which month is shown, which days are picked.
#[derive(Debug)]
pub struct Calendar {
    shots: Arc<[Shot]>,
    days: Days,
    news: Receiver<Grouped>,
    _stop: CancelOnDrop,
    reading: bool,
    month: Option<Month>,
    cursor: Option<Date>,
    /// Where a run of days began.
    anchor: Option<Date>,
    picked: BTreeSet<Date>,
    /// Whether the person has moved in it. Then the month stays as more dates come.
    moved: bool,
}

impl std::fmt::Debug for Grouped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Grouped({} days, done: {})", self.days.len(), self.done)
    }
}

impl Calendar {
    /// Begins to put `shots` on their days, as `facts` finds out about them.
    pub fn new(shots: Vec<Shot>, facts: Arc<Facts>, wake: Wake) -> Self {
        let shots: Arc<[Shot]> = shots.into();
        let (send, news) = channel();
        let stop = Cancel::new();
        let (work, cancel) = (Arc::clone(&shots), stop.clone());
        let started = start("calendar", move || {
            group(&work, &facts, &send, &cancel, &wake);
        });
        Self {
            shots,
            days: Days::new(),
            news,
            _stop: CancelOnDrop(stop),
            reading: started.is_some(),
            month: None,
            cursor: None,
            anchor: None,
            picked: BTreeSet::new(),
            moved: false,
        }
    }

    /// Takes in what was found out meanwhile. True when there was something.
    pub fn poll(&mut self) -> bool {
        let Some(grouped) = self.news.try_iter().last() else {
            return false;
        };
        self.days = grouped.days;
        self.reading = !grouped.done;
        // On the latest day with pictures, until the person goes elsewhere.
        if !self.moved
            && let Some(&last) = self.days.keys().next_back()
        {
            self.month = Some(last.month());
            self.cursor = Some(last);
        }
        true
    }

    /// All pictures, in the order they were given.
    pub fn shots(&self) -> &[Shot] {
        &self.shots
    }

    /// Whether dates are still being read.
    pub fn is_reading(&self) -> bool {
        self.reading
    }

    /// The month on show. None until the first dates are known.
    pub fn month(&self) -> Option<Month> {
        self.month
    }

    /// The day the keys are on.
    pub fn cursor(&self) -> Option<Date> {
        self.cursor
    }

    /// Whether the person has moved in it, so that the cursor means something to them.
    pub fn has_moved(&self) -> bool {
        self.moved
    }

    /// Whether a day is picked.
    pub fn is_picked(&self, date: Date) -> bool {
        self.picked.contains(&date)
    }

    /// The pictures of a day as places in [`Self::shots`], in the order they were taken.
    pub fn on(&self, date: Date) -> &[u32] {
        self.days.get(&date).map_or(&[], Vec::as_slice)
    }

    /// How many pictures the month on show has.
    pub fn in_month(&self) -> usize {
        self.month.map_or(0, |month| {
            let days = self.days.range(month.first()..month.moved(1).first());
            days.map(|(_, shots)| shots.len()).sum()
        })
    }

    /// The pictures of the days that are picked, day after day.
    pub fn picked(&self) -> Vec<u32> {
        self.picked
            .iter()
            .flat_map(|&day| self.on(day))
            .copied()
            .collect()
    }

    /// The picture to open: the first one picked, or the first of the day the keys are on.
    pub fn first(&self) -> Option<&Shot> {
        let days = self.picked.iter().copied().chain(self.cursor);
        let place = days.flat_map(|day| self.on(day)).next()?;
        self.shots.get(*place as usize)
    }

    /// Shows another month: 1 for the next one, -1 for the one before.
    pub fn turn(&mut self, months: i64) {
        self.moved = true;
        self.month = self.month.map(|month| month.moved(months));
    }

    /// Goes some days on or back and picks that day; with `run`, all from where the run began.
    /// It does not go beyond the first and the last day with pictures.
    pub fn step(&mut self, days: i64, run: bool) {
        let (first, last) = (self.days.keys().next(), self.days.keys().next_back());
        let (Some(&first), Some(&last)) = (first, last) else {
            return;
        };
        let from = self.cursor.unwrap_or(last);
        let to = from.moved(days);
        self.pick(to.clamp(first.min(from), last.max(from)), run);
    }

    /// Picks a day; with `run`, all days with pictures from where the run began.
    pub fn pick(&mut self, date: Date, run: bool) {
        self.moved = true;
        self.cursor = Some(date);
        self.month = Some(date.month());
        let from = self.anchor.filter(|_| run).unwrap_or(date);
        self.anchor = Some(from);
        let (from, to) = (from.min(date), from.max(date));
        self.picked = self.days.range(from..=to).map(|(&day, _)| day).collect();
    }
}

/// Puts the pictures on their days: those whose date is known at once, the others as it comes.
fn group(shots: &[Shot], facts: &Facts, send: &Sender<Grouped>, cancel: &Cancel, wake: &Wake) {
    let changed = |shot: &Shot| shot.modified.map_or(0, time::seconds);
    let mut moments: Vec<i64> = shots.iter().map(changed).collect();
    let mut unknown: Vec<u32> = (0..shots.len() as u32).collect();
    let begun = Instant::now();
    loop {
        unknown.retain(|&place| {
            let place = place as usize;
            let Some(fact) = shots.get(place).and_then(|shot| facts.get(&shot.path)) else {
                return true;
            };
            if let (Some(taken), Some(moment)) = (fact.taken, moments.get_mut(place)) {
                *moment = taken;
            }
            false
        });
        let done = unknown.is_empty() || begun.elapsed() > PATIENCE;
        let mut order: Vec<(i64, u32)> = moments.iter().copied().zip(0..).collect();
        order.sort_unstable();
        let mut days = Days::new();
        for (moment, place) in order {
            let day = Date::from_day(time::local_day(moment));
            days.entry(day).or_default().push(place);
        }
        if cancel.is_cancelled() || send.send(Grouped { days, done }).is_err() {
            return;
        }
        wake.wake();
        if done {
            return;
        }
        std::thread::sleep(AGAIN);
    }
}
