//! A page that stands beside the list of its tab: when it does, how wide it is, and which of the
//! two has the keyboard.

use maia_config::Command;
use maia_ui::{IconButton, icons, line, style};
use rune::{El, Icon, PointerEvent, Tx};

use super::Page;
use crate::app::App;
use crate::beside::{Beside, Line};
use crate::frame::Rect;
use crate::keys;
use crate::panel::Panel;
use crate::panels::Id;
use crate::tab::Tab;

/// The least width of the list and of the page beside it. A panel with less has the page in
/// place of the list.
const LEAST: [f32; 2] = [240.0, 340.0];

/// The share of a panel that a page takes at first.
const USUAL: f32 = 0.45;

/// Where the page of a tab stands, and what has the keyboard when that is beside the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stand {
    /// In place of the list.
    #[default]
    Over,
    /// Beside the list, which has the keyboard.
    Aside,
    /// Beside the list, and it has the keyboard.
    AsideWithKeys,
}

/// How pages stand in this window.
#[derive(Clone, Copy, Debug)]
pub struct Pages {
    share: f32,
    /// Pages have the whole panel also where there is room for both.
    pub fills: bool,
}

impl Pages {
    /// As the last window had them; a share of 0 is the usual one.
    pub fn new(share: f32, fills: bool) -> Self {
        let mut pages = Self {
            share: USUAL,
            fills,
        };
        if share > 0.0 {
            pages.set_share(share);
        }
        pages
    }

    /// The share of a panel that a page takes.
    pub fn share(self) -> f32 {
        self.share
    }

    fn set_share(&mut self, share: f32) {
        self.share = share.clamp(0.15, 0.85);
    }

    /// The width of a page in a panel that is `wide`, or nothing where it takes all of it.
    fn width(self, wide: f32) -> Option<f32> {
        let [list, page] = LEAST;
        let fits = !self.fills && wide >= list + page;
        fits.then(|| (wide * self.share).clamp(page, wide - list).round())
    }
}

/// The page of `panel` beside its list, in `room` for both.
pub fn beside(app: &App, panel: &Panel, page: &dyn Page, room: Rect) -> Beside {
    let id = panel.id;
    let width = app.pages.width(room.w).unwrap_or(room.w);
    let list = room.w - width;
    let el = rune::el()
        .key(format!("page/{id}"))
        .size(width, room.h)
        .on_any_press(move |app: &mut App, _, at: PointerEvent, _: &mut Tx| {
            // What lies over the window belongs to neither.
            if app.over.popup.is_none() && app.over.dialog.is_none() {
                let is_in = (0.0..at.w).contains(&at.x) && (0.0..at.h).contains(&at.y);
                app.give_page_keys(id, is_in);
            }
        })
        .child(page.view(app, panel, [width, room.h]));
    let line = Line {
        key: format!("page/{id}/line"),
        at: list,
        beside: true,
        share: |app| app.pages.share(),
        give: |app, share| app.pages.set_share(share.unwrap_or(USUAL)),
    };
    Beside {
        el,
        list: [list, room.h],
        line,
    }
}

/// The bar above a page that is about files: its sign and title, what there is to say, `more`
/// and the buttons every page has.
pub fn head(
    app: &App,
    id: Id,
    wide: f32,
    (icon, title, about): (&'static Icon, String, String),
    more: impl IntoIterator<Item = El>,
) -> El {
    let c = &app.look.colors;
    let words = rune::col()
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        .child(line(title, style::LABEL, c.ink).truncate_middle())
        .children((!about.is_empty()).then(|| line(about, style::META, c.quiet).role("status")));
    rune::row()
        .w(wide)
        .h(style::TOOLS)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .child(rune::icon(icon, 16.0).color(c.quiet))
        .child(words)
        .children(more)
        .children(buttons(app, id))
}

/// The buttons at the end of the bar of a page: whether it has the whole panel, and the way back.
pub fn buttons(app: &App, id: Id) -> impl Iterator<Item = El> {
    let look = &app.look;
    let command = Command::WidenPage;
    let is_over = app.tab_of(id).is_some_and(|tab| tab.stand == Stand::Over);
    let (icon, label) = if is_over {
        (&icons::PANEL_RIGHT, "Beside the Files")
    } else {
        (&icons::EXPAND, "Whole Panel")
    };
    let wide = app.can_widen(id).then(|| {
        IconButton::new(look, format!("page/{id}/wide"), icon, label)
            .keys(keys::caps(&app.keymap, command))
            .on_press(|app: &mut App| app.pages.fills = !app.pages.fills)
            .el()
    });
    let close = IconButton::new(look, format!("page/{id}/close"), &icons::X, "Close")
        .on_press(move |app: &mut App| {
            app.panels.focus(id);
            app.close_page();
        })
        .el();
    wide.into_iter().chain([close])
}

impl App {
    /// Whether the panel `id` has room for its page beside the list.
    pub fn can_widen(&self, id: Id) -> bool {
        let panel = self.panels.get(id);
        let page = panel.and_then(|panel| Some((panel, panel.tab().page.as_ref()?)));
        let anywhere = Pages {
            fills: false,
            ..self.pages
        };
        page.is_some_and(|(panel, page)| {
            page.stands_aside() && anywhere.width(panel.wide).is_some()
        })
    }

    /// How wide a page is that stands beside the list of the panel `id`, or over it where there
    /// is no room for both.
    pub fn page_width(&self, id: Id) -> f32 {
        let wide = self.panels.get(id).map_or(0.0, |panel| panel.wide);
        self.pages.width(wide).unwrap_or(wide)
    }

    /// Whether the keyboard is in the list of the panel `id`, and not in a page.
    pub fn list_has_keys(&self, id: Id) -> bool {
        self.look.active && self.panels.active() == id && !self.page_has_keys(id)
    }

    /// Whether the keyboard is in the page of the panel `id`.
    pub fn page_has_keys(&self, id: Id) -> bool {
        self.panels.active() == id && self.tab_of(id).is_some_and(Tab::page_has_keys)
    }

    /// Whether keys go to the list in front, and not to a page.
    pub fn lists_keys(&self) -> bool {
        !self.tab().page_has_keys()
    }

    /// Gives the keyboard to the page beside the list of the panel `id`, or to the list.
    pub fn give_page_keys(&mut self, id: Id, to_page: bool) {
        if to_page {
            self.panels.focus(id);
        }
        if let Some(tab) = self.tab_of_mut(id).filter(|tab| tab.stand != Stand::Over) {
            tab.stand = if to_page {
                Stand::AsideWithKeys
            } else {
                Stand::Aside
            };
        }
    }

    /// Puts the page in front of every panel where there is room for it. True when one moved.
    pub(super) fn place_pages(&mut self) -> bool {
        let mut moved = false;
        for panel in self.panels.iter_mut() {
            let has_room = self.pages.width(panel.wide).is_some();
            let tab = panel.tab_mut();
            let is_aside = has_room && tab.page.as_ref().is_some_and(|it| it.stands_aside());
            if is_aside == (tab.stand == Stand::Over) {
                tab.stand = if is_aside {
                    Stand::AsideWithKeys
                } else {
                    Stand::Over
                };
                tab.come_back();
                moved = true;
            }
        }
        moved
    }
}
