//! The window as it is left. It is written while it is open too, so that it comes back after the
//! computer went off or Maia ended in some other way.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use maia_config::session::{self, Layout, Session};

use crate::app::App;
use crate::tab::Tab;

/// Seconds between a change and its writing. Going about in folders changes the window all the
/// time, and nobody misses the last few steps.
const PACE: f64 = 3.0;
/// How long a window that closes waits for what is being written.
const LAST: Duration = Duration::from_secs(2);

/// What is known of the window in the file.
#[derive(Debug)]
pub(super) struct Left {
    /// What was written last.
    known: Session,
    /// Whether this window writes it.
    leaves: bool,
    due: Option<f64>,
    writing: Option<Receiver<()>>,
}

impl Left {
    pub(super) fn new(known: Session, leaves: bool) -> Self {
        Self {
            known,
            leaves,
            due: None,
            writing: None,
        }
    }

    fn is_writing(&mut self) -> bool {
        let answer = self.writing.as_ref().map(Receiver::try_recv);
        let busy = answer.is_some_and(|answer| answer == Err(TryRecvError::Empty));
        if !busy {
            self.writing = None;
        }
        busy
    }
}

/// What is kept of a tab.
pub(crate) fn tab(tab: &Tab) -> session::Tab {
    session::Tab {
        path: tab.path.clone(),
        view: tab.own_view().clone(),
        flatten: tab.flat && tab.smart.is_none(),
        smart: tab.smart.as_ref().map(|smart| smart.id),
        pinned: tab.pinned,
    }
}

/// Whether [`tab`] would say the same, without making it: this is asked with every frame.
fn is_tab(tab: &Tab, known: &session::Tab) -> bool {
    tab.path == known.path
        && tab.pinned == known.pinned
        && (tab.flat && tab.smart.is_none()) == known.flatten
        && tab.smart.as_ref().map(|smart| smart.id) == known.smart
        && *tab.own_view() == known.view
}

impl App {
    /// The window with its size and its place.
    fn left(&self) -> Session {
        let mut layout = self.layout();
        if let Some(layout) = &mut layout {
            self.placed.note(layout);
        }
        Session {
            layout,
            sidebar: self.sidebar.open,
            sidebar_width: self.sidebar.width_to_keep(),
            terminal_height: self.terminal.height,
            page_share: self.pages.share(),
            page_fills: self.pages.fills,
            dark: self.dark,
        }
    }

    #[expect(clippy::float_cmp, reason = "it is the same number or another one")]
    fn is_left(&self, known: &Session) -> bool {
        known.sidebar == self.sidebar.open
            && known.sidebar_width == self.sidebar.width_to_keep()
            && known.terminal_height == self.terminal.height
            && known.page_share == self.pages.share()
            && known.page_fills == self.pages.fills
            && known.dark == self.dark
            && known
                .layout
                .as_ref()
                .is_some_and(|layout| self.is_layout(layout) && self.placed.is(layout))
    }

    fn is_layout(&self, known: &Layout) -> bool {
        let ids = self.panels.tree.leaves();
        let mut panels = ids.iter().filter_map(|id| self.panels.get(*id));
        let is_panel = |known: &session::Panel| {
            panels.next().is_some_and(|panel| {
                let tabs = panel.tabs();
                panel.front() == known.active
                    && panel.inspector == known.inspector
                    && tabs.len() == known.tabs.len()
                    && tabs
                        .iter()
                        .zip(&known.tabs)
                        .all(|(tab, it)| is_tab(tab, it))
            })
        };
        ids.len() == known.panels.len()
            && ids.get(known.active) == Some(&self.panels.active())
            && known.panels.iter().all(is_panel)
            && self.panels.tree.saved(&ids).as_ref() == Some(&known.tree)
    }

    /// Writes the window some seconds after it has changed, and says when that is. One that
    /// stays as it is asks for nothing.
    pub(super) fn write_left(&mut self, now: f64) -> Option<f64> {
        if !self.keep.left.leaves || self.picking.is_some() || self.keep.left.is_writing() {
            return None;
        }
        if self.is_left(&self.keep.left.known) {
            self.keep.left.due = None;
            return None;
        }
        let due = *self.keep.left.due.get_or_insert(now + PACE);
        if now < due {
            return Some(due);
        }
        let left = self.left();
        self.keep.left.known = left.clone();
        self.keep.left.due = None;
        let state = self.engines.around.state.clone();
        self.keep.left.writing = Some(self.engines.keep(move || {
            // The next change tries again, and the end of the window does.
            let _ = left.save(&state);
        }));
        None
    }

    /// Writes it as the window goes.
    pub(super) fn finish_left(&mut self) {
        if !self.keep.left.leaves {
            return;
        }
        if let Some(writing) = self.keep.left.writing.take() {
            let _ = writing.recv_timeout(LAST);
        }
        let _ = self.left().save(&self.engines.around.state);
    }
}
