//! Choosing a theme: a card for each, and the window in the one that is looked at.

use std::borrow::Cow;
use std::cell::Cell;

use maia_theme::{THEMES, Theme};
use maia_ui::{
    Button, Dialog as Sheet, Kind, Look, Segments, TextField, empty, found, icons, line, style,
    switch,
};
use rune::{Cx, El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextEdit, Tx};

use super::NAMED;
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::keys;
use crate::manner;
use crate::palette::Typed;

const FIND: &str = "themes/find";
const LIST: &str = "themes/list";
/// Its size where the window has the room.
const SIZE: [f32; 2] = [820.0, 620.0];
/// A card, and the room between two.
const CARD: [f32; 2] = [180.0, 132.0];
const GAP: f32 = 12.0;

/// Which themes are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shades {
    All,
    Light,
    Dark,
}

impl Shades {
    const ALL: [Self; 3] = [Self::All, Self::Light, Self::Dark];

    const fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    fn has(self, theme: &Theme) -> bool {
        match self {
            Self::All => true,
            Self::Light => !theme.is_dark(),
            Self::Dark => theme.is_dark(),
        }
    }
}

/// The themes that can be chosen here, each with its place in [`THEMES`].
fn listed() -> impl Iterator<Item = (usize, &'static Theme)> {
    let is_had = manner::is_had();
    let all = THEMES.iter().enumerate();
    all.filter(move |(_, theme)| is_had || !theme.takes_accent())
}

/// Whether a theme is called as `typed`, not only described so.
pub fn is_named(typed: &Typed) -> bool {
    let mut ranks = listed().filter_map(|(_, theme)| typed.rank(theme.name));
    ranks.any(|rank| rank >= NAMED)
}

/// The themes, open.
pub struct Themes {
    find: TextEdit,
    shades: Shades,
    /// Places in [`THEMES`].
    list: Vec<usize>,
    /// The one looked at, a place in `list`.
    at: usize,
    /// How many stand side by side; known once it is drawn.
    wide: Cell<usize>,
}

impl Themes {
    /// The themes, at the one that is chosen.
    pub fn open(app: &App) -> Self {
        let mut it = Self {
            find: TextEdit::default(),
            shades: Shades::All,
            list: Vec::new(),
            at: 0,
            wide: Cell::new(1),
        };
        it.look(app);
        it
    }

    /// The themes that are called as `text`, or all when none is.
    pub fn finding(app: &App, text: &str) -> Self {
        let mut it = Self::open(app);
        if is_named(&Typed::new(text)) {
            it.find = TextEdit::new(text);
            it.look(app);
        }
        it
    }

    /// Lists those that fit, and stays at the one looked at while it is among them.
    fn look(&mut self, app: &App) {
        let was = self.marked().unwrap_or_else(|| app.theme());
        let typed = Typed::new(&self.find.text);
        let mut list: Vec<(i32, usize)> = listed()
            .filter(|(_, theme)| self.shades.has(theme))
            .filter_map(|(at, theme)| Some((typed.rank_with(theme.name, theme.about)?, at)))
            .collect();
        list.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
        self.list = list.into_iter().map(|(_, at)| at).collect();
        let is_was = |at: &usize| THEMES.get(*at).is_some_and(|theme| theme.id == was.id);
        self.at = self.list.iter().position(is_was).unwrap_or(0);
    }

    fn marked(&self) -> Option<&'static Theme> {
        THEMES.get(*self.list.get(self.at)?)
    }

    fn go(&mut self, to: usize, app: &mut App, tx: &mut Tx) {
        self.at = to.min(self.list.len().saturating_sub(1));
        app.try_theme(self.marked());
        let row = self.at / self.wide.get().max(1);
        tx.scroll_into_view_in(LIST, format!("themes/row/{row}"));
    }

    fn leave(app: &mut App, _: &mut Tx) {
        app.try_theme(None);
        app.close_dialog();
    }

    fn cards(&self, app: &App, at: usize) -> El {
        let wide = self.wide.get().max(1);
        let from = at * wide;
        let of = self.list.iter().enumerate().skip(from).take(wide);
        let typed = Typed::new(&self.find.text);
        let cards = of.filter_map(|(at, theme)| {
            Some(card(app, at, THEMES.get(*theme)?, at == self.at, &typed))
        });
        let blank = wide.saturating_sub(self.list.len().saturating_sub(from));
        let blank = (0..blank).map(|_| rune::el().grow(1.0).flex_basis(0.0));
        rune::row()
            .key(format!("themes/row/{at}"))
            .w_full()
            .h(CARD[1] + GAP)
            .pb(GAP)
            .gap(GAP)
            .role("presentation")
            .children(cards)
            .children(blank)
    }
}

/// One theme: a window in small, and what it is called.
fn card(app: &App, at: usize, theme: &'static Theme, on: bool, typed: &Typed) -> El {
    let look = &app.look;
    let c = &look.colors;
    let kept = app.theme().id == theme.id;
    let ring = if on { c.accent } else { c.line };
    let name = rune::row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(
            found(
                theme.name,
                &typed.places(theme.name),
                style::LABEL,
                c.inks(false),
            )
            .grow(1.0)
            .shrink()
            .min_w(0.0),
        )
        .children(kept.then(|| rune::icon(&icons::CHECK, 14.0).color(c.accent_text)));
    let words = rune::col().w_full().px(4.0).pt(5.0).child(name).child(line(
        theme.about,
        style::META,
        c.quiet,
    ));
    let card = rune::col()
        .key(format!("themes/{}", theme.id))
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .h_full()
        .radius(look.corner(style::MENU))
        .role("option")
        .a11y_selected(on)
        .label(format!("{}. {}", theme.name, theme.about))
        .focusable(true)
        .no_focus_ring()
        .preserve_focus_on_press(true)
        .on_hover_change(move |app: &mut App, over, _: &mut Tx| {
            app.in_dialog(|it: &mut Themes, app| {
                app.try_theme(if over { Some(theme) } else { it.marked() });
                News::Some
            });
        })
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.keep_theme(theme);
            app.in_dialog(|it: &mut Themes, _| {
                it.at = at;
                News::Close
            });
        })
        .child(
            small(look, &app.told.dress(theme))
                .border(if on { 2.0 } else { 1.0 }, ring)
                .w_full()
                .h(84.0),
        )
        .child(words);
    card.press_fill(c.press)
}

/// A window with `theme` in small.
pub fn small(look: &Look, theme: &Theme) -> El {
    let c = theme.colors();
    let bar = |wide: f32, color| {
        rune::el()
            .size(wide, 4.0)
            .radius(look.corner(2.0))
            .fill(color)
    };
    let side = rune::col()
        .w(34.0)
        .gap(6.0)
        .pt(4.0)
        .child(bar(22.0, c.accent))
        .child(bar(26.0, c.faint))
        .child(bar(18.0, c.faint))
        .child(bar(24.0, c.faint));
    let row = |wide, on: bool| {
        let row = rune::row()
            .w_full()
            .h(13.0)
            .px(6.0)
            .gap(5.0)
            .items_center()
            .radius(look.corner(3.0))
            .child(
                rune::el()
                    .size(6.0, 6.0)
                    .radius(look.corner(2.0))
                    .fill(c.accent),
            )
            .child(bar(wide, if on { c.on_selected } else { c.ink }));
        if on { row.fill(c.selected) } else { row }
    };
    let code = [
        c.code.keyword,
        c.code.function,
        c.code.string,
        c.code.number,
        c.code.kind,
    ];
    let sheet = rune::col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .padding(5.0)
        .gap(1.0)
        .radius(look.corner(6.0))
        .fill(c.sheet)
        .child(row(52.0, false))
        .child(row(38.0, true))
        .child(row(46.0, false))
        .child(
            rune::row()
                .px(6.0)
                .pt(8.0)
                .gap(4.0)
                .children(code.map(|color| bar(12.0, color).shrink().min_w(0.0))),
        );
    rune::row()
        .padding(8.0)
        .gap(4.0)
        .radius(look.corner(style::MENU))
        .fill(c.desk)
        .a11y_hidden()
        .child(side)
        .child(sheet)
}

impl Themes {
    /// The switch for the colours of code, which change with the theme one looks at.
    fn code(app: &App) -> [El; 2] {
        let look = &app.look;
        let name = "Theme colours in code";
        let switch = switch(
            look,
            "themes/code",
            name,
            app.settings.syntax_theme,
            |app: &mut App, on, _| {
                app.settings.syntax_theme = on;
                app.keep_settings();
                app.in_dialog(|it: &mut Self, app| {
                    app.try_theme(it.marked());
                    News::Some
                });
            },
        );
        let label = line(name, style::TEXT, look.colors.quiet).a11y_hidden();
        [label, switch]
    }

    /// The field that finds one.
    fn search(&self, look: &Look) -> El {
        TextField::new(look, FIND, &self.find, "Search themes")
            .icon(&icons::SEARCH)
            .first()
            .el(
                |app: &mut App| app.field_in(|it: &mut Self| &mut it.find),
                |app: &mut App, _: &mut Tx| {
                    app.in_dialog(|it: &mut Self, app| {
                        it.look(app);
                        News::Some
                    });
                },
                |_: &mut App, _: &mut Tx| {},
            )
    }

    /// Light ones, dark ones, or all.
    fn shades(&self, look: &Look) -> El {
        Segments::new(
            look,
            "themes/shades",
            "Which themes",
            Shades::ALL.map(Shades::name),
            Shades::ALL
                .iter()
                .position(|shades| *shades == self.shades)
                .unwrap_or(0),
        )
        .el(|app: &mut App, to, _: &mut Tx| {
            app.in_dialog(|it: &mut Self, app| {
                it.shades = Shades::ALL.get(to).copied().unwrap_or(Shades::All);
                it.look(app);
                News::Some
            });
        })
    }

    /// The cards, `fit` in a row.
    fn rows(&self, look: &Look, fit: usize) -> El {
        let list = rune::col()
            .key(LIST)
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .px(16.0)
            .scroll(ScrollSpec::default())
            .scroll_margin(4.0);
        if self.list.is_empty() {
            list.center().child(empty(
                look,
                &icons::PALETTE,
                "No theme matches",
                "Themes are found by their names and the words about them.",
                None,
            ))
        } else {
            list.child(
                rune::col()
                    .key("themes/rows")
                    .w_full()
                    .role("listbox")
                    .label("Themes")
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        self.list.len().div_ceil(fit),
                        CARD[1] + GAP,
                        |_: &App, at| Cow::Owned(format!("themes/row/{at}")),
                        |app: &App, at| {
                            let it = app.dialog_ref::<Self>();
                            it.map_or_else(rune::el, |it| app.seek(it.cards(app, at)))
                        },
                    )
                    .reveal_selected(true)
                    .virtual_selected_row(Some(&format!("themes/row/{}", self.at / fit))),
            )
        }
    }
}

impl Dialog for Themes {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let (wide, _) = cx.window_size();
        let whole = SIZE[0].min(wide - 48.0);
        let room = whole - 32.0;
        let fit = ((room + GAP) / (CARD[0] + GAP)).max(1.0) as usize;
        self.wide.set(fit);
        let above = rune::row()
            .w_full()
            .px(16.0)
            .pb(12.0)
            .gap(12.0)
            .items_center()
            .child(self.shades(look))
            .child(rune::spacer())
            // In a small window it is found in Options.
            .children((whole >= 520.0).then(|| Self::code(app)).into_iter().flatten());
        let count = maia_base::say::count(self.list.len(), "theme", "themes");
        let now = self.marked().map_or("", |theme| theme.name);
        Sheet::new(look, "themes", "Themes")
            .width(SIZE[0])
            .height(SIZE[1])
            .flush()
            .head([self.search(look).w((whole - 190.0).clamp(120.0, 240.0))])
            .body([above, self.rows(look, fit)])
            .foot([
                line(count, style::META, look.colors.quiet),
                rune::spacer(),
                Button::new(look, "themes/no", "Cancel")
                    .on_press(Self::leave)
                    .el(),
                Button::new(look, "themes/yes", format!("Use {now}"))
                    .kind(Kind::Main)
                    .off(self.marked().is_none())
                    .on_press(|app: &mut App, _: &mut Tx| {
                        app.in_dialog(|it: &mut Self, app| {
                            if let Some(theme) = it.marked() {
                                app.keep_theme(theme);
                            }
                            News::Close
                        });
                    })
                    .el(),
            ])
            .el(Self::leave)
    }

    fn typed(&mut self, app: &mut App, letter: &str, tx: &mut Tx) -> bool {
        self.find.insert(letter);
        self.look(app);
        tx.focus(FIND, false);
        true
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if tx.focused().is_some_and(|key| key != FIND) || !keys::plain(event.mods) {
            return News::None;
        }
        let (at, wide) = (self.at, self.wide.get().max(1));
        // In the middle of a word the arrows are for the word.
        let words = !self.find.text.is_empty();
        let to = match &event.key {
            Key::Left if !words => at.checked_sub(1),
            Key::Right if !words => Some(at + 1),
            Key::Up => at.checked_sub(wide),
            Key::Down => Some(at + wide),
            Key::PageUp => Some(at.saturating_sub(3 * wide)),
            Key::PageDown => Some(at + 3 * wide),
            Key::Home if !words => Some(0),
            Key::End if !words => Some(self.list.len()),
            Key::Enter => {
                let Some(theme) = self.marked() else {
                    return News::Some;
                };
                app.keep_theme(theme);
                return News::Close;
            }
            _ => return News::None,
        };
        if let Some(to) = to {
            self.go(to, app, tx);
        }
        News::Some
    }
}

impl App {
    /// Has the window in `theme` from now on.
    pub fn keep_theme(&mut self, theme: &Theme) {
        theme.id.clone_into(&mut self.settings.theme);
        // One that the desktop would turn into its other half at once is not what was chosen.
        if self.settings.follow_system_theme && theme.is_dark() != self.dark {
            self.settings.follow_system_theme = false;
            self.notices.say(format!(
                "{} stays {}, whatever the desktop is",
                theme.name,
                if theme.is_dark() { "dark" } else { "light" }
            ));
        }
        self.keep_settings();
    }
}
