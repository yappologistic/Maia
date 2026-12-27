//! Work off the thread that draws, and what the window does with its answer.

use std::sync::mpsc::{Receiver, TryRecvError};

use rune::Tx;

use crate::app::App;
use crate::panels::Id;

/// Asks for one answer; true once it was given, or will never be.
type Asking = Box<dyn FnMut(&mut App, &mut Tx) -> bool>;

/// Answers that are waited for.
#[derive(Default)]
pub struct Later(Vec<Asking>);

impl Later {
    /// Whether nothing is waited for.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl App {
    /// Runs `work` on another thread and gives what comes of it to `then`.
    pub fn later<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Tx) + 'static,
    ) {
        let answer = self.engines.errand(work);
        self.when(answer, then);
    }

    /// The same for what is written, which the window calls `doing` when it waits for it.
    pub fn write_then<T: Send + 'static>(
        &mut self,
        doing: String,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Tx) + 'static,
    ) {
        let answer = self.engines.write(doing, work);
        self.once(move || answer.try_recv(), then);
    }

    /// Gives `answer` to `then` once it is there.
    pub fn when<T: 'static>(
        &mut self,
        answer: Receiver<T>,
        then: impl FnOnce(&mut Self, T, &mut Tx) + 'static,
    ) {
        self.once(move || answer.try_recv(), then);
    }

    fn once<T: 'static>(
        &mut self,
        ask: impl Fn() -> Result<T, TryRecvError> + 'static,
        then: impl FnOnce(&mut Self, T, &mut Tx) + 'static,
    ) {
        let mut then = Some(then);
        self.later.0.push(Box::new(move |app, tx| match ask() {
            Ok(value) => {
                if let Some(then) = then.take() {
                    then(app, value, tx);
                }
                true
            }
            Err(why) => why == TryRecvError::Disconnected,
        }));
    }

    /// Runs `work` for the tab in front of the panel `id` and gives what comes of it to `then`,
    /// with that tab in front of its panel. It comes too late once the tab went elsewhere, or
    /// something else was asked for it.
    pub fn later_there<T: Send + 'static>(
        &mut self,
        id: Id,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Self, Id, T) + 'static,
    ) {
        let Some(tab) = self.tab_of_mut(id) else {
            return;
        };
        tab.trips += 1;
        let trip = (tab.id, tab.trips);
        self.later(work, move |app, value, _| {
            app.in_tab(trip, |app, id| then(app, id, value));
        });
    }

    /// Lets `work` have a tab in front of its panel, by its number and its trips, if it has made
    /// none since. Then the one is in front again that was.
    pub(crate) fn in_tab(&mut self, trip: (u64, u64), work: impl FnOnce(&mut Self, Id)) {
        let found = self.panels.iter().find_map(|panel| {
            let mut tabs = panel.tabs().iter();
            let at = tabs.position(|tab| (tab.id, tab.trips) == trip)?;
            Some((panel.id, at, panel.front()))
        });
        let Some((id, at, front)) = found else { return };
        if at == front {
            return work(self, id);
        }
        if let Some(panel) = self.panels.get_mut(id) {
            panel.show(at);
        }
        work(self, id);
        if let Some(panel) = self.panels.get_mut(id) {
            panel.show(front);
        }
        self.rewatch();
    }

    /// Does `then` as soon as the window is drawn, for scenes: they have nothing but the state.
    #[cfg(any(test, feature = "pictures"))]
    pub fn soon(&mut self, then: impl FnOnce(&mut Self, &mut Tx) + 'static) {
        let mut then = Some(then);
        self.later.0.push(Box::new(move |app, tx| {
            if let Some(then) = then.take() {
                then(app, tx);
            }
            true
        }));
    }

    /// Takes in the answers that came. True when there was one.
    pub(crate) fn poll_later(&mut self, tx: &mut Tx) -> bool {
        let mut waiting = std::mem::take(&mut self.later.0);
        let before = waiting.len();
        waiting.retain_mut(|asking| !asking(self, tx));
        let changed = waiting.len() != before;
        // What was asked for by an answer comes after what waited already.
        waiting.append(&mut self.later.0);
        self.later.0 = waiting;
        changed
    }
}
