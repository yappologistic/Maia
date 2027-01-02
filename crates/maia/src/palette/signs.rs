//! The sign of each command, the same in every menu and in the palette.

use maia_config::Command;
use maia_config::commands::Category;
use maia_ui::icons;
use rune::Icon;

/// The sign of `command`.
pub fn sign(command: Command) -> &'static Icon {
    use Command as C;
    match command {
        C::GoTo | C::Jump => &icons::COMPASS,
        C::AddressBar => &icons::TEXT_CURSOR_INPUT,
        C::Back | C::PrevTab => &icons::ARROW_LEFT,
        C::Forward | C::NextTab => &icons::ARROW_RIGHT,
        C::Up => &icons::ARROW_UP,
        C::Home => &icons::HOUSE,
        C::Timeline => &icons::CLOCK,
        C::Computer => &icons::MONITOR,
        C::ConnectServer => &icons::SERVER,
        C::Refresh => &icons::REFRESH_CW,
        C::Activate => &icons::CORNER_DOWN_LEFT,
        C::OpenInNewTab | C::NewTab => &icons::PLUS,
        C::OpenInNewWindow | C::NewWindow | C::OpenTabInWindow => &icons::APP_WINDOW,
        C::OpenInRightSplit | C::SplitRight => &icons::COLUMNS_2,
        C::OpenInBottomSplit | C::SplitBottom | C::ViewList => &icons::ROWS_2,
        C::OpenTerminal | C::TerminalPanel | C::NewTerminal => &icons::TERMINAL,
        C::RecentProjects => &icons::FOLDER_GIT_2,
        C::QuickOpen | C::ContentSearch | C::CodeSearch => &icons::FILE_SEARCH,
        C::SetMark => &icons::FLAG,
        C::GoToMark => &icons::MILESTONE,
        C::RunTask => &icons::PLAY,
        C::ToggleBookmark => &icons::BOOKMARK,
        C::OpenLinkTarget | C::CreateLink => &icons::LINK,
        C::SubfolderMenu | C::ToggleFlatten => &icons::FOLDER_TREE,
        C::CloseTab | C::CloseAllTabs | C::ClosePanel | C::CloseTerminal => &icons::X,
        C::PinTab | C::PinToTop => &icons::PIN,
        C::ReopenTab | C::UndoHistory | C::PreviousVersions | C::GitHistory => &icons::HISTORY,
        C::DuplicateTab | C::Copy => &icons::COPY,
        C::TabSearch
        | C::SearchEverywhere
        | C::GitSearch
        | C::FindInPreview
        | C::FindInTerminal => &icons::SEARCH,
        C::CopyToOther | C::CopyTo => &icons::FOLDER_OUTPUT,
        C::MoveToOther | C::MoveTo => &icons::FOLDER_INPUT,
        C::ComparePanels | C::CompareFiles | C::SelectDifferences => &icons::GIT_COMPARE,
        C::SyncPanels | C::Transfers => &icons::ARROW_UP_DOWN,
        C::FocusFilter | C::TypesFilter | C::FilterSidebar => &icons::LIST_FILTER,
        C::SaveSmart | C::NewSmart => &icons::FOLDER_SEARCH,
        C::FindTodos | C::SelectAll | C::SelectMatching => &icons::LIST_CHECKS,
        C::ViewPictures | C::ViewXL => &icons::IMAGE,
        C::ViewCalendar => &icons::CALENDAR_DAYS,
        C::ToggleHidden | C::ToggleSystem => &icons::EYE,
        C::ToggleSidebar => &icons::PANEL_LEFT,
        C::ToggleInspector => &icons::PANEL_RIGHT,
        C::QuickLook => &icons::EYE,
        C::ZoomIn => &icons::ZOOM_IN,
        C::ZoomOut => &icons::ZOOM_OUT,
        C::ViewDetails => &icons::LIST,
        C::ViewTree => &icons::LIST_TREE,
        C::ViewMedium | C::ViewLarge => &icons::LAYOUT_GRID,
        C::ViewColumns => &icons::COLUMNS_3,
        C::ViewStack => &icons::GALLERY_HORIZONTAL_END,
        C::SavedView | C::SaveLayout => &icons::SAVE,
        C::LoadLayout => &icons::LAYOUT_PANEL_LEFT,
        C::InspectorWrap => &icons::WRAP_TEXT,
        C::InspectorSource => &icons::CODE,
        C::EditInPreview | C::BatchRename | C::OpenInEditor => &icons::PEN_LINE,
        C::GitBranches => &icons::GIT_BRANCH,
        C::GitChanges | C::OnlyChanged => &icons::GIT_COMMIT_HORIZONTAL,
        C::GitIgnore | C::GitIgnoreExt => &icons::EYE_OFF,
        C::Properties | C::About => &icons::INFO,
        C::Cut => &icons::SCISSORS,
        C::Paste | C::PasteEarlier => &icons::CLIPBOARD_PASTE,
        C::CopyPath | C::CopyPathRaw | C::CopyName | C::CopyPathRelative | C::CopyPathLine => {
            &icons::CLIPBOARD_COPY
        }
        C::CopyCodeBlocks => &icons::FILE_CODE,
        C::CopyWebLink | C::OpenWebLink | C::GitHubProfile => &icons::GLOBE,
        C::Email => &icons::MAIL,
        C::SendToPhone => &icons::SMARTPHONE,
        C::Print => &icons::PRINTER,
        C::ToggleSharePlace => &icons::MAP_PIN,
        C::RotateLeft | C::ResetConfig => &icons::ROTATE_CCW,
        C::RotateRight => &icons::ROTATE_CW,
        C::ResizeHalf | C::ResizeQuarter | C::ResizeFit | C::ResizeCustom => &icons::SCALING,
        C::CropPicture => &icons::CROP,
        C::SetWallpaper => &icons::WALLPAPER,
        C::AddToShelf | C::ShelfMoveHere | C::ShelfCopyHere => &icons::LAYERS,
        C::Trash | C::DeletePermanent | C::EmptyTrash | C::DeleteLayout => &icons::TRASH_2,
        C::EditTags => &icons::MUSIC,
        C::Rename => &icons::PENCIL,
        C::NewFolder => &icons::FOLDER_PLUS,
        C::NewFile => &icons::FILE_PLUS,
        C::Duplicate => &icons::COPY_PLUS,
        C::RunAsAdministrator => &icons::SHIELD,
        C::OpenWith | C::ShowInSystem | C::SystemProperties => &icons::EXTERNAL_LINK,
        C::WhatsUsing | C::WhatsUsingPort => &icons::PLUG,
        C::FindDuplicates => &icons::FILES,
        C::TidyFolder => &icons::WAND_SPARKLES,
        C::SpaceUsed => &icons::CHART_PIE,
        C::FreeUpSpace | C::CleanBuilds | C::CleanBuildsHome | C::ClearShelf => &icons::ERASER,
        C::RestoreTrash => &icons::RECYCLE,
        C::Undo => &icons::UNDO_2,
        C::Redo => &icons::REDO_2,
        C::ExtractHere => &icons::PACKAGE_OPEN,
        C::CompressZip | C::CompressTarGz | C::CompressTarXz | C::Compress7z => &icons::PACKAGE,
        C::CompressLocked => &icons::LOCK,
        C::ConvertJpg
        | C::ConvertPng
        | C::ConvertWebp
        | C::ConvertPdf
        | C::ConvertMp3
        | C::ConvertOpus
        | C::ConvertFlac
        | C::ConvertMp4
        | C::ConvertWebm
        | C::ConvertSoundMp3 => &icons::REPLACE,
        C::MergePdfs | C::SplitPdf => &icons::FILE_TEXT,
        C::InvertSelection => &icons::SHUFFLE,
        C::Palette => &icons::COMMAND,
        C::Options => &icons::SETTINGS,
        C::CheckUpdates | C::UpdateMaia | C::Install => &icons::DOWNLOAD,
        C::ChooseTheme => &icons::PALETTE,
        C::MainMenu | C::ContextMenu => &icons::ELLIPSIS,
        C::QuickMenu => &icons::ZAP,
        C::Hints => &icons::KEYBOARD,
        C::Quit => &icons::POWER,
        C::FontBigger | C::FontSmaller => &icons::TYPE,
        C::ToggleAnimations | C::ToggleSmooth => &icons::SPARKLES,
        C::OpenConfig => &icons::FILE_COG,
        C::RevealConfig => &icons::FOLDER,
        C::SetDefault => &icons::CIRCLE_CHECK,
        C::Uninstall => &icons::CIRCLE_X,
        C::Welcome => &icons::ROCKET,
        C::WhatsNew => &icons::GIFT,
        C::CustomActions => &icons::WRENCH,
        _ => of_category(command.info().category),
    }
}

/// The sign of what has none of its own.
pub fn of_category(category: Category) -> &'static Icon {
    match category {
        Category::Navigate => &icons::NAVIGATION,
        Category::Files => &icons::FILE,
        Category::Selection => &icons::LIST_CHECKS,
        Category::Tabs => &icons::APP_WINDOW,
        Category::Panels => &icons::COLUMNS_2,
        Category::View => &icons::EYE,
        Category::Sort => &icons::ARROW_DOWN_A_Z,
        Category::Group => &icons::GROUP,
        Category::Inspector => &icons::PANEL_RIGHT,
        Category::Layouts => &icons::LAYOUT_DASHBOARD,
        Category::General => &icons::SLIDERS_HORIZONTAL,
    }
}
