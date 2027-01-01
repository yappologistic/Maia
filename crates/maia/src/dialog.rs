//! What is asked or shown over the window. Each dialog is a type of its own that keeps its own
//! state; the window knows only that one is open.

use std::any::Any;
use std::collections::VecDeque;

use maia_ui::Look;
use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};

use crate::app::App;
use crate::early::Early;
use crate::keys::types;

/// Something over the window.
pub trait Dialog: Any {
    /// How it is drawn.
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El;

    /// A key before anything else gets it: [`News::None`] leaves it to the fields and buttons.
    /// Escape closes a dialog by itself. `app` has no dialog open meanwhile, as in `poll`.
    fn key(&mut self, _app: &mut App, _event: &KeyEvent, _tx: &mut Tx) -> News {
        News::None
    }

    /// Takes in what came in the background. `app` has no dialog open meanwhile; one that it
    /// opens replaces this one.
    fn poll(&mut self, _app: &mut App, _tx: &mut Tx) -> News {
        News::None
    }

    /// Whether the key `event` can do its work only once something that is on its way is there. It
    /// waits for that then.
    fn waits(&self, _event: &KeyEvent, _tx: &Tx) -> bool {
        false
    }

    /// `letter` was typed while no field has the keyboard, as after a press of a button. A dialog
    /// that finds things takes it into the field for that. True when it did.
    fn typed(&mut self, _app: &mut App, _letter: &str, _tx: &mut Tx) -> bool {
        false
    }

    /// Whether it is drawn as a page that fills the window. A page stays in sight under a dialog
    /// that is opened from it.
    fn is_page(&self, _look: &Look) -> bool {
        false
    }

    /// Whether a job did nothing yet and waits for the answer. The window does not close by itself
    /// over that.
    fn holds_a_job(&self) -> bool {
        false
    }

    /// Whether something it shows is still on its way.
    #[cfg(test)]
    fn is_busy(&self) -> bool {
        false
    }
}

/// What came of asking a dialog for something new.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// Nothing.
    None,
    /// There is something to draw.
    Some,
    /// It is done and goes away.
    Close,
}

impl News {
    /// Something to draw when `there_is`.
    pub fn when(there_is: bool) -> Self {
        if there_is { Self::Some } else { Self::None }
    }
}

/// Dialogs under the one that is open, which come back when it closes. Few are ever opened from
/// each other; more than this is a circle.
const BENEATH: usize = 4;

/// A dialog over another, before it is there.
#[derive(Default)]
pub struct Beneath {
    all: Vec<Box<dyn Dialog>>,
    /// The next one opened leaves the one that is open under it.
    keeps: bool,
    /// Those that came while the person was at another one. Each opens when no other is.
    next: VecDeque<Box<dyn Dialog>>,
    /// The one that is open was not drawn yet.
    is_new: bool,
    /// Whether the one that is open came by itself.
    came: Came,
}

/// Whether a dialog came by itself, and not because the person has just asked for it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Came {
    #[default]
    No,
    /// Nobody has looked at the clock yet.
    Now,
    /// At this time of the window's clock.
    At(f64),
}

/// What comes by itself is answered only once it was there for this many seconds. A second press
/// was meant for the one before it.
const UNREAD: f64 = 1.0;

impl App {
    /// Opens `dialog` in place of all that are open. Those that wait for their turn still do.
    pub fn show(&mut self, dialog: impl Dialog) {
        self.over.popup = None;
        let next = std::mem::take(&mut self.over.beneath.next);
        self.over.beneath = Beneath {
            next,
            ..Beneath::default()
        };
        self.uncover(Box::new(dialog));
    }

    /// Opens `dialog` over the one that is open, which comes back when it closes.
    pub fn show_over(&mut self, dialog: impl Dialog) {
        self.over.popup = None;
        match self.over.dialog.take() {
            Some(under) => self.over.beneath.put(under),
            // It is at work now, and is put there once it is done.
            None => self.over.beneath.keeps = true,
        }
        self.uncover(Box::new(dialog));
    }

    fn uncover(&mut self, dialog: Box<dyn Dialog>) {
        self.input.early = None;
        self.over.beneath.is_new = true;
        self.over.beneath.came = Came::No;
        self.over.dialog = Some(dialog);
        self.tab_mut().choose_no_other();
        if self.look.is_mac() {
            self.look_at_mark();
        }
    }

    /// Opens `dialog`, or once the one that is open is closed: for what was asked for a while ago
    /// and is known only now. Nobody loses what they type meanwhile.
    pub fn show_next(&mut self, dialog: impl Dialog) {
        if self.over.dialog.is_none() {
            self.show(dialog);
            self.comes_up();
        } else if self.can_ask_next() {
            self.over.beneath.next.push_back(Box::new(dialog));
        }
    }

    /// A question of a job is there without having been asked for, maybe under a press that was meant
    /// for what was there before.
    fn comes_up(&mut self) {
        let open = self.over.dialog.as_ref();
        if open.is_some_and(|open| open.holds_a_job()) {
            self.over.beneath.came = Came::Now;
        }
    }

    /// Whether [`show_next`](Self::show_next) has room for one more.
    pub fn can_ask_next(&self) -> bool {
        self.over.beneath.next.len() < BENEATH
    }

    /// The dialog that is open, when it is a `T`.
    pub fn dialog_as<T: Dialog>(&mut self) -> Option<&mut T> {
        let dialog: &mut dyn Any = self.over.dialog.as_deref_mut()?;
        dialog.downcast_mut()
    }

    /// The same, to draw it: also when it is a page under the one that is open.
    pub fn dialog_ref<T: Dialog>(&self) -> Option<&T> {
        let open = self.over.dialog.as_deref().into_iter();
        let mut drawn = open.chain(self.page_beneath());
        drawn.find_map(|dialog| (dialog as &dyn Any).downcast_ref())
    }

    /// The page that the dialog that is open was opened from, over whatever dialogs in between.
    pub fn page_beneath(&self) -> Option<&dyn Dialog> {
        self.over.dialog.as_ref()?;
        let mut under = self.over.beneath.all.iter().rev().map(AsRef::as_ref);
        under.find(|under| under.is_page(&self.look))
    }

    /// Whether a page fills the window, so that nothing under it is seen.
    pub(crate) fn is_covered(&self) -> bool {
        let open = self.over.dialog.as_deref();
        open.is_some_and(|open| open.is_page(&self.look)) || self.page_beneath().is_some()
    }

    /// Whether a dialog is open.
    pub(crate) fn is_asking(&self) -> bool {
        self.over.dialog.is_some()
    }

    /// What is typed in a field of the dialog that is open. A field that is on its way out still
    /// asks, and gets one that nobody sees.
    pub fn field_in<T: Dialog>(
        &mut self,
        of: impl FnOnce(&mut T) -> &mut TextEdit,
    ) -> &mut TextEdit {
        let dialog = self.over.dialog.as_deref_mut();
        let dialog = dialog.and_then(|dialog| (dialog as &mut dyn Any).downcast_mut());
        match dialog {
            Some(dialog) => of(dialog),
            None => &mut self.input.nowhere,
        }
    }

    /// Whether a job waits for an answer, also under the dialog that is open, or something else came
    /// by itself and is not answered.
    pub(crate) fn has_waiting(&self) -> bool {
        let beneath = &self.over.beneath;
        let mut asked = self.over.dialog.iter().chain(&beneath.all);
        beneath.came != Came::No
            || !beneath.next.is_empty()
            || asked.any(|dialog| dialog.holds_a_job())
    }

    /// Whether the dialog that is open came by itself a moment ago.
    pub fn is_unread(&self, tx: &Tx) -> bool {
        match self.over.beneath.came {
            Came::No => false,
            Came::Now => true,
            Came::At(came) => tx.clock() - came < UNREAD,
        }
    }

    /// Closes the dialog that is open without an answer, unless nobody can have read it yet: what a
    /// job asks about was not done, and nothing else says so.
    pub fn give_up_dialog(&mut self, tx: &mut Tx) {
        if !self.is_unread(tx) {
            self.close_dialog();
        }
    }

    /// Closes the dialog that is open.
    pub fn close_dialog(&mut self) {
        self.input.early = None;
        self.over.beneath.came = Came::No;
        self.over.dialog = self.over.beneath.all.pop();
        self.comes_up();
    }

    /// Lets the dialog that is open work on the window, when it is a `T`.
    pub fn in_dialog<T: Dialog>(&mut self, work: impl FnOnce(&mut T, &mut Self) -> News) -> bool {
        self.with_dialog(|dialog, app| {
            let dialog = (dialog as &mut dyn Any).downcast_mut();
            dialog.map_or(News::None, |dialog| work(dialog, app))
        })
    }

    pub(crate) fn poll_dialog(&mut self, tx: &mut Tx) -> bool {
        // Not as one closes: what closed it may open another.
        let comes = self.over.dialog.is_none() && !self.over.beneath.next.is_empty();
        if comes {
            self.over.popup = None;
            self.over.dialog = self.over.beneath.next.pop_front();
            self.over.beneath.came = Came::Now;
        }
        if self.over.beneath.came == Came::Now {
            self.over.beneath.came = Came::At(tx.clock());
        }
        let is_new = std::mem::take(&mut self.over.beneath.is_new);
        self.engines.end_errands(is_new);
        self.with_dialog(|dialog, app| dialog.poll(app, tx)) || comes
    }

    /// Gives a key to the dialog that is open. True when it took it.
    pub(crate) fn dialog_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self.dialog_waits(event, tx) {
            self.input.early = Some(Early::Dialog(event.clone()));
            return true;
        }
        self.with_dialog(|dialog, app| {
            let news = dialog.key(app, event, tx);
            match &event.key {
                Key::Text(letter)
                    if news == News::None
                        && letter != " "
                        && types(event.mods)
                        && !tx.text_focused() =>
                {
                    News::when(dialog.typed(app, letter, tx))
                }
                _ => news,
            }
        })
    }

    /// Whether the dialog that is open can do what the key is for only later.
    pub(crate) fn dialog_waits(&self, event: &KeyEvent, tx: &Tx) -> bool {
        let dialog = self.over.dialog.as_ref();
        dialog.is_some_and(|dialog| dialog.waits(event, tx))
    }

    fn with_dialog(&mut self, with: impl FnOnce(&mut dyn Dialog, &mut Self) -> News) -> bool {
        let Some(mut dialog) = self.over.dialog.take() else {
            return false;
        };
        let news = with(dialog.as_mut(), self);
        let keeps = std::mem::take(&mut self.over.beneath.keeps);
        if self.over.dialog.is_some() {
            if keeps && news != News::Close {
                self.over.beneath.put(dialog);
            }
        } else if news == News::Close {
            self.close_dialog();
        } else {
            self.over.dialog = Some(dialog);
        }
        news != News::None
    }
}

impl Beneath {
    fn put(&mut self, dialog: Box<dyn Dialog>) {
        if self.all.len() < BENEATH {
            self.all.push(dialog);
        }
    }
}

#[cfg(test)]
mod tests {
    use maia_config::Command;

    use crate::tests::Stage;

    #[test]
    fn a_late_answer_waits_until_the_dialog_that_is_open_is_closed() {
        let mut stage = Stage::new(&["a.txt"]);
        stage.run(Command::SaveLayout);
        stage.write("work");
        // Asked for before, it is known only now.
        for (at, program) in ["git", "ffmpeg"].into_iter().enumerate() {
            stage.app().show_missing(program);
            stage.comes_to("the answer", |stage| {
                stage.app().over.beneath.next.len() > at
            });
        }
        assert!(!stage.shows("git"), "nothing takes the place of the field");
        stage.write("bench");
        stage.press("enter");
        assert!(stage.app().saved.layouts.contains_key("workbench"));
        stage.sees("Install git");
        stage.press("escape");
        stage.sees("Install ffmpeg");
        stage.press("escape");
        assert!(stage.app().over.dialog.is_none());
    }
}
