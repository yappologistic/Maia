//! The drives as cards, in the manner of Windows: a sign, and beside it the name, how full the drive
//! is and what is left on it.

use maia_ui::{Look, line, style};
use rune::{Color, El};

use super::{dressed, handled, item_key, name_found, sign_of};
use crate::app::App;
use crate::panel::Panel;
use crate::tab::Tab;

/// The room between two cards, and at the edges of one.
pub(super) const APART: f32 = 8.0;
const INSIDE: f32 = 12.0;
/// The room for the words beside the sign, and the least height of them.
const WORDS: f32 = 176.0;
const HIGH: f32 = 52.0;

/// Whether the tiles of `tab` are such cards.
pub(super) fn are_there(look: &Look, tab: &Tab) -> bool {
    look.is_windows() && tab.shows_drives()
}

/// How wide the cell of a card is and how high the card, with a sign of `size`.
pub(super) fn cell(size: f32) -> [f32; 2] {
    let wide = size + INSIDE * 3.0 + WORDS + APART;
    [wide, size.max(HIGH) + INSIDE * 2.0]
}

/// Where the sign is in its cell.
pub(super) fn sign_in(size: f32) -> [f32; 2] {
    let above = (size.max(HIGH) - size) / 2.0;
    [APART / 2.0 + INSIDE, INSIDE + above]
}

/// The line around a card. Its ground is lighter than that of the list, and what is chosen is too:
/// the accent tells the two apart, or a grey while the keyboard is elsewhere.
fn edge(look: &Look, is_chosen: bool, has_keys: bool) -> Color {
    let c = &look.colors;
    match (is_chosen, has_keys) {
        (true, true) => c.accent,
        (true, false) => c.faint,
        (false, _) => c.line,
    }
}

/// The card of the item `id` with a sign of `size`, in a cell that is `room` wide.
pub(super) fn one(app: &App, panel: &Panel, id: u32, [size, room]: [f32; 2]) -> El {
    let (look, tab) = (&app.look, panel.tab());
    let [_, high] = cell(size);
    let wide = room - APART;
    let Some(item) = tab.item(id) else {
        return rune::el().size(wide, high);
    };
    let c = &look.colors;
    let is_chosen = tab.choice.marks.has(id);
    let inks = c.inks(is_chosen);
    let (name, places) = name_found(app, tab, &item);
    let name = maia_ui::found(&name, &places, style::TEXT, inks).truncate();
    let (bar, words) = app.fullness_of_drive(tab, id);
    let label = [item.text().into_owned(), words.clone()].join(", ");
    let beside = rune::col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(5.0)
        .child(name)
        .children(bar)
        .child(line(words, look.caption(), inks.more).truncate());
    let body = rune::row()
        .key(item_key(tab, id))
        .size(wide, high)
        .px(INSIDE)
        .gap(INSIDE)
        .items_center()
        .hover_group_pointer()
        .fill(c.raised)
        .border(
            look.hair(),
            edge(look, is_chosen, app.list_has_keys(panel.id)),
        )
        .child(super::pale_sign(
            app,
            tab,
            id,
            sign_of(app, tab, id, &item, size),
        ))
        .child(beside);
    let body = dressed(app, panel, id, &item, body).label(label);
    let body = if is_chosen {
        body
    } else {
        body.hover_fill(maia_theme::between(c.raised, c.ink, 0.04))
    };
    handled(panel.id, id, body, true)
}

#[cfg(test)]
mod tests {
    use maia_theme::{OF_WINDOWS, contrast};
    use maia_ui::Style;

    use super::*;

    #[test]
    fn a_chosen_card_can_be_told_from_the_others() {
        for id in [OF_WINDOWS.0, OF_WINDOWS.1] {
            let look = Look {
                style: Style::Windows,
                ..Look::new(maia_theme::by_id(id).colors())
            };
            let c = look.colors;
            for has_keys in [true, false] {
                let edge = edge(&look, true, has_keys);
                for ground in [c.sheet, c.raised] {
                    let drawn = ground.mix(edge.alpha(1.0), edge.a);
                    let seen = contrast(drawn, ground);
                    assert!(seen >= 3.0, "{id}, {has_keys}: {seen:.2}");
                }
            }
        }
    }
}
