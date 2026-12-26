//! One card of the row: a case with an item's picture on its face.

use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_media::thumbnail::Thumbnail;
use maia_theme::Colors;
use maia_ui::{Look, icons, style};
use rune::{Color, El, Shape, SurfaceFit, Tx};

use super::draw::PIXELS;
use super::row::{self, Row};
use crate::app::App;
use crate::inspect::{sign_of, thumbnail};
use crate::list::item_key;
use crate::panel::Panel;
use crate::tab::Tab;

/// How round the corners of a card are.
const CORNER: f32 = 3.0;
/// How much of its face the sign of an item without a picture takes.
const SIGN: f32 = 0.42;
/// How far what was cut or is not mounted sinks at least.
const AWAY: f32 = 0.5;

/// An item in the row.
pub struct Card<'a> {
    pub id: u32,
    pub item: Item<'a>,
    /// Places from the card that is out.
    pub from: isize,
}

impl Card<'_> {
    pub fn draw(&self, app: &App, panel: &Panel, row: &Row) -> El {
        let Self { id, ref item, from } = *self;
        let (look, tab, side) = (&app.look, panel.tab(), row.side);
        let c = &look.colors;
        let chosen = tab.choice.marks.has(id);
        // The one that is out is chosen as it is: only more than that needs to be told.
        let tells = chosen && (tab.choice.marks.len() > 1 || from != 0);
        let is_away = tab.is_faint(id) || app.is_cut(tab, id);
        let sunk = row::sunk(from).max(if is_away { AWAY } else { 0.0 });
        let round = look.corner(CORNER);
        let picture = thumbnail(app, tab, id, item, side * PIXELS);
        let face = match &picture {
            Some(picture) => pictured(app, picture, item, side),
            None => plain(app, tab, id, item, side),
        };
        let face = crate::git::at_corner(look, tab, id, side, face.radius(round));
        let shadow = if from == 0 {
            c.shadow
        } else {
            c.shadow.alpha(0.0)
        };
        let case = rune::el()
            .key("case")
            .size(side, side)
            .radius(round)
            .shadow(side * 0.04, side * 0.12, shadow)
            .shape(back(c, row, sunk))
            .child(face)
            // It sinks as a whole: what is behind it must not show through.
            .child(over(side).radius(round).fill(c.sheet.alpha(sunk)))
            .children(tells.then(|| {
                over(side)
                    .radius(look.corner(CORNER + 1.0))
                    .outline(2.0, 1.0, c.accent)
            }))
            .offset(0.0, if app.lifts(tab, id) && from != 0 { row.lift() } else { 0.0 });
        let (tab_id, on) = (tab.id, panel.id);
        let card = rune::el()
            .key(item_key(id))
            .pin(Some(0.0), Some(0.0), None, None)
            .size(side, side)
            .role("option")
            .label(item.text())
            .a11y_selected(chosen)
            .focusable(true)
            .tab_index(-1)
            .no_focus_ring()
            .child(case)
            .on_hover_change(move |app: &mut App, on, tx: &mut Tx| {
                app.card_pointed(tab_id, id, on, tx);
            })
            .on_pressing_change(move |app: &mut App, down, tx: &mut Tx| {
                if down {
                    app.card_down(on, id, tx);
                }
            })
            .on_press(move |app: &mut App, tx: &mut Tx| app.card_pressed(on, Some(id), tx))
            .on_middle_press(move |app: &mut App, tx: &mut Tx| app.item_middle(on, id, tx))
            .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| app.item_menu(on, id, tx));
        let card = crate::files::carries(tab.cards.moves(id, card), on, id);
        crate::files::lands_on_item(app, tab, id, item, card)
    }
}

impl App {
    /// Whether the card of `id` stands a little out of the row, as it is pointed at.
    fn lifts(&self, tab: &Tab, id: u32) -> bool {
        self.views.stacks.lifted == Some((tab.id, id))
    }
}

/// Something that lies on a whole face.
fn over(side: f32) -> El {
    rune::el()
        .pin(Some(0.0), Some(0.0), None, None)
        .size(side, side)
        .inert()
}

/// The top and the right side of the case, which go back from the face.
fn back(c: &Colors, row: &Row, sunk: f32) -> Shape {
    let side = row.side;
    let [x, y] = row.depth();
    // They begin a little under the face, so that nothing shows at its corners.
    let under = CORNER;
    let (top, flank) = if c.dark { (0.095, 0.045) } else { (0.24, 0.14) };
    let color = |light: f32| c.sheet.mix(c.ink, light).mix(c.sheet, sunk);
    let right = side - under;
    Shape::new()
        .fill(
            [
                [0.0, 0.0],
                [x, y],
                [side + x, y],
                [side, 0.0],
                [side, under],
                [0.0, under],
            ],
            color(top),
        )
        .fill(
            [
                [side, 0.0],
                [side + x, y],
                [side + x, side + y],
                [side, side],
                [right, side],
                [right, 0.0],
            ],
            color(flank),
        )
}

/// A face that the picture fills, as a cover fills its case.
fn pictured(app: &App, picture: &Thumbnail, item: &Item<'_>, side: f32) -> El {
    let pixels = app
        .engines
        .pictures
        .textures
        .of(picture.id, &picture.pixels);
    // What it is still has to be seen when it shows what is in it.
    let badge = if item.is_folder() {
        Some(&icons::FOLDER)
    } else {
        (item.kind() == Kind::Video).then_some(&icons::PLAY)
    };
    let size = (side * 0.13).clamp(16.0, 34.0).round();
    let gap = (size * 0.35).round();
    let badge = badge.map(|icon| {
        rune::row()
            .pin(Some(gap), None, None, Some(gap))
            .size(size, size)
            .center()
            .radius(app.look.corner(style::TINY))
            .fill(Color::BLACK.alpha(0.55))
            .child(rune::icon(icon, (size * 0.6).round()).color(Color::WHITE))
    });
    rune::el()
        .key(format!("picture/{}", picture.id))
        .size(side, side)
        .fill(blank(&app.look))
        .border(1.0, Color::BLACK.alpha(0.16))
        .pixels_fit(&pixels, SurfaceFit::Fill)
        .children(badge)
}

/// A plain face with the sign of the item: that carries the colour.
fn plain(app: &App, tab: &Tab, id: u32, item: &Item<'_>, side: f32) -> El {
    rune::row()
        .size(side, side)
        .center()
        .fill(blank(&app.look))
        .border(1.0, app.look.colors.edge)
        .child(sign_of(app, tab, id, item, (side * SIGN).round()))
}

fn blank(look: &Look) -> Color {
    let c = &look.colors;
    c.sheet.mix(c.ink, if c.dark { 0.025 } else { 0.05 })
}
