//! The sign of each option, for a style that has them on cards. Each has a counterpart in the fonts of
//! Windows, or two families of signs would stand below each other there.

use maia_base::the_bin;
use maia_ui::icons;
use rune::Icon;

use super::table::Opt;

/// The options that have one, by their titles.
const SIGNS: &[(&str, &Icon)] = &[
    ("Windows style", &icons::LAYERS),
    ("macOS style", &icons::LAYERS),
    ("Colour theme", &icons::PALETTE),
    ("Follow the desktop", &icons::MOON),
    ("Theme colours in code", &icons::CODE),
    ("Window background", &icons::WALLPAPER),
    ("Font", &icons::TYPE),
    ("Fonts of Windows", &icons::TYPE),
    ("Size of everything", &icons::ZOOM_IN),
    ("Spacing", &icons::GROUP),
    ("Button for a second panel", &icons::COLUMNS_2),
    ("Round corners", &icons::SQUARE),
    ("Button outlines", &icons::LAYOUT_DASHBOARD),
    ("Striped rows", &icons::LIST),
    ("Panels without the keyboard", &icons::COLUMNS_2),
    ("Animations", &icons::PLAY),
    ("Tooltips", &icons::INFO),
    ("Short lists", &icons::MINIMIZE),
    ("Icons of the desktop", &icons::LAYOUT_GRID),
    ("Icons of Windows", &icons::LAYOUT_GRID),
    ("Buttons as in Windows", &icons::SLIDERS_HORIZONTAL),
    ("Path as buttons", &icons::CHEVRON_RIGHT),
    ("Short paths", &icons::ELLIPSIS),
    ("Hidden files", &icons::EYE_OFF),
    ("System files", &icons::SETTINGS),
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
    (concat!("Empty ", the_bin!()), &icons::TRASH_2),
    ("Your own actions", &icons::ZAP),
    ("One click opens", &icons::MOUSE_POINTER_CLICK),
    ("Act on press", &icons::ZAP),
    ("Folders open in a tab", &icons::FOLDER_PLUS),
    ("Two clicks beside the files go up", &icons::ARROW_UP),
    ("Pictures open in Maia", &icons::IMAGE),
    ("Wheel click on a folder", &icons::FOLDER_OPEN),
    ("Turn the wheel's way round", &icons::UNDO_2),
    ("Scroll past the end", &icons::ARROW_DOWN),
    ("A letter over the list", &icons::KEYBOARD),
    ("Where it is", &icons::PANEL_RIGHT),
    ("Font of code", &icons::CODE),
    ("Size of code", &icons::ZOOM_IN),
    ("Room between lines", &icons::GROUP),
    ("Markdown as text", &icons::FILE_TEXT),
    ("Data as text", &icons::LIST),
    ("Tables as text", &icons::LAYOUT_GRID),
    ("Old beside new", &icons::COLUMNS_2),
    ("Go into other drives", &icons::HARD_DRIVE),
    ("Search by what files are about", &icons::SEARCH),
    ("Ignored files", &icons::EYE_OFF),
    ("Pictures of authors", &icons::USERS),
    ("A first window shows", &icons::MONITOR),
    ("A new tab shows", &icons::PLUS),
    ("Use the open window", &icons::EXTERNAL_LINK),
    ("Open folders in Maia", &icons::FOLDER_OPEN),
    ("Open and Save for other programs", &icons::SAVE),
    ("Code editor", &icons::PENCIL),
    ("Updates", &icons::REFRESH_CW),
    ("Look for updates every day", &icons::BELL),
    ("Getting to know it", &icons::GRADUATION_CAP),
    ("Install", &icons::DOWNLOAD),
    ("The file they are in", &icons::FILE),
    ("Start afresh", &icons::UNDO_2),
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
    fn all_of_them_are_of_one_family_with_the_signs_of_windows() {
        for (title, sign) in SIGNS {
            assert!(maia_ui::segoe::has(sign), "{title}");
        }
    }

    #[test]
    fn none_is_for_an_option_that_is_gone() {
        for (title, _) in SIGNS {
            assert!(ALL.iter().any(|opt| opt.title == *title), "{title}");
        }
    }
}
