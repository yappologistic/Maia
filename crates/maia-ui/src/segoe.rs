//! Which signs in the fonts of Windows say what those of Maia say.
//!
//! The fonts belong to Microsoft and never come with Maia. Where they are installed, somebody
//! reads the outlines out of them and hands them over here once; from then on they can be shown
//! in place of Maia's. A sign that has no counterpart with the same meaning stays Maia's.

use std::collections::HashMap;
use std::sync::OnceLock;

use rune::Icon;

use crate::icons;

/// Maia's signs with what Microsoft's list of Segoe Fluent Icons has for them.
const SIGNS: &[(&Icon, char)] = &[
    (&icons::ARCHIVE, '\u{f012}'),
    (&icons::ARROW_DOWN, '\u{e74b}'),
    (&icons::ARROW_DOWN_A_Z, '\u{e8cb}'),
    (&icons::ARROW_LEFT, '\u{e72b}'),
    (&icons::ARROW_RIGHT, '\u{e72a}'),
    (&icons::ARROW_UP, '\u{e74a}'),
    (&icons::BELL, '\u{ea8f}'),
    (&icons::BRIEFCASE, '\u{e821}'),
    (&icons::BRUSH_CLEANING, '\u{ea99}'),
    (&icons::CALCULATOR, '\u{e8ef}'),
    (&icons::CALENDAR_DAYS, '\u{e787}'),
    (&icons::CAMERA, '\u{e722}'),
    (&icons::CHART_PIE, '\u{eb05}'),
    (&icons::CHECK, '\u{e73e}'),
    (&icons::CHEVRON_DOWN, '\u{e70d}'),
    (&icons::CHEVRON_LEFT, '\u{e76b}'),
    (&icons::CHEVRON_RIGHT, '\u{e76c}'),
    (&icons::CHEVRON_UP, '\u{e70e}'),
    (&icons::CIRCLE_ALERT, '\u{e783}'),
    (&icons::CIRCLE_CHECK, '\u{e930}'),
    (&icons::CIRCLE_PLUS, '\u{ecc8}'),
    (&icons::CIRCLE_QUESTION_MARK, '\u{e9ce}'),
    (&icons::CIRCLE_X, '\u{ea39}'),
    (&icons::CLIPBOARD_PASTE, '\u{e77f}'),
    (&icons::CLOCK, '\u{e823}'),
    (&icons::CLOUD, '\u{e753}'),
    (&icons::CODE, '\u{e943}'),
    (&icons::COLUMNS_2, '\u{e89a}'),
    (&icons::COPY, '\u{e8c8}'),
    (&icons::CPU, '\u{eea1}'),
    (&icons::CROP, '\u{e7a8}'),
    (&icons::DISC, '\u{e958}'),
    (&icons::DOWNLOAD, '\u{e896}'),
    (&icons::EJECT, '\u{f847}'),
    (&icons::ELLIPSIS, '\u{e712}'),
    (&icons::ERASER, '\u{e75c}'),
    (&icons::EXTERNAL_LINK, '\u{e8a7}'),
    (&icons::EYE, '\u{e7b3}'),
    (&icons::EYE_OFF, '\u{ed1a}'),
    (&icons::FILE, '\u{e7c3}'),
    (&icons::FILE_TEXT, '\u{e8a5}'),
    (&icons::FILM, '\u{e8b2}'),
    (&icons::FLAG, '\u{e7c1}'),
    (&icons::FOLDER, '\u{e8b7}'),
    (&icons::FOLDER_INPUT, '\u{e8de}'),
    (&icons::FOLDER_OPEN, '\u{e838}'),
    (&icons::FOLDER_PLUS, '\u{e8f4}'),
    (&icons::FOLDER_SYNC, '\u{e8f7}'),
    (&icons::FUNNEL, '\u{e71c}'),
    (&icons::GAMEPAD_2, '\u{e7fc}'),
    (&icons::GLOBE, '\u{e774}'),
    (&icons::GRADUATION_CAP, '\u{e7be}'),
    (&icons::GRIP_VERTICAL, '\u{e784}'),
    (&icons::GROUP, '\u{f168}'),
    (&icons::HARD_DRIVE, '\u{eda2}'),
    (&icons::HEART, '\u{eb51}'),
    (&icons::HISTORY, '\u{e81c}'),
    (&icons::HOUSE, '\u{e80f}'),
    (&icons::IMAGE, '\u{e8b9}'),
    (&icons::INFO, '\u{e946}'),
    (&icons::KEYBOARD, '\u{e765}'),
    (&icons::LAYERS, '\u{e81e}'),
    (&icons::LAYOUT_DASHBOARD, '\u{f246}'),
    (&icons::LAYOUT_GRID, '\u{f0e2}'),
    (&icons::LEAF, '\u{e8be}'),
    (&icons::LINK, '\u{e71b}'),
    (&icons::LIST, '\u{e8fd}'),
    (&icons::LIST_CHECKS, '\u{e9d5}'),
    (&icons::LOCK, '\u{e72e}'),
    (&icons::LOCK_OPEN, '\u{e785}'),
    (&icons::MAIL, '\u{e715}'),
    (&icons::MAP_PIN, '\u{e707}'),
    (&icons::MAXIMIZE, '\u{e740}'),
    (&icons::MINIMIZE, '\u{e73f}'),
    (&icons::MINUS, '\u{e738}'),
    (&icons::MONITOR, '\u{e7f4}'),
    (&icons::MOON, '\u{e708}'),
    (&icons::MOUSE_POINTER_CLICK, '\u{e7c9}'),
    (&icons::MUSIC, '\u{ec4f}'),
    (&icons::NETWORK, '\u{e968}'),
    (&icons::PACKAGE, '\u{e7b8}'),
    (&icons::PALETTE, '\u{e790}'),
    (&icons::PANEL_BOTTOM, '\u{e90e}'),
    (&icons::PANEL_LEFT, '\u{e90c}'),
    (&icons::PANEL_RIGHT, '\u{e90d}'),
    (&icons::PAUSE, '\u{e769}'),
    (&icons::PENCIL, '\u{e70f}'),
    (&icons::PIN, '\u{e718}'),
    (&icons::PIN_OFF, '\u{e77a}'),
    (&icons::PLANE, '\u{e709}'),
    (&icons::PLAY, '\u{e768}'),
    (&icons::PLUS, '\u{e710}'),
    (&icons::POWER, '\u{e7e8}'),
    (&icons::PRINTER, '\u{e749}'),
    (&icons::QR_CODE, '\u{ed14}'),
    (&icons::RECYCLE, '\u{e777}'),
    (&icons::REDO_2, '\u{e7a6}'),
    (&icons::REFRESH_CW, '\u{e72c}'),
    (&icons::SAVE, '\u{e74e}'),
    (&icons::SCISSORS, '\u{e8c6}'),
    (&icons::SEARCH, '\u{e721}'),
    (&icons::SEND, '\u{e724}'),
    (&icons::SETTINGS, '\u{e713}'),
    (&icons::SHARE_2, '\u{e72d}'),
    (&icons::SHIELD, '\u{ea18}'),
    (&icons::SHOPPING_CART, '\u{e7bf}'),
    (&icons::SHUFFLE, '\u{e8b1}'),
    (&icons::SLIDERS_HORIZONTAL, '\u{e9e9}'),
    (&icons::SMARTPHONE, '\u{e8ea}'),
    (&icons::SQUARE, '\u{e739}'),
    (&icons::SQUARE_ARROW_OUT_UP_RIGHT, '\u{e8a7}'),
    (&icons::SQUARE_TERMINAL, '\u{e756}'),
    (&icons::STAR, '\u{e734}'),
    (&icons::STAR_FILLED, '\u{e735}'),
    (&icons::SUN, '\u{e706}'),
    (&icons::TAG, '\u{e8ec}'),
    (&icons::TERMINAL, '\u{e756}'),
    (&icons::TEXT_CURSOR_INPUT, '\u{e8ac}'),
    (&icons::TRASH_2, '\u{e74d}'),
    (&icons::TRIANGLE_ALERT, '\u{e7ba}'),
    (&icons::TYPE, '\u{e8d2}'),
    (&icons::UNDO_2, '\u{e7a7}'),
    (&icons::UPLOAD, '\u{e898}'),
    (&icons::USB, '\u{e88e}'),
    (&icons::USER, '\u{e77b}'),
    (&icons::USERS, '\u{e716}'),
    (&icons::VOLUME_2, '\u{e767}'),
    (&icons::VOLUME_X, '\u{e74f}'),
    (&icons::WALLPAPER, '\u{e771}'),
    (&icons::WRENCH, '\u{e90f}'),
    (&icons::X, '\u{e711}'),
    (&icons::ZAP, '\u{e945}'),
    (&icons::ZOOM_IN, '\u{e8a3}'),
    (&icons::ZOOM_OUT, '\u{e71f}'),
];

/// What was read out of the font, by the names of Maia's signs. It is kept until Maia ends.
static READ: OnceLock<Kept> = OnceLock::new();

/// The places in the font to read, in the order in which [`keep`] takes the outlines.
pub fn codes() -> Vec<char> {
    SIGNS.iter().map(|(_, code)| *code).collect()
}

/// Whether a sign of Maia has a counterpart there.
pub fn has(ours: &Icon) -> bool {
    SIGNS.iter().any(|(known, _)| known.name == ours.name)
}

/// Whether the outlines are there.
pub fn is_read() -> bool {
    READ.get().is_some()
}

/// Takes the outlines of [`codes`], each as the `d` of a path in a square of `side` units. Only
/// the first ones are kept: what is drawn lives as long as Maia.
pub fn keep(outlines: Vec<Option<String>>, side: f32) {
    READ.get_or_init(|| kept(SIGNS.iter().map(|(ours, _)| *ours), outlines, side));
}

/// Signs of a system by the names of those of Maia.
pub(crate) type Kept = HashMap<&'static str, Icon>;

/// Each of `ours` that has an outline, drawn as that says in a square of `side` units.
pub(crate) fn kept(
    ours: impl Iterator<Item = &'static Icon>,
    outlines: Vec<Option<String>>,
    side: f32,
) -> Kept {
    ours.zip(outlines)
        .filter_map(|(ours, outline)| {
            let body = format!(r#"<path fill="currentColor" d="{}"/>"#, outline?);
            let sign = Icon {
                name: ours.name,
                view: side,
                body: body.leak(),
            };
            Some((ours.name, sign))
        })
        .collect()
}

/// Shows them in place of Maia's, or Maia's again.
pub fn show(on: bool) {
    rune::text::set_icon_swap(on.then_some(instead_of));
}

fn instead_of(ours: &Icon) -> Option<&'static Icon> {
    READ.get()?.get(ours.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_has_one_counterpart_and_two_that_differ_are_not_made_one() {
        let mut names: Vec<&str> = SIGNS.iter().map(|(ours, _)| ours.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SIGNS.len());
        // Those that say the same in Maia too.
        let twice = ["SQUARE_ARROW_OUT_UP_RIGHT", "SQUARE_TERMINAL"];
        let mut codes: Vec<char> = SIGNS
            .iter()
            .filter(|(ours, _)| !twice.contains(&ours.name))
            .map(|(_, code)| *code)
            .collect();
        let count = codes.len();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), count);
    }

    #[test]
    fn what_the_font_lacks_stays_as_it_is() {
        let mut outlines = vec![None; SIGNS.len()];
        *outlines.last_mut().unwrap() = Some("M0 0 L9 9 Z".to_owned());
        keep(outlines, 10.0);
        assert!(is_read());
        assert!(instead_of(&icons::ARCHIVE).is_none());
        assert!(instead_of(&icons::GIT_MERGE).is_none());
        let sign = instead_of(&icons::ZOOM_OUT).unwrap();
        assert_eq!(sign.view_box(), Some([0.0, 0.0, 10.0, 10.0]));
        assert!(sign.body.contains("M0 0 L9 9 Z"));
    }
}
