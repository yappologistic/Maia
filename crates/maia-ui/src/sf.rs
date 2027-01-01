//! Which signs of macOS say what those of Maia say.
//!
//! SF Symbols belong to Apple and never come with Maia. Where they are, somebody has macOS draw
//! them and hands their outlines over here once; from then on they can be shown in place of
//! Maia's. A sign that has no counterpart with the same meaning, or one that this macOS does not
//! have, stays Maia's.

use std::sync::OnceLock;

use rune::Icon;

use crate::icons;
use crate::segoe::{Kept, kept};

/// Maia's signs with the names that Apple's list has for them.
const SIGNS: &[(&Icon, &str)] = &[
    (&icons::ARCHIVE, "archivebox"),
    (&icons::ARROW_DOWN, "arrow.down"),
    (&icons::ARROW_DOWN_TO_LINE, "arrow.down.to.line"),
    (&icons::ARROW_LEFT, "arrow.left"),
    (&icons::ARROW_RIGHT, "arrow.right"),
    (&icons::ARROW_UP, "arrow.up"),
    (&icons::ARROW_UP_DOWN, "arrow.up.arrow.down"),
    (&icons::ARROW_UP_RIGHT, "arrow.up.right"),
    (&icons::APP_WINDOW, "macwindow"),
    (&icons::ASTERISK, "asterisk"),
    (&icons::BELL, "bell"),
    (&icons::BOOKMARK, "bookmark"),
    (&icons::BOOKMARK_FILLED, "bookmark.fill"),
    (&icons::BOOK_OPEN, "book"),
    (&icons::BRIEFCASE, "briefcase"),
    (&icons::CALENDAR_DAYS, "calendar"),
    (&icons::CAMERA, "camera"),
    (&icons::CASE_SENSITIVE, "textformat"),
    (&icons::CHART_PIE, "chart.pie"),
    (&icons::CHECK, "checkmark"),
    (&icons::CHEVRON_DOWN, "chevron.down"),
    (&icons::CHEVRON_LEFT, "chevron.left"),
    (&icons::CHEVRON_RIGHT, "chevron.right"),
    (&icons::CHEVRON_UP, "chevron.up"),
    (&icons::CIRCLE, "circle"),
    (&icons::CIRCLE_ALERT, "exclamationmark.circle"),
    (&icons::CIRCLE_CHECK, "checkmark.circle"),
    (&icons::CIRCLE_PLUS, "plus.circle"),
    (&icons::CIRCLE_QUESTION_MARK, "questionmark.circle"),
    (&icons::CIRCLE_X, "xmark.circle"),
    (&icons::CLIPBOARD_PASTE, "doc.on.clipboard"),
    (&icons::CLOCK, "clock"),
    (&icons::CLOUD, "cloud"),
    (&icons::CODE, "chevron.left.forwardslash.chevron.right"),
    (&icons::COLUMNS_2, "rectangle.split.2x1"),
    (&icons::COLUMNS_3, "rectangle.split.3x1"),
    (&icons::COMMAND, "command"),
    (&icons::COMPASS, "safari"),
    (&icons::COPY, "doc.on.doc"),
    (&icons::COPY_PLUS, "plus.square.on.square"),
    (&icons::CORNER_DOWN_LEFT, "return"),
    (&icons::CPU, "cpu"),
    (&icons::CROP, "crop"),
    (&icons::DATABASE, "cylinder.split.1x2"),
    (&icons::DESKTOP, "menubar.dock.rectangle"),
    (&icons::DISC, "opticaldisc"),
    (&icons::DOWNLOAD, "arrow.down.circle"),
    (&icons::EJECT, "eject"),
    (&icons::ELLIPSIS, "ellipsis"),
    (&icons::ERASER, "eraser"),
    (&icons::EYE, "eye"),
    (&icons::EYE_OFF, "eye.slash"),
    (&icons::FILE, "doc"),
    (&icons::FILES, "square.on.square"),
    (&icons::FILE_ARCHIVE, "doc.zipper"),
    (&icons::FILE_COG, "doc.badge.gearshape"),
    (&icons::FILE_PLUS, "doc.badge.plus"),
    (&icons::FILE_SEARCH, "doc.text.magnifyingglass"),
    (&icons::FILE_TEXT, "doc.text"),
    (&icons::FILM, "film"),
    (&icons::FLAG, "flag"),
    (&icons::FOLDER, "folder"),
    (&icons::FOLDER_PLUS, "folder.badge.plus"),
    (&icons::FUNNEL, "line.3.horizontal.decrease.circle"),
    (&icons::GALLERY_HORIZONTAL_END, "rectangle.stack"),
    (&icons::GAMEPAD_2, "gamecontroller"),
    (&icons::GIFT, "gift"),
    (&icons::GIT_BRANCH, "arrow.triangle.branch"),
    (&icons::GIT_MERGE, "arrow.triangle.merge"),
    (&icons::GIT_PULL_REQUEST, "arrow.triangle.pull"),
    (&icons::GLOBE, "globe"),
    (&icons::GRADUATION_CAP, "graduationcap"),
    (&icons::GROUP, "square.grid.3x1.below.line.grid.1x2"),
    (&icons::HARD_DRIVE, "internaldrive"),
    (&icons::HASH, "number"),
    (&icons::HEART, "heart"),
    (&icons::HEXAGON, "hexagon"),
    (&icons::HISTORY, "clock.arrow.circlepath"),
    (&icons::HOUSE, "house"),
    (&icons::IMAGE, "photo"),
    (&icons::INFO, "info.circle"),
    (&icons::KEYBOARD, "keyboard"),
    (&icons::LAYERS, "square.3.layers.3d"),
    (&icons::LAYOUT_DASHBOARD, "rectangle.3.group"),
    (&icons::LAYOUT_GRID, "square.grid.2x2"),
    (&icons::LEAF, "leaf"),
    (&icons::LINK, "link"),
    (&icons::LIST, "list.bullet"),
    (&icons::LIST_CHECKS, "checklist"),
    (&icons::LIST_FILTER, "line.3.horizontal.decrease"),
    (&icons::LIST_ORDERED, "list.number"),
    (&icons::LIST_TREE, "list.bullet.indent"),
    (&icons::LOCK, "lock"),
    (&icons::LOCK_OPEN, "lock.open"),
    (&icons::MAIL, "envelope"),
    (&icons::MAP_PIN, "mappin.and.ellipse"),
    (&icons::MAXIMIZE_2, "arrow.up.left.and.arrow.down.right"),
    (&icons::MESSAGES_SQUARE, "bubble.left.and.bubble.right"),
    (&icons::MINIMIZE_2, "arrow.down.right.and.arrow.up.left"),
    (&icons::MINUS, "minus"),
    (&icons::MONITOR, "desktopcomputer"),
    (&icons::MOON, "moon"),
    (&icons::MOUSE_POINTER_2, "cursorarrow"),
    (&icons::MOUSE_POINTER_CLICK, "cursorarrow.click"),
    (&icons::MUSIC, "music.note"),
    (&icons::NAVIGATION, "location"),
    (&icons::NETWORK, "network"),
    (&icons::PACKAGE, "shippingbox"),
    (&icons::PAINTBRUSH, "paintbrush"),
    (&icons::PALETTE, "paintpalette"),
    (&icons::PANEL_BOTTOM, "rectangle.bottomthird.inset.filled"),
    (&icons::PANEL_LEFT, "sidebar.left"),
    (&icons::PANEL_RIGHT, "sidebar.right"),
    (&icons::PAUSE, "pause"),
    (&icons::PENCIL, "pencil"),
    (&icons::PEN_LINE, "square.and.pencil"),
    (&icons::PIN, "pin"),
    (&icons::PIN_OFF, "pin.slash"),
    (&icons::PLANE, "airplane"),
    (&icons::PLAY, "play"),
    (&icons::PLUG, "powerplug"),
    (&icons::PLUS, "plus"),
    (&icons::POWER, "power"),
    (&icons::PRESENTATION, "play.rectangle"),
    (&icons::PRINTER, "printer"),
    (&icons::QR_CODE, "qrcode"),
    (&icons::RECYCLE, "arrow.3.trianglepath"),
    (&icons::REDO_2, "arrow.uturn.forward"),
    (&icons::REFRESH_CW, "arrow.clockwise"),
    (&icons::ROTATE_CCW, "rotate.left"),
    (&icons::ROTATE_CW, "rotate.right"),
    (&icons::ROWS_2, "rectangle.split.1x2"),
    (&icons::SAVE, "square.and.arrow.down"),
    (&icons::SCISSORS, "scissors"),
    (&icons::SEARCH, "magnifyingglass"),
    (&icons::SEND, "paperplane"),
    (&icons::SERVER, "server.rack"),
    (&icons::SETTINGS, "gearshape"),
    (&icons::SHARE_2, "square.and.arrow.up"),
    (&icons::SHIELD, "shield"),
    (&icons::SHOPPING_CART, "cart"),
    (&icons::SHUFFLE, "shuffle"),
    (&icons::SLIDERS_HORIZONTAL, "slider.horizontal.3"),
    (&icons::SMARTPHONE, "iphone"),
    (&icons::SPARKLES, "sparkles"),
    (&icons::SQUARE, "square"),
    (&icons::SQUARE_ARROW_OUT_UP_RIGHT, "arrow.up.forward.square"),
    (&icons::SQUARE_STACK, "square.stack"),
    (&icons::SQUARE_TERMINAL, "terminal"),
    (&icons::STAR, "star"),
    (&icons::STAR_FILLED, "star.fill"),
    (&icons::SUN, "sun.max"),
    (&icons::TABLE, "tablecells"),
    (&icons::TAG, "tag"),
    (&icons::TARGET, "target"),
    (&icons::TEXT_CURSOR_INPUT, "character.cursor.ibeam"),
    (&icons::TEXT_SEARCH, "text.magnifyingglass"),
    (&icons::TRASH_2, "trash"),
    (&icons::TRIANGLE_ALERT, "exclamationmark.triangle"),
    (&icons::UNDO_2, "arrow.uturn.backward"),
    (&icons::UPLOAD, "arrow.up.circle"),
    (&icons::USER, "person"),
    (&icons::USERS, "person.2"),
    (&icons::VOLUME_2, "speaker.wave.2"),
    (&icons::VOLUME_X, "speaker.slash"),
    (&icons::WALLPAPER, "photo.on.rectangle"),
    (&icons::WAND_SPARKLES, "wand.and.stars"),
    (&icons::WINDOW_CLOSE, "xmark"),
    (&icons::WRENCH, "wrench"),
    (&icons::X, "xmark"),
    (&icons::ZAP, "bolt"),
    (&icons::ZOOM_IN, "plus.magnifyingglass"),
    (&icons::ZOOM_OUT, "minus.magnifyingglass"),
];

/// How bold signs are as a rule, counted as fonts count it.
const REGULAR: u16 = 400;

/// The bolder ones, and how bold they are.
const BOLDER: &[(&Icon, &str, u16)] = &[
    (&icons::CHEVRON_DOWN_BOLD, "chevron.down", 700),
    (&icons::CHEVRON_DOWN_HEAVY, "chevron.down", 800),
    (&icons::CHEVRON_DOWN_MEDIUM, "chevron.down", 500),
    (&icons::CHEVRON_RIGHT_BOLD, "chevron.right", 700),
    (&icons::CHEVRON_RIGHT_MEDIUM, "chevron.right", 500),
    (&icons::CHEVRON_UP_MEDIUM, "chevron.up", 500),
];

/// Maia's signs with the names of their counterparts and how bold those are.
fn all() -> impl Iterator<Item = (&'static Icon, &'static str, u16)> {
    let usual = SIGNS.iter().map(|(ours, name)| (*ours, *name, REGULAR));
    usual.chain(BOLDER.iter().copied())
}

/// What macOS drew, by the names of Maia's signs. It is kept until Maia ends.
static READ: OnceLock<Kept> = OnceLock::new();

/// The names of the signs to draw and how bold each is, in the order in which [`keep`] takes the
/// outlines. 400 is regular and 700 is bold, as in fonts.
pub fn names() -> Vec<(&'static str, u16)> {
    all().map(|(_, name, bold)| (name, bold)).collect()
}

/// Whether a sign of Maia has a counterpart there.
pub fn has(ours: &Icon) -> bool {
    all().any(|(known, ..)| known.name == ours.name)
}

/// Whether the outlines are there.
pub fn is_read() -> bool {
    READ.get().is_some()
}

/// Takes the outlines of [`names`], each as the `d` of a path in a square of `side` units. Only
/// the first ones are kept: what is drawn lives as long as Maia.
pub fn keep(outlines: Vec<Option<String>>, side: f32) {
    READ.get_or_init(|| kept(all().map(|(ours, ..)| ours), outlines, side));
}

/// Shows them in place of Maia's. [`crate::segoe::show`] takes them away again.
pub fn show() {
    rune::text::set_icon_swap(Some(instead_of));
}

fn instead_of(ours: &Icon) -> Option<&'static Icon> {
    READ.get()?.get(ours.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_has_one_counterpart_and_two_that_differ_are_not_made_one() {
        let mut names: Vec<&str> = all().map(|(ours, ..)| ours.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all().count());
        // It closes something, as X does.
        let mut theirs: Vec<(&str, u16)> = all()
            .filter(|(ours, ..)| ours.name != "WINDOW_CLOSE")
            .map(|(_, name, bold)| (name, bold))
            .collect();
        let count = theirs.len();
        theirs.sort_unstable();
        theirs.dedup();
        assert_eq!(theirs.len(), count);
    }

    #[test]
    fn what_macos_did_not_draw_stays_as_it_is() {
        let mut outlines = vec![None; all().count()];
        *outlines.last_mut().unwrap() = Some("M0 0L9 9Z".to_owned());
        keep(outlines, 10.0);
        assert!(is_read());
        assert!(instead_of(&icons::ARCHIVE).is_none());
        let sign = instead_of(&icons::CHEVRON_UP_MEDIUM).unwrap();
        assert!(sign.body.contains("M0 0L9 9Z"));
    }
}
