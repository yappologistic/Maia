//! The foot of a panel: the path as folders to press, and below it what is in the folder.

use maia_ui::{Slider, line};
use rune::{El, Tx};

use super::{SMALL, rule, said_ink};
use crate::app::App;
use crate::chrome::foot::{Said, said_of};
use crate::chrome::path;
use crate::files;
use crate::list::{Mode, PICTURES};
use crate::panel::Panel;
use crate::tab::Glance;

/// How high the path and the line below it are, each with the rule above it.
const EACH: f32 = 28.0;
/// Both.
pub const HIGH: f32 = 2.0 * EACH;
/// What is below them, as what stands in them is half a point above the middle in Finder.
const ABOVE_MIDDLE: f32 = 1.0;
/// Before the first step of the path, whose sign is then 10 points from the edge as in Finder.
const BEFORE: f32 = 7.25;
/// A panel narrower than this has the words alone, and one narrower than the second has less of
/// the jobs.
const NARROW: f32 = 420.0;
/// The slider for the size of pictures, and what is after it besides the edge of the line.
const SLIDER: f32 = 80.0;
const SLIDER_END: f32 = 3.0;

/// The foot of `panel`, `wide` points wide.
pub fn foot(app: &App, panel: &Panel, wide: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let Said {
        words,
        free,
        waiting,
        busy,
    } = said_of(app, panel);
    let words = match (words.is_empty(), free) {
        (false, Some(free)) => format!("{words}, {free} available"),
        (true, Some(free)) => format!("{free} available"),
        (_, None) => words,
    };
    let is_last = app.panels.tree.leaves().last() == Some(&panel.id);
    let jobs = is_last.then(|| files::chip(app, wide < NARROW)).flatten();
    let is_roomy = wide >= NARROW;
    let ring = is_roomy.then(|| crate::chrome::kinds::ring(look, panel));
    // Both sides are as wide as each other, so that the words are in the middle.
    let side = || {
        rune::row()
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .gap(8.0)
            .items_center()
    };
    let words = waiting.unwrap_or_else(|| {
        line(words, SMALL, said_ink(look, c.quiet))
            .truncate()
            .shrink()
            .min_w(0.0)
            .key(format!("said/{}", panel.id))
    });
    let state = rune::row()
        .key(format!("foot/{}", panel.id))
        .size(wide, EACH - 1.0)
        .pb(ABOVE_MIDDLE)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .role("status")
        .child(
            side()
                .children(crate::git::foot_branch(app, panel, wide))
                .children(crate::git::foot_changes(app, panel, wide)),
        )
        .child(words)
        .children(busy)
        .child(
            side()
                .justify_end()
                .children(ring.flatten())
                .children(jobs)
                .children(sizes(app, panel).filter(|_| is_roomy)),
        );
    let path = rune::row()
        .key(format!("path/{}", panel.id))
        .size(wide, EACH - 1.0)
        .pb(ABOVE_MIDDLE)
        .px(BEFORE)
        .items_center()
        .child(path::crumbs(app, panel, wide - 2.0 * BEFORE));
    rune::col()
        .size(wide, HIGH)
        .fill(c.sheet)
        .child(rule(look, false))
        .child(path)
        .child(rule(look, false))
        .child(state)
}

/// The key of the slider for the size of pictures in `panel`.
pub fn size_key(panel: u64) -> String {
    format!("icon-size-{panel}")
}

/// The slider for the size of pictures, where the list is one of pictures.
fn sizes(app: &App, panel: &Panel) -> Option<El> {
    let (tab, id) = (panel.tab(), panel.id);
    let Mode::Tiles(size) = tab.mode() else {
        return None;
    };
    let slider = Slider::new(
        &app.look,
        size_key(id),
        "Icon size",
        tab.settings.zoom,
        PICTURES,
    );
    let slider = slider
        .step(0.01)
        .width(SLIDER)
        .small()
        .says(format!("{size:.0} points"));
    let slider = slider.el(move |app: &mut App, zoom, _, _: &mut Tx| {
        if let Some(tab) = app.tab_of_mut(id) {
            tab.set_zoom(zoom);
            tab.glance = Some(Glance::Cursor);
        }
    });
    Some(slider.mr(SLIDER_END))
}
