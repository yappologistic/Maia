//! The sign of each option, for a style that has them on cards.

use maia_ui::icons;
use rune::Icon;

use super::table::Opt;

/// The options that have one, by their titles.
const SIGNS: &[(&str, &Icon)] = &[
    ("Windows style", &icons::WAND_SPARKLES),
    ("Colour theme", &icons::PALETTE),
    ("Follow the desktop", &icons::MOON),
    ("Theme colours in code", &icons::CODE),
    ("Window background", &icons::WALLPAPER),
    ("Font", &icons::TYPE),
    ("Fonts of Windows", &icons::CASE_SENSITIVE),
    ("Size of everything", &icons::ZOOM_IN),
    ("Spacing", &icons::ROWS_2),
    ("Round corners", &icons::SQUARE),
    ("Button outlines", &icons::APP_WINDOW),
    ("Striped rows", &icons::LIST),
    ("Panels without the keyboard", &icons::COLUMNS_2),
    ("Animations", &icons::PLAY),
    ("Tooltips", &icons::INFO),
    ("Short lists", &icons::MINIMIZE_2),
    ("Icons of the desktop", &icons::LAYOUT_GRID),
    ("Icons of Windows", &icons::LAYOUT_GRID),
    ("Buttons as in Windows", &icons::SLIDERS_HORIZONTAL),
    ("Path as buttons", &icons::NAVIGATION),
    ("Short paths", &icons::ELLIPSIS),
    ("Hidden files", &icons::EYE_OFF),
    ("System files", &icons::FILE_COG),
    ("File extensions", &icons::TAG),
    ("Folders first", &icons::FOLDER),
    ("Selection boxes", &icons::LIST_CHECKS),
    ("README of a folder", &icons::FILE_TEXT),
    ("Dates", &icons::CALENDAR_DAYS),
    ("Add up folders", &icons::CHART_PIE),
    ("Pictures in lists", &icons::IMAGE),
    ("Fill the square", &icons::CROP),
    ("Memory for pictures", &icons::CPU),
    ("Remember recent files", &icons::HISTORY),
    ("Check copies", &icons::CIRCLE_CHECK),
    ("Photos without place", &icons::MAP_PIN),
    ("Empty the trash", &icons::TRASH_2),
    ("Your own actions", &icons::ZAP),
    ("One click opens", &icons::MOUSE_POINTER_CLICK),
    ("Act on press", &icons::ARROW_DOWN_TO_LINE),
    ("Folders open in a tab", &icons::FOLDER_PLUS),
    ("Two clicks beside the files go up", &icons::ARROW_UP),
    ("Pictures open in Maia", &icons::IMAGE),
    ("Wheel click on a folder", &icons::FOLDER_OPEN),
    ("Turn the wheel's way round", &icons::ARROW_UP_DOWN),
    ("Scroll past the end", &icons::ARROW_DOWN),
    ("A letter over the list", &icons::KEYBOARD),
    ("Where it is", &icons::PANEL_RIGHT),
    ("Font of code", &icons::CODE),
    ("Size of code", &icons::ZOOM_IN),
    ("Room between lines", &icons::ROWS_2),
    ("Markdown as text", &icons::FILE_TEXT),
    ("Data as text", &icons::LIST_TREE),
    ("Tables as text", &icons::TABLE),
    ("Old beside new", &icons::COLUMNS_2),
    ("Go into other drives", &icons::HARD_DRIVE),
    ("Search by what files are about", &icons::SPARKLES),
    ("Ignored files", &icons::EYE_OFF),
    ("Pictures of authors", &icons::USERS),
    ("A first window shows", &icons::APP_WINDOW),
    ("A new tab shows", &icons::PLUS),
    ("Use the open window", &icons::EXTERNAL_LINK),
    ("Open folders in Maia", &icons::FOLDER_OPEN),
    ("Open and Save for other programs", &icons::SAVE),
    ("Code editor", &icons::PENCIL),
    ("Updates", &icons::REFRESH_CW),
    ("Getting to know it", &icons::GRADUATION_CAP),
    ("Install", &icons::DOWNLOAD),
    ("The file they are in", &icons::FILE),
    ("Start afresh", &icons::ROTATE_CCW),
];

/// The sign of `opt`. `None` for one that depends on another: it stands below that, whose sign
/// is for both.
pub fn of(opt: &Opt) -> Option<&'static Icon> {
    let mut signs = SIGNS.iter();
    let of = signs.find(|(title, _)| *title == opt.title);
    of.map(|(_, sign)| *sign)
}

#[cfg(test)]
mod tests {
    use super::super::table::ALL;
    use super::*;

    #[test]
    fn every_option_that_depends_on_none_has_one() {
        for opt in ALL {
            assert_eq!(of(opt).is_none(), opt.under.is_some(), "{}", opt.title);
        }
    }

    #[test]
    fn none_is_for_an_option_that_is_gone() {
        for (title, _) in SIGNS {
            assert!(ALL.iter().any(|opt| opt.title == *title), "{title}");
        }
    }
}
