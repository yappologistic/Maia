//! The name of an item in a row, with its sign before it and its marks after it.

use maia_fs::listing::Item;
use maia_ui::{Inks, Look, dot, icons, style};
use rune::El;

use super::{ROW, boxes, handled, name_text};
use crate::app::App;
use crate::inspect::sign_of;
use crate::panels::Id;
use crate::tab::Tab;

/// Between the sign, the name and each mark.
pub(super) const APART: f32 = 8.0;

/// The same in `look`. In the style of macOS it is less, as in Finder.
pub(super) fn apart(look: &Look) -> f32 {
    if look.is_mac() { 5.0 } else { APART }
}

/// How large the sign in a row is.
pub fn sign_side(look: &Look) -> f32 {
    if look.is_mac() { 16.0 } else { ROW }
}

/// The name of the item `id`, or the field it is renamed in, after its `sign` when that goes with
/// it, and marks when it is a link, is kept at the top, or was opened lately.
pub fn marked_name(
    app: &App,
    tab: &Tab,
    (id, item): (u32, &Item<'_>),
    sign: Option<El>,
    high: f32,
    inks: Inks,
) -> El {
    let c = &app.look.colors;
    let name = name_text(app, tab, item, style::TEXT, inks).truncate_middle();
    let name = app.rename_field(tab, id, false).unwrap_or(name);
    let link = item.is_link().then(|| {
        let ink = if item.is_broken() { c.danger } else { c.faint };
        rune::icon(&icons::ARROW_UP_RIGHT, 11.0).color(ink)
    });
    let path = tab.path_of(id).unwrap_or_default();
    let pinned = app.rules.pinned.contains(&path);
    let pin = pinned.then(|| rune::icon(&icons::PIN, 11.0).color(c.faint));
    let recent = app.settings.highlight_recents && !pinned && app.saved.recents.contains(&path);
    rune::row()
        .key("name")
        .h(high)
        .shrink()
        // As much as it takes to hit it, also where it is a letter.
        .min_w(24.0)
        .items_center()
        .gap(apart(&app.look))
        .children(sign)
        .child(name.shrink().min_w(0.0))
        .children(link)
        .children(pin)
        .children(recent.then(|| dot(inks.found, 5.0).key("recent")))
}

/// How the row of the item `id` begins, `high` points high: with its sign or the box in its place,
/// and its name. That carries the item when it is dragged, with a sign that is seen beside a box; the
/// box and the empty rest of the row do not.
pub fn named(
    app: &App,
    panel: Id,
    tab: &Tab,
    (id, item): (u32, &Item<'_>),
    high: f32,
    inks: Inks,
) -> El {
    let sign = super::pale_sign(
        app,
        tab,
        id,
        sign_of(app, tab, id, item, sign_side(&app.look)),
    );
    let (mark, sign) = if boxes::has(app, tab) {
        let (mark, sign) = boxes::with_sign(app, panel, tab, (id, item), sign, high);
        (Some(mark), sign)
    } else {
        (None, Some(sign))
    };
    let name = marked_name(app, tab, (id, item), sign, high, inks);
    rune::row()
        .shrink()
        .min_w(0.0)
        .children(mark)
        .child(handled(panel, id, name, true))
}
