//! Which commands stand in which menu at the top of the screen, and what they are called there.
//! The order and the menus are those that Apple's guidelines name, and where they leave it open,
//! Finder's.

use maia_config::Command;

/// Something in a menu.
#[derive(Clone, Copy, Debug)]
pub(super) enum Entry {
    /// A command by its own title.
    Do(Command),
    /// A command by a shorter name, since the menu says the rest.
    As(Command, &'static str),
    /// A command that turns something on and off, by what the next press does: on, then off.
    Either(Command, [&'static str; 2]),
    /// A line between groups.
    Rule,
    /// A menu in the menu.
    More(&'static str, &'static [Entry]),
    /// Gives the window the whole screen, and back.
    FullScreen,
}

use Entry::{As, Do, Either, FullScreen, More, Rule};

/// The menus from left to right. Undo to Select All, Minimize and Zoom are there already: the system
/// has them in "Edit" and "Window", and a press of one comes as its key.
pub(super) const MENUS: [(&str, &[Entry]); 7] = [
    ("File", FILE),
    ("Edit", EDIT),
    ("View", VIEW),
    ("Go", GO),
    ("Tools", TOOLS),
    ("Window", WINDOW),
    ("Help", HELP),
];

/// What the menu with Maia's name has below About and Settings.
pub(super) const OWN: &[Entry] = &[
    As(Command::ChooseTheme, "Choose Theme…"),
    More(
        "Settings File",
        &[
            Do(Command::OpenConfig),
            Do(Command::RevealConfig),
            Do(Command::ResetConfig),
        ],
    ),
    Rule,
    As(Command::CheckUpdates, "Check for Updates…"),
    Do(Command::UpdateMaia),
    Do(Command::SetDefault),
    Do(Command::Install),
    Do(Command::Uninstall),
    Rule,
];

const FILE: &[Entry] = &[
    Do(Command::NewWindow),
    Do(Command::NewTab),
    Do(Command::NewFolder),
    Do(Command::NewFile),
    Do(Command::NewSmart),
    Rule,
    Do(Command::Activate),
    Do(Command::OpenWith),
    More(
        "Open In",
        &[
            As(Command::OpenInNewTab, "New Tab"),
            As(Command::OpenInNewWindow, "New Window"),
            As(Command::OpenInRightSplit, "Panel to the Right"),
            As(Command::OpenInBottomSplit, "Panel Below"),
        ],
    ),
    Do(Command::OpenInEditor),
    Do(Command::OpenWebLink),
    Do(Command::ShowInSystem),
    Do(Command::CloseTab),
    Do(Command::CloseAllTabs),
    Rule,
    Do(Command::Properties),
    Do(Command::Rename),
    Do(Command::BatchRename),
    Do(Command::Duplicate),
    Do(Command::CreateLink),
    Do(Command::OpenLinkTarget),
    Either(Command::ToggleBookmark, ["Add Bookmark", "Remove Bookmark"]),
    Do(Command::PinToTop),
    More(
        "Compress",
        &[
            As(Command::CompressZip, "Zip"),
            As(Command::CompressTarGz, "Tar.gz"),
            As(Command::CompressTarXz, "Tar.xz"),
            As(Command::Compress7z, "7-Zip"),
            As(Command::CompressLocked, "With Password…"),
        ],
    ),
    Do(Command::ExtractHere),
    More("Picture", PICTURE),
    More("Convert", CONVERT),
    Do(Command::EditTags),
    Do(Command::PreviousVersions),
    Rule,
    Do(Command::RestoreTrash),
    Do(Command::Trash),
    Do(Command::DeletePermanent),
    Do(Command::EmptyTrash),
    Rule,
    More(
        "Send",
        &[
            As(Command::SendToPhone, "To Phone…"),
            As(Command::Email, "By Email"),
        ],
    ),
    Do(Command::Print),
    Rule,
    Do(Command::SearchEverywhere),
    Do(Command::ContentSearch),
    Do(Command::FocusFilter),
    Do(Command::TypesFilter),
    Do(Command::SaveSmart),
];

const PICTURE: &[Entry] = &[
    Do(Command::RotateLeft),
    Do(Command::RotateRight),
    Do(Command::CropPicture),
    More(
        "Resize",
        &[
            As(Command::ResizeHalf, "Half Size"),
            As(Command::ResizeQuarter, "Quarter Size"),
            As(Command::ResizeFit, "To Fit 1920 px"),
            As(Command::ResizeCustom, "Another Size…"),
        ],
    ),
    Rule,
    Do(Command::SetWallpaper),
];

const CONVERT: &[Entry] = &[
    As(Command::ConvertJpg, "JPG"),
    As(Command::ConvertPng, "PNG"),
    As(Command::ConvertWebp, "WebP"),
    As(Command::ConvertPdf, "PDF…"),
    Rule,
    As(Command::ConvertMp3, "MP3"),
    As(Command::ConvertOpus, "Opus"),
    As(Command::ConvertFlac, "FLAC"),
    Rule,
    As(Command::ConvertMp4, "MP4"),
    As(Command::ConvertWebm, "WebM"),
    As(Command::ConvertSoundMp3, "Sound Only (MP3)"),
    Rule,
    Do(Command::MergePdfs),
    Do(Command::SplitPdf),
];

const EDIT: &[Entry] = &[
    // Those of the system have signs there, and a group has them everywhere or nowhere.
    Rule,
    Do(Command::SelectNone),
    Do(Command::InvertSelection),
    Do(Command::SelectMatching),
    Rule,
    Do(Command::PasteEarlier),
    Do(Command::CopyTo),
    Do(Command::MoveTo),
    Do(Command::CopyPathRaw),
    More(
        "Copy As",
        &[
            As(Command::CopyName, "Name"),
            As(Command::CopyPath, "Path for a Shell"),
            As(Command::CopyPathRelative, "Relative Path"),
            As(Command::CopyPathLine, "Path with Line"),
            As(Command::CopyCodeBlocks, "Code Blocks"),
            As(Command::CopyWebLink, "Web Link"),
        ],
    ),
    More(
        "Shelf",
        &[
            Do(Command::AddToShelf),
            Do(Command::ShelfMoveHere),
            Do(Command::ShelfCopyHere),
            Do(Command::ClearShelf),
        ],
    ),
    Rule,
    Do(Command::UndoHistory),
    Rule,
];

const VIEW: &[Entry] = &[
    As(Command::ViewMedium, "as Medium Icons"),
    As(Command::ViewLarge, "as Large Icons"),
    As(Command::ViewXL, "as Extra Large Icons"),
    As(Command::ViewDetails, "as Details"),
    As(Command::ViewList, "as List"),
    As(Command::ViewTree, "as Tree"),
    As(Command::ViewColumns, "as Columns"),
    As(Command::ViewStack, "as Stack"),
    Rule,
    More("Sort By", SORT),
    More("Group By", GROUP),
    As(Command::ToggleFlatten, "Include Subfolders"),
    As(Command::SavedView, "Saved View Settings…"),
    Rule,
    Either(Command::ToggleSidebar, ["Show Sidebar", "Hide Sidebar"]),
    Either(Command::ToggleInspector, ["Show Preview", "Hide Preview"]),
    Do(Command::QuickLook),
    Either(Command::TerminalPanel, ["Show Terminal", "Hide Terminal"]),
    More(
        "Preview",
        &[
            Do(Command::EditInPreview),
            Do(Command::FindInPreview),
            Do(Command::WidenPage),
            Rule,
            As(Command::InspectorLineNumbers, "Line Numbers"),
            As(Command::InspectorWrap, "Word Wrap"),
            As(Command::InspectorSource, "Source"),
            As(Command::InspectorBlame, "Blame"),
            As(Command::InspectorFollow, "Follow"),
            As(Command::InspectorMinimap, "Image Minimap"),
        ],
    ),
    Rule,
    As(Command::ToggleHidden, "Hidden Files"),
    As(Command::ToggleSystem, "System Files"),
    As(Command::ToggleExtensions, "File Extensions"),
    As(Command::ToggleReadme, "Folder README"),
    As(Command::ToggleRecents, "Recents"),
    Do(Command::ViewPictures),
    Do(Command::ViewCalendar),
    Rule,
    Do(Command::SplitRight),
    Do(Command::SplitBottom),
    Do(Command::ClosePanel),
    More(
        "Other Panel",
        &[
            Do(Command::CopyToOther),
            Do(Command::MoveToOther),
            Rule,
            Do(Command::ComparePanels),
            Do(Command::SelectDifferences),
            Do(Command::SyncPanels),
            Rule,
            Do(Command::FocusNextPanel),
            Do(Command::FocusPrevPanel),
        ],
    ),
    Rule,
    Do(Command::ZoomIn),
    Do(Command::ZoomOut),
    Do(Command::FontBigger),
    Do(Command::FontSmaller),
    Rule,
    Do(Command::Refresh),
    Rule,
    FullScreen,
];

const SORT: &[Entry] = &[
    As(Command::SortName, "Name"),
    As(Command::SortSize, "Size"),
    As(Command::SortModified, "Date Modified"),
    As(Command::SortCreated, "Date Created"),
    As(Command::SortType, "Type"),
    As(Command::SortTags, "Tag"),
    As(Command::SortTaken, "Date Taken"),
    As(Command::SortDimensions, "Dimensions"),
    As(Command::SortDuration, "Duration"),
    As(Command::SortColour, "Colour"),
    Rule,
    As(Command::ToggleFoldersFirst, "Folders First"),
    As(Command::ToggleRecentsOnTop, "Recent on Top"),
];

const GROUP: &[Entry] = &[
    As(Command::GroupNone, "None"),
    Rule,
    As(Command::GroupName, "Name"),
    As(Command::GroupType, "Type"),
    As(Command::GroupDate, "Date Modified"),
    As(Command::GroupCreated, "Date Created"),
    As(Command::GroupAccessed, "Date Accessed"),
    As(Command::GroupTaken, "Date Taken"),
    As(Command::GroupSize, "Size"),
    As(Command::GroupItems, "Total Items"),
    As(Command::GroupUsage, "Folder Usage"),
    As(Command::GroupTag, "Tag"),
    As(Command::GroupOrigin, "Origin"),
    As(Command::GroupDeleted, "Date Deleted"),
    As(Command::GroupOriginal, "Original Location"),
    As(Command::GroupFree, "Free Space"),
    As(Command::GroupFs, "File System"),
    As(Command::GroupFull, "Percent Full"),
    Rule,
    Do(Command::GroupExpandAll),
    Do(Command::GroupCollapseAll),
];

const GO: &[Entry] = &[
    Do(Command::Back),
    Do(Command::Forward),
    As(Command::Up, "Enclosing Folder"),
    Rule,
    Do(Command::Home),
    Do(Command::Computer),
    Do(Command::Timeline),
    As(Command::RecentProjects, "Recent Projects…"),
    Rule,
    As(Command::GoTo, "Go To…"),
    As(Command::AddressBar, "Edit Path…"),
    Do(Command::Jump),
    As(Command::QuickOpen, "Quick Open…"),
    Do(Command::SubfolderMenu),
    Rule,
    Do(Command::SetMark),
    Do(Command::GoToMark),
    Rule,
    Do(Command::ConnectServer),
];

const TOOLS: &[Entry] = &[
    As(Command::Palette, "Command Palette…"),
    As(Command::CustomActions, "Custom Actions…"),
    Rule,
    Do(Command::CompareFiles),
    Do(Command::FindDuplicates),
    Do(Command::SpaceUsed),
    Do(Command::FreeUpSpace),
    Do(Command::TidyFolder),
    Do(Command::CleanBuilds),
    Do(Command::CleanBuildsHome),
    Do(Command::WhatsUsing),
    Do(Command::WhatsUsingPort),
    Rule,
    More(
        "Terminal",
        &[
            Do(Command::OpenTerminal),
            Do(Command::NewTerminal),
            Do(Command::CloseTerminal),
            Do(Command::NextTerminal),
            Do(Command::PrevTerminal),
            Do(Command::FindInTerminal),
        ],
    ),
    More(
        "Code",
        &[
            Do(Command::CodeSearch),
            Do(Command::FindTodos),
            Do(Command::RunTask),
        ],
    ),
    More(
        "Git",
        &[
            As(Command::GitChanges, "Changes"),
            As(Command::GitHistory, "History"),
            As(Command::GitBranches, "Branches"),
            As(Command::GitSearch, "Search History"),
            As(Command::OnlyChanged, "Only Changed Files"),
            Rule,
            Do(Command::GitIgnore),
            Do(Command::GitIgnoreExt),
            Rule,
            Do(Command::GitHubProfile),
        ],
    ),
    Rule,
    Do(Command::Transfers),
];

const WINDOW: &[Entry] = &[
    Rule,
    As(Command::PrevTab, "Show Previous Tab"),
    As(Command::NextTab, "Show Next Tab"),
    As(Command::OpenTabInWindow, "Move Tab to New Window"),
    Do(Command::DuplicateTab),
    Either(Command::PinTab, ["Pin Tab", "Unpin Tab"]),
    Do(Command::ReopenTab),
    As(Command::TabSearch, "Search Tabs…"),
    More(
        "Tabs",
        &[
            Do(Command::MoveTabLeft),
            Do(Command::MoveTabRight),
            Rule,
            Do(Command::CloseOtherTabs),
            Do(Command::CloseLeftTabs),
            Do(Command::CloseRightTabs),
        ],
    ),
    Rule,
    More(
        "Layouts",
        &[
            Do(Command::SaveLayout),
            Do(Command::LoadLayout),
            Do(Command::DeleteLayout),
        ],
    ),
    Rule,
];

const HELP: &[Entry] = &[
    Do(Command::Welcome),
    Do(Command::WhatsNew),
    Rule,
    Do(Command::Hints),
];

/// The commands in no menu here, which a test holds against all there are.
#[cfg(test)]
pub(super) const LEFT_OUT: &[Command] = &[
    // The system's own items.
    Command::Undo,
    Command::Redo,
    Command::Cut,
    Command::Copy,
    Command::Paste,
    Command::SelectAll,
    Command::Quit,
    // They stand above the rest in the menu with Maia's name.
    Command::About,
    Command::Options,
    // Menus themselves, which open at what is chosen or in the window.
    Command::ContextMenu,
    Command::MainMenu,
    Command::QuickMenu,
    // Only of use as keys.
    Command::Tab1,
    Command::Tab2,
    Command::Tab3,
    Command::Tab4,
    Command::Tab5,
    Command::Tab6,
    Command::Tab7,
    Command::Tab8,
    Command::LastTab,
    Command::ToggleSelection,
    Command::FilterSidebar,
    // "Sort By" has them by choosing the same again.
    Command::SortNameAsc,
    Command::SortNameDesc,
    Command::SortSizeAsc,
    Command::SortSizeDesc,
    Command::SortFullAsc,
    Command::SortFullDesc,
    // In Options.
    Command::ToggleAnimations,
    Command::ToggleSmooth,
    Command::ToggleSharePlace,
    // Of Windows.
    Command::RunAsAdministrator,
    Command::SystemProperties,
];
