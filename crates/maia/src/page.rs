//! What a panel can show besides a list or in place of it: the history of a repository, its
//! changes, a calendar. A page belongs to a tab and goes when the tab goes elsewhere.

mod aside;

use std::any::Any;
use std::path::Path;

use rune::{El, Icon, KeyEvent, Tx};

use crate::app::App;
use crate::dialog::News;
use crate::panel::Panel;
use crate::panels::{Id, Panels};

pub use aside::{Pages, Stand, beside, buttons, head};

/// A page in a tab. Each is a type of its own that keeps its own state.
pub trait Page: Any {
    /// What the tab is called while it is open.
    fn title(&self) -> String;

    /// The tab's sign.
    fn icon(&self) -> &'static Icon;

    /// How it is drawn in `room`, below the bar of the panel.
    fn view(&self, app: &App, panel: &Panel, room: [f32; 2]) -> El;

    /// Whether it asks something that Escape says no to, whichever of the answers has the keyboard.
    fn asks(&self) -> bool {
        false
    }

    /// Whether it stands beside the list of its tab where there is room for both.
    fn stands_aside(&self) -> bool {
        false
    }

    /// Whether a page beside a list stays there when the list goes to `place`.
    fn goes_along(&self, _place: &Path) -> bool {
        false
    }

    /// Whether what is chosen in the list is also seen and chosen here. Otherwise the list is out
    /// of sight, and commands for files leave it alone.
    fn shows_choice(&self) -> bool {
        false
    }

    /// A key while the panel has the keyboard: [`News::None`] when it was not for the page. It
    /// also hears what is pressed in a field, so look at `tx.text_focused()` before a letter is
    /// taken. Escape closes a page that does not take it.
    fn key(&mut self, _app: &mut App, _event: &KeyEvent, _tx: &mut Tx) -> News {
        News::None
    }

    /// Takes in what came in the background. The page is not in its tab meanwhile.
    fn poll(&mut self, _app: &mut App, _tx: &mut Tx) -> News {
        News::None
    }

    /// Takes in what has come, without the window. True when nothing is on its way any more.
    #[cfg(any(test, feature = "pictures"))]
    fn rests(&mut self, _app: &mut App) -> bool {
        true
    }
}

impl App {
    /// Opens `page` in the tab in front.
    pub fn open_page(&mut self, page: impl Page) {
        let tab = self.tab_mut();
        tab.page = Some(Box::new(page));
        self.underway.filtering = None;
        self.inspect.focus = None;
        self.place_pages();
        let id = self.panels.active();
        self.give_page_keys(id, true);
    }

    /// Closes the page in the tab in front; its list is there as it was. True when there was one.
    pub fn close_page(&mut self) -> bool {
        // What a place shows in place of a list goes only with the place.
        let tab = self.tab_mut();
        let is_gone = !tab.page_is_place() && tab.page.take().is_some();
        if is_gone {
            tab.come_back();
        }
        is_gone
    }

    /// The page in the tab in front, when it is a `T`.
    pub fn page_as<T: Page>(&mut self) -> Option<&mut T> {
        let page: &mut dyn Any = self.tab_mut().page.as_deref_mut()?;
        page.downcast_mut()
    }

    /// The page in front of the panel `id`, when it is a `T`, to draw it.
    pub fn page_ref<T: Page>(&self, id: Id) -> Option<&T> {
        let page: &dyn Any = self.tab_of(id)?.page.as_deref()?;
        page.downcast_ref()
    }

    /// Lends the page in front of the panel `id` to `with`, when it is a `T`.
    pub fn in_page<T: Page>(&mut self, id: Id, with: impl FnOnce(&mut T, &mut Self) -> News) {
        self.with_page(id, |page, app| {
            let page: &mut dyn Any = page;
            let news = page
                .downcast_mut()
                .map_or(News::None, |page| with(page, app));
            ((), news == News::Close)
        });
    }

    /// Lends the page in front of the panel `id` to `with`, and puts it back unless `with` says
    /// that it is done or something else came in its place.
    fn with_page<T>(
        &mut self,
        id: Id,
        with: impl FnOnce(&mut dyn Page, &mut Self) -> (T, bool),
    ) -> Option<T> {
        let tab = self.tab_of_mut(id)?;
        let number = tab.id;
        let mut page = tab.page.take()?;
        let (answer, done) = with(page.as_mut(), self);
        // It may have gone elsewhere, or have been closed, and then the page goes too.
        if let Some(tab) = self.tab_of_mut(id)
            && tab.id == number
            && tab.page.is_none()
            && !done
        {
            tab.page = Some(page);
        }
        Some(answer)
    }

    /// Gives a key to the page of the active panel when it has the keyboard. True when it took it.
    pub(crate) fn page_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let id = self.panels.active();
        if !self.page_has_keys(id) {
            return false;
        }
        let place = self.tab().path.clone();
        self.with_page(id, |page, app| {
            let news = page.key(app, event, tx);
            (news, news == News::Close || app.tab().path != place)
        })
        .is_some_and(|news| news != News::None)
    }

    /// Whether the page that has the keyboard waits for an answer.
    pub(crate) fn page_asks(&self) -> bool {
        let page = self.tab().page.as_ref();
        page.is_some_and(|page| page.asks()) && self.page_has_keys(self.panels.active())
    }

    /// Whether every page on screen has all that it waits for.
    #[cfg(any(test, feature = "pictures"))]
    pub(crate) fn pages_rest(&mut self) -> bool {
        let ids: Vec<Id> = self.panels.iter().map(|panel| panel.id).collect();
        let rest = |id| self.with_page(id, |page, app| (page.rests(app), false));
        ids.into_iter().map(rest).all(|rests| rests.unwrap_or(true))
    }

    /// Asks every page on screen for what is new.
    pub(crate) fn poll_pages(&mut self, tx: &mut Tx) -> bool {
        let ids: Vec<Id> = self.panels.iter().map(|panel| panel.id).collect();
        let mut changed = self.place_pages();
        for id in ids {
            let news = self.with_page(id, |page, app| {
                let news = page.poll(app, tx);
                (news, news == News::Close)
            });
            changed |= news.is_some_and(|news| news != News::None);
        }
        changed
    }
}

/// The page of the panel `id`, when it is a `T`. Apart from the rest of the window, so that a
/// field can fall back on something else there.
pub fn within<T: Page>(panels: &mut Panels, id: Id) -> Option<&mut T> {
    let page: &mut dyn Any = panels.get_mut(id)?.tab_mut().page.as_deref_mut()?;
    page.downcast_mut()
}
