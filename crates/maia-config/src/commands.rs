//! Everything Maia can be told to do, by name. The palette, the menus, the keys and the
//! person's own files all refer to commands by the same id, so an id never changes.

use std::sync::LazyLock;

use maia_base::{bin, can, command_key, terminal_key, the_bin};
use maia_fs::look::{GroupBy, SortKey};

use crate::sys::KEYS;

/// Where a command is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(missing_docs, reason = "each is named after its title")]
pub enum Category {
    Navigate,
    Files,
    Selection,
    Tabs,
    Panels,
    View,
    Sort,
    Group,
    Inspector,
    Layouts,
    General,
}

impl Category {
    /// Every category in the order they are listed.
    pub const ALL: [Self; 11] = [
        Self::Navigate,
        Self::Files,
        Self::Selection,
        Self::Tabs,
        Self::Panels,
        Self::View,
        Self::Sort,
        Self::Group,
        Self::Inspector,
        Self::Layouts,
        Self::General,
    ];

    /// What it is called.
    pub fn title(self) -> &'static str {
        match self {
            Self::Navigate => "Navigate",
            Self::Files => "Files",
            Self::Selection => "Selection",
            Self::Tabs => "Tabs",
            Self::Panels => "Panels",
            Self::View => "View",
            Self::Sort => "Sort",
            Self::Group => "Group By",
            Self::Inspector => "Inspector",
            Self::Layouts => "Layouts",
            Self::General => "General",
        }
    }
}

/// What is known of a command.
#[derive(Debug)]
pub struct Info {
    /// What it is written as in the person's files. It never changes.
    pub id: &'static str,
    /// Where it is listed.
    pub category: Category,
    /// What it is called.
    pub title: &'static str,
    /// What it does, in a sentence.
    pub about: &'static str,
    /// Its keys, until the person chooses others.
    pub keys: &'static [&'static str],
}

macro_rules! commands {
    ($($name:ident, $id:literal, $category:ident, $title:expr, $about:expr, [$($key:literal),*];)*) => {
        /// A command.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[expect(missing_docs, reason = "`Info::about` says what each does")]
        pub enum Command { $($name),* }

        impl Command {
            /// Every command, in the order they are listed.
            pub const ALL: &'static [Self] = &[$(Self::$name),*];
        }

        static INFOS: LazyLock<Vec<Info>> = LazyLock::new(|| vec![$(Info {
            id: $id,
            category: Category::$category,
            title: $title,
            about: $about,
            keys: keys(Command::$name, &[$($key),*]),
        }),*]);
    };
}

/// The keys of `command` on this system, which are `usual` when it has no others.
fn keys(command: Command, usual: &'static [&'static str]) -> &'static [&'static str] {
    let own = KEYS.iter().find(|(known, _)| *known == command);
    own.map_or(usual, |(_, keys)| keys)
}

impl Command {
    /// Those that this system has, in the order they are listed.
    pub fn here() -> impl Iterator<Item = Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(|command| command.is_here())
    }

    /// Whether this system has it.
    pub fn is_here(self) -> bool {
        match self {
            Self::Install | Self::Uninstall => can::JOIN,
            Self::SetDefault => can::OPEN_FOLDERS,
            Self::ShowInSystem => can::SHOW_IN_SYSTEM,
            Self::SystemProperties => can::SYSTEM_PROPERTIES,
            Self::RunAsAdministrator => can::RUN_AS_ADMINISTRATOR,
            Self::PreviousVersions => can::SNAPSHOTS,
            Self::ConnectServer => can::NETWORK_PLACES,
            Self::Email => can::MAIL_FILES,
            Self::RestoreTrash | Self::EmptyTrash => can::TRASH,
            Self::QuickLook => can::MAC_STYLE,
            _ => true,
        }
    }

    /// What is known of it.
    pub fn info(self) -> &'static Info {
        #[expect(
            clippy::indexing_slicing,
            reason = "the macro makes one for each command"
        )]
        &INFOS[self as usize]
    }

    /// The command written as `id`.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|command| command.info().id == id)
    }

    /// The grouping it chooses.
    pub fn group(self) -> Option<GroupBy> {
        Some(match self {
            Self::GroupNone => GroupBy::None,
            Self::GroupName => GroupBy::Name,
            Self::GroupType => GroupBy::Type,
            Self::GroupDate => GroupBy::Modified,
            Self::GroupCreated => GroupBy::Created,
            Self::GroupAccessed => GroupBy::Accessed,
            Self::GroupSize => GroupBy::Size,
            Self::GroupItems => GroupBy::TotalItems,
            Self::GroupUsage => GroupBy::Usage,
            Self::GroupDeleted => GroupBy::Deleted,
            Self::GroupOriginal => GroupBy::Original,
            Self::GroupFree => GroupBy::FreeSpace,
            Self::GroupFs => GroupBy::FileSystem,
            Self::GroupFull => GroupBy::PercentFull,
            Self::GroupTag => GroupBy::Tag,
            Self::GroupTaken => GroupBy::Taken,
            Self::GroupOrigin => GroupBy::Origin,
            _ => return None,
        })
    }

    /// The order it chooses, and which way round when it says so itself.
    pub fn sort(self) -> Option<(SortKey, Option<bool>)> {
        Some(match self {
            Self::SortName => (SortKey::Name, None),
            Self::SortSize => (SortKey::Size, None),
            Self::SortModified => (SortKey::Modified, None),
            Self::SortType => (SortKey::Type, None),
            Self::SortCreated => (SortKey::Created, None),
            Self::SortTags => (SortKey::Tags, None),
            Self::SortTaken => (SortKey::Taken, None),
            Self::SortDimensions => (SortKey::Dimensions, None),
            Self::SortDuration => (SortKey::Duration, None),
            Self::SortColour => (SortKey::Colour, None),
            Self::SortNameAsc => (SortKey::Name, Some(false)),
            Self::SortNameDesc => (SortKey::Name, Some(true)),
            Self::SortSizeAsc => (SortKey::Size, Some(false)),
            Self::SortSizeDesc => (SortKey::Size, Some(true)),
            Self::SortFullAsc => (SortKey::Usage, Some(false)),
            Self::SortFullDesc => (SortKey::Usage, Some(true)),
            _ => return None,
        })
    }
}

/// The groupings in the order a menu has them.
pub const GROUPINGS: [Command; 17] = [
    Command::GroupNone,
    Command::GroupName,
    Command::GroupSize,
    Command::GroupCreated,
    Command::GroupDate,
    Command::GroupAccessed,
    Command::GroupTaken,
    Command::GroupItems,
    Command::GroupType,
    Command::GroupTag,
    Command::GroupOrigin,
    Command::GroupUsage,
    Command::GroupDeleted,
    Command::GroupOriginal,
    Command::GroupFree,
    Command::GroupFs,
    Command::GroupFull,
];

commands! {
    GoTo, "goto", Navigate, "Go To",
        "Jump to a place, a recent folder, or type a path with completion.", ["Ctrl+P"];
    AddressBar, "address_bar", Navigate, "Edit Path",
        "Open Go To prefilled with the current folder's path.", ["Ctrl+L", "Alt+D"];
    Back, "back", Navigate, "Back",
        "Go to the previous folder in this tab's history.", ["Alt+Left", "Mouse4"];
    Forward, "forward", Navigate, "Forward",
        "Go to the next folder in this tab's history.", ["Alt+Right", "Mouse5"];
    Up, "up", Navigate, "Up",
        "Go to the parent folder and select the folder you came from.", ["Alt+Up", "Backspace"];
    Home, "home", Navigate, "Home",
        "Go to your home folder.", ["Alt+Home"];
    Timeline, "timeline", Navigate, "Timeline",
        "Files changed in the last month anywhere in your home folder, newest first, by day.", [];
    Computer, "computer", Navigate, "Computer",
        "Show drives and volumes; open an unmounted one to mount it.", [];
    ConnectServer, "connect_server", Navigate, "Connect to Server…",
        "Open a network share (smb, sftp, ftp, WebDAV) by its address.", [];
    Refresh, "refresh", Navigate, "Refresh",
        "Re-read this folder and reload previews, keeping scroll and selection.", ["Ctrl+R", "Alt+R"];
    Activate, "activate", Navigate, "Open",
        "Open the selected folder here or open files with their default app.", ["Enter"];
    OpenInNewTab, "open_in_new_tab", Navigate, "Open in New Tab",
        "Open selected folders in new tabs; files open their containing folder.", ["Ctrl+Enter"];
    OpenInNewWindow, "open_in_new_window", Navigate, "Open in New Window",
        "Open the selected folder (or this one) in a separate window.", ["Ctrl+N"];
    OpenInRightSplit, "open_in_right_split", Navigate, "Open to the Right",
        "Open the selected folder in a new panel to the right, in a split.", ["Ctrl+Alt+Right"];
    OpenInBottomSplit, "open_in_bottom_split", Navigate, "Open Below",
        "Open the selected folder in a new panel at the bottom, in a split.", ["Ctrl+Alt+Down"];
    OpenTerminal, "open_terminal", Navigate, "Open Terminal Here",
        "Start your terminal in the current folder.", ["Ctrl+Shift+Backtick"];
    GitHubProfile, "github_profile", Navigate, "GitHub Profile",
        "Your GitHub profile through gh: followers, achievements, your year and what you did lately.", [];
    RecentProjects, "recent_projects", Navigate, "Recent Projects",
        "Open one of the git repositories in your home folder, the ones you were in last first.", ["Ctrl+Alt+P"];
    QuickOpen, "quick_open", Navigate, "Quick Open",
        "Find any file in this project by a few letters of its path.", ["Ctrl+O"];
    SetMark, "set_mark", Navigate, "Set Mark…",
        "Give this place a letter: the file under the cursor, or the folder.", ["Ctrl+M"];
    Jump, "jump", Navigate, "Jump to Folder…",
        "Go to a folder you use often by a few letters of its name; with zoxide installed, its folders too.", ["Ctrl+G"];
    GoToMark, "go_to_mark", Navigate, "Go to Mark…",
        "Go back to a place marked with a letter.", ["Ctrl+Quote"];
    RunTask, "run_task", Navigate, "Run Task…",
        "Run a script, target or recipe of this project in your terminal.", ["Ctrl+Shift+B"];
    ToggleBookmark, "toggle_bookmark", Navigate, "Toggle Bookmark",
        "Add or remove the current folder (or selection) from bookmarks.", ["Ctrl+D"];
    OpenLinkTarget, "open_link_target", Navigate, "Open Link Target Location",
        "Go to the folder containing a symlink's target.", [];
    SubfolderMenu, "path_dropdown", Navigate, "Subfolder Menu",
        "List the subfolders of the current folder for quick descent.", ["Alt+Down"];
    NewTab, "new_tab", Tabs, "New Tab",
        "Open a new tab.", ["Ctrl+T"];
    CloseTab, "close_tab", Tabs, "Close Tab",
        "Close the current tab.", ["Ctrl+W", "Ctrl+F4"];
    CloseAllTabs, "close_all_tabs", Tabs, "Close All Tabs",
        "Close every tab in this panel except a fresh one.", ["Ctrl+Shift+W"];
    PinTab, "pin_tab", Tabs, "Pin Tab",
        "Keep this tab small at the left and out of Close Other Tabs; again to unpin.", [];
    CloseOtherTabs, "close_other_tabs", Tabs, "Close Other Tabs",
        "Close all tabs in this panel except the current one.", [];
    CloseRightTabs, "close_right_tabs", Tabs, "Close Right Tabs",
        "Close the tabs to the right of the current one.", [];
    CloseLeftTabs, "close_left_tabs", Tabs, "Close Left Tabs",
        "Close the tabs to the left of the current one.", [];
    OpenTabInWindow, "open_tab_in_window", Tabs, "Open in Window",
        "Move the current tab into a new window.", [];
    ReopenTab, "reopen_tab", Tabs, "Reopen Closed Tab",
        "Bring back the most recently closed tab.", ["Ctrl+Shift+T"];
    DuplicateTab, "duplicate_tab", Tabs, "Duplicate Tab",
        "Open a copy of the current tab next to it.", [];
    NextTab, "next_tab", Tabs, "Next Tab",
        "Switch to the tab on the right.", ["Ctrl+Tab", "Ctrl+PageDown"];
    PrevTab, "prev_tab", Tabs, "Previous Tab",
        "Switch to the tab on the left.", ["Ctrl+Shift+Tab", "Ctrl+PageUp"];
    MoveTabLeft, "move_tab_left", Tabs, "Shift Tab Left",
        "Move the current tab one place left.", ["Ctrl+Shift+PageUp"];
    MoveTabRight, "move_tab_right", Tabs, "Shift Tab Right",
        "Move the current tab one place right.", ["Ctrl+Shift+PageDown"];
    Tab1, "select_tab_1", Tabs, "Select Tab 1",
        "Switch to the first tab.", ["Ctrl+1"];
    Tab2, "select_tab_2", Tabs, "Select Tab 2",
        "Switch to the second tab.", ["Ctrl+2"];
    Tab3, "select_tab_3", Tabs, "Select Tab 3",
        "Switch to the third tab.", ["Ctrl+3"];
    Tab4, "select_tab_4", Tabs, "Select Tab 4",
        "Switch to the fourth tab.", ["Ctrl+4"];
    Tab5, "select_tab_5", Tabs, "Select Tab 5",
        "Switch to the fifth tab.", ["Ctrl+5"];
    Tab6, "select_tab_6", Tabs, "Select Tab 6",
        "Switch to the sixth tab.", ["Ctrl+6"];
    Tab7, "select_tab_7", Tabs, "Select Tab 7",
        "Switch to the seventh tab.", ["Ctrl+7"];
    Tab8, "select_tab_8", Tabs, "Select Tab 8",
        "Switch to the eighth tab.", ["Ctrl+8"];
    LastTab, "select_last_tab", Tabs, "Select Last Tab",
        "Switch to the rightmost tab.", ["Ctrl+9"];
    TabSearch, "tab_search", Tabs, "Search Tabs",
        "Find an open or recently closed tab by name.", ["Ctrl+Shift+E"];
    SplitRight, "split_right", Panels, "Split Right",
        "Split this panel and show the current tab on the right.", ["Ctrl+Shift+S"];
    SplitBottom, "split_bottom", Panels, "Split Bottom",
        "Split this panel and show the current tab below.", ["Ctrl+S"];
    ClosePanel, "close_panel", Panels, "Close Panel",
        "Close this panel and all its tabs.", ["Ctrl+Shift+F4"];
    FocusNextPanel, "focus_next_panel", Panels, "Focus Next Panel",
        "Move keyboard focus to the next panel.", ["Tab"];
    FocusPrevPanel, "focus_prev_panel", Panels, "Focus Previous Panel",
        "Move keyboard focus to the previous panel.", ["Shift+Tab"];
    CopyToOther, "copy_to_other_panel", Panels, "Copy to Other Panel",
        "Copy the selection into the folder of the previously focused panel.", ["F5"];
    MoveToOther, "move_to_other_panel", Panels, "Move to Other Panel",
        "Move the selection into the folder of the previously focused panel.", ["F6"];
    ComparePanels, "compare_panels", Panels, "Compare Panels",
        "Mark what only one panel has, what is newer and what differs in size.", [];
    SelectDifferences, "select_differences", Panels, "Select Differences",
        "Select the entries Compare Panels marks in this panel.", [];
    SyncPanels, "sync_to_other_panel", Panels, "Sync to Other Panel",
        "Copy what is missing or newer here into the other panel's folder.", [];
    TerminalPanel, "terminal_panel", Panels, "Terminal Panel",
        "Show a terminal under the files that follows the folder shown.", ["Ctrl+Backtick"];
    NewTerminal, "new_terminal", Panels, "New Terminal",
        concat!("Open another shell in the terminal panel, in the folder shown. ", terminal_key!(), "T does it too while the terminal has the keyboard."), [];
    CloseTerminal, "close_terminal", Panels, "Close Terminal",
        concat!("Close the shell shown in the terminal panel; the panel closes with the last one. ", terminal_key!(), "W in the terminal."), [];
    NextTerminal, "next_terminal", Panels, "Next Terminal",
        concat!("Show the next shell in the terminal panel. ", terminal_key!(), "PageDown in the terminal."), [];
    PrevTerminal, "prev_terminal", Panels, "Previous Terminal",
        concat!("Show the shell before in the terminal panel. ", terminal_key!(), "PageUp in the terminal."), [];
    FindInTerminal, "find_in_terminal", Panels, "Find in Terminal",
        concat!("Search what the shell shown wrote, scrollback included: Enter for the next match, Shift+Enter for the one before. ", terminal_key!(), "F in the terminal."), [];
    ToggleFlatten, "toggle_flatten", View, "Include Subfolders",
        "Show every file under this folder in one flat, searchable list. In the tree every folder opens, or all of them fold.", ["Ctrl+E"];
    FocusFilter, "focus_filter", View, "Focus Filter",
        "Put the cursor in the filter box. It also takes size>10M, modified<7d, type:pictures, ext:pdf, owner:root, /regex/, a | b and -word.", ["Ctrl+F"];
    SearchEverywhere, "search_meaning", View, "Search Everywhere",
        "Find files and folders in your home folder by name, and by what they are about with search by meaning on.", ["Ctrl+K"];
    ContentSearch, "search_contents", View, "Search File Contents",
        "Switch the filter between file names and the text inside files.", ["Ctrl+Shift+F"];
    SaveSmart, "save_smart_folder", View, "Save as Smart Folder…",
        "Keep this folder's search in the sidebar, searched again each time it opens.", [];
    NewSmart, "new_smart_folder", View, "New Smart Folder…",
        "A saved search in the sidebar: a folder and what to find in it, written as in the filter.", [];
    CodeSearch, "search_code", View, "Search Code",
        "Find text in this project's files, by word, case or regular expression.", ["Ctrl+Alt+F"];
    FindTodos, "find_todos", View, "Find TODOs",
        "List every TODO, FIXME, HACK and XXX comment in this project.", [];
    ViewPictures, "view_pictures", View, "View Pictures",
        "Show this folder's pictures full window, from the one under the cursor; Space plays them as a slideshow.", ["F3"];
    ViewCalendar, "view_calendar", View, "View Calendar",
        "This folder's pictures on a calendar by the day they were taken; pick days to select their pictures.", ["Shift+F3"];
    TypesFilter, "types_filter", View, "Filter by Type",
        "Choose which file types are shown.", ["Alt+T"];
    ToggleHidden, "toggle_hidden", View, "Toggle Hidden Files",
        "Show or hide dotfiles.", ["Ctrl+H"];
    ToggleSystem, "toggle_system", View, "Toggle System Files",
        "Show or hide backup files and special files (sockets, devices).", [];
    ToggleExtensions, "toggle_extensions", View, "Toggle File Extensions",
        "Show or hide file name extensions.", [];
    ToggleRecents, "toggle_recents", View, "Toggle Recents",
        "Mark recently used items with a dot.", [];
    ToggleReadme, "toggle_readme", View, "Toggle Folder README",
        "Show a folder's README below its files.", [];
    ToggleRecentsOnTop, "toggle_recents_on_top", View, "Toggle Recents on Top",
        "Sort recently used items above the rest.", [];
    ToggleSidebar, "toggle_sidebar", View, "Toggle Sidebar",
        "Show or hide the quick access sidebar.", ["Ctrl+B"];
    FilterSidebar, "filter_sidebar", View, "Filter Sidebar",
        "Narrow the sidebar's places by name. Typing while pointing at the sidebar does it too.", [];
    ZoomIn, "zoom_in", View, "Zoom In",
        concat!("Step toward bigger icons (also ", command_key!(), "wheel)."), ["Ctrl+Equals", "Ctrl+Plus"];
    ZoomOut, "zoom_out", View, "Zoom Out",
        concat!("Step toward denser views (also ", command_key!(), "wheel)."), ["Ctrl+Minus"];
    ViewDetails, "view_details", View, "View Details",
        "A table with sortable columns.", ["Ctrl+Shift+1", "Ctrl+0"];
    ViewTree, "view_tree", View, "View Tree",
        "The details table with folders you can unfold in place.", ["Ctrl+Shift+2"];
    ViewList, "view_list", View, "View List",
        "Compact names flowing down in columns, scrolling sideways.", ["Ctrl+Shift+3"];
    ViewMedium, "view_medium", View, "View Medium Icons",
        "A grid of medium icons.", ["Ctrl+Shift+4"];
    ViewLarge, "view_large", View, "View Large Icons",
        "A grid of large thumbnails.", ["Ctrl+Shift+5"];
    ViewXL, "view_xl", View, "View XL Icons",
        "The biggest thumbnails.", ["Ctrl+Shift+6"];
    ViewColumns, "view_columns", View, "View Columns",
        "One column per folder, from your home folder or the drive down to this one.", ["Ctrl+Shift+7"];
    ViewStack, "view_stack", View, "View Stack",
        "The items standing in a row, the one at the cursor turned to face you; flip through them with the arrows or the wheel.", ["Ctrl+Shift+8"];
    GroupNone, "group_none", Group, "Clear Grouping",
        "List everything in one run, without group headers.", [];
    GroupName, "group_name", Group, "Group by Name",
        "Alphabetical ranges.", [];
    GroupType, "group_type", Group, "Group by Type",
        "One group per file type.", [];
    GroupDate, "group_date", Group, "Group by Date Modified",
        "Today, yesterday, last week… by modification time.", [];
    GroupCreated, "group_created", Group, "Group by Date Created",
        "Today, yesterday, last week… by creation time.", [];
    GroupAccessed, "group_accessed", Group, "Group by Date Accessed",
        "Today, yesterday, last week… by last access.", [];
    GroupSize, "group_size", Group, "Group by Size",
        "Size buckets from empty to huge.", [];
    GroupItems, "group_total_items", Group, "Group by Total Items",
        "Folders by how many items they contain.", [];
    GroupUsage, "group_folder_usage", Group, "Group by Folder Usage",
        "By each item's share of this folder's size.", [];
    GroupDeleted, "group_date_deleted", Group, "Group by Date Deleted",
        concat!("By when items were deleted (", bin!(), " only)."), [];
    GroupOriginal, "group_original_location", Group, "Group by Original Location",
        concat!("By the folder items were deleted from (", bin!(), " only)."), [];
    GroupFree, "group_free_space", Group, "Group by Free Space",
        "Drives by free space (Computer only).", [];
    GroupFs, "group_file_system", Group, "Group by File System",
        "Drives by file system (Computer only).", [];
    GroupFull, "group_percent_full", Group, "Group by Percent Full",
        "Drives by how full they are (Computer only).", [];
    GroupTag, "group_tag", Group, "Group by Tag",
        "One group per tag, colour labels first; an item shows under its first tag only.", [];
    GroupTaken, "group_date_taken", Group, "Group by Date Taken",
        "Photos and films by the month they were taken, newest first.", [];
    GroupOrigin, "group_origin", Group, "Group by Origin",
        "Downloads by the site they came from, as the browser marked them; the rest under Unknown.", [];
    GroupExpandAll, "group_expand_all", Group, "Expand All Groups",
        "Open every group.", [];
    GroupCollapseAll, "group_collapse_all", Group, "Collapse All Groups",
        "Close every group, leaving just the headers.", [];
    SavedView, "saved_view_settings", View, "Saved View Settings",
        "Remember this view for this folder, its subfolders, or everywhere.", [];
    SortName, "sort_name", Sort, "Sort by Name",
        "Sort by name; repeat to reverse.", ["Ctrl+Alt+1"];
    SortSize, "sort_size", Sort, "Sort by Size",
        "Sort by size (largest first); repeat to reverse.", ["Ctrl+Alt+2"];
    SortModified, "sort_modified", Sort, "Sort by Date Modified",
        "Sort by modification time (newest first); repeat to reverse.", ["Ctrl+Alt+3"];
    SortType, "sort_type", Sort, "Sort by Type",
        "Sort by type; repeat to reverse.", ["Ctrl+Alt+4"];
    SortCreated, "sort_created", Sort, "Sort by Date Created",
        "Sort by creation time; repeat to reverse.", [];
    SortTags, "sort_tags", Sort, "Sort by Tag",
        "By each item's first tag: colour labels in their order, then words A to Z; untagged last.", [];
    SortTaken, "sort_date_taken", Sort, "Sort by Date Taken",
        "Photos by when they were taken, films by when they were made (newest first); the rest last.", [];
    SortDimensions, "sort_dimensions", Sort, "Sort by Dimensions",
        "Pictures and films by their pixels (largest first); the rest last.", [];
    SortDuration, "sort_duration", Sort, "Sort by Duration",
        "Recordings and films by how long they play (longest first); the rest last.", [];
    SortNameAsc, "sort_name_asc", Sort, "Sort by Name Asc",
        "Sort A to Z.", [];
    SortNameDesc, "sort_name_desc", Sort, "Sort by Name Desc",
        "Sort Z to A.", [];
    SortSizeAsc, "sort_size_asc", Sort, "Sort by Size Asc",
        "Smallest first (folders by their content size).", [];
    SortSizeDesc, "sort_size_desc", Sort, "Sort by Size Desc",
        "Largest first (folders by their content size).", [];
    SortFullAsc, "sort_percent_full_asc", Sort, "Sort by Percent Full Asc",
        "Drives with the most free space first (Computer only).", [];
    SortFullDesc, "sort_percent_full_desc", Sort, "Sort by Percent Full Desc",
        "Fullest drives first (Computer only).", [];
    SortColour, "sort_colour", Sort, "Sort by Colour",
        "Pictures by their main colour, red through violet, then the greys; the rest last.", [];
    ToggleFoldersFirst, "toggle_folders_first", Sort, "Toggle Folders First",
        "Switch between listing folders first or files first.", [];
    ToggleInspector, "toggle_inspector", Inspector, "Toggle Inspector",
        "Preview the item under the cursor beside the list.", ["Space", "Ctrl+I"];
    QuickLook, "quick_look", Inspector, "Quick Look",
        "See the item at the keyboard large over the window, and go through the others with the arrows; Space or Escape closes it.", [];
    InspectorLineNumbers, "inspector_line_numbers", Inspector, "Toggle Inspector Line Numbers",
        "Show or hide line numbers in text previews.", [];
    InspectorWrap, "inspector_word_wrap", Inspector, "Toggle Inspector Word Wrap",
        "Wrap long lines in text previews (remembered apart for code and for prose).", [];
    InspectorSource, "inspector_source", Inspector, "Toggle Inspector Source",
        "Show Markdown, data files and tables as written, or rendered (remembered for each).", [];
    InspectorBlame, "inspector_blame", Inspector, "Toggle Inspector Blame",
        "Who last changed each line of a file in a git repository, and when.", [];
    InspectorFollow, "inspector_follow", Inspector, "Toggle Inspector Follow",
        "Keep the preview of a growing file, such as a log, at its end as lines arrive.", [];
    EditInPreview, "edit_in_preview", Inspector, "Edit in Preview",
        concat!("Change a text file right in the preview, with find and replace; ", command_key!(), "S saves, and Undo brings back the file as it was."), ["Shift+F4"];
    CustomActions, "custom_actions", General, "Custom Actions",
        "Make and change your own commands for the right-click menu.", [];
    FindInPreview, "find_in_preview", Inspector, "Find in Preview",
        concat!("Search the text shown in the preview: Enter for the next match, Shift+Enter for the one before. ", command_key!(), "F does it too once the preview was clicked."), [];
    InspectorMinimap, "inspector_minimap", Inspector, "Toggle Inspector Image Minimap",
        "Show or hide the overview while zoomed into an image.", [];
    WidenPage, "widen_page", Inspector, "Whole Panel for Page",
        "Give the history, the changes or another page beside the list the whole panel, or put it beside the list again.", ["Ctrl+Shift+I"];
    GitHistory, "show_git_history", Inspector, "Show Git History",
        "The commits of this folder's repository as a graph, in the inspector.", [];
    GitBranches, "git_branches", Inspector, "Git Branches",
        "Switch or create a branch, use the stash, open another work tree.", [];
    OnlyChanged, "only_changed", View, "Show Only Changed Files",
        "List only what git marks as changed in this folder, and the folders with changes inside; again to show everything.", ["Ctrl+Shift+G"];
    GitChanges, "git_changes", Inspector, "Show Git Changes",
        "Stage, discard and commit this repository's changes, in the inspector.", [];
    GitSearch, "search_git_history", Inspector, "Search Git History",
        concat!("The commits whose message, author or hash has the words typed; author:, path:, since: and until: narrow them further. ", command_key!(), "F does it too in an open history."), [];
    Properties, "properties", Inspector, "Properties",
        "Details, sizes and permissions of the selection.", ["Alt+Enter"];
    Copy, "copy", Files, "Copy",
        "Copy the selection to the clipboard.", ["Ctrl+C", "Ctrl+Insert"];
    Cut, "cut", Files, "Cut",
        "Cut the selection to move it on paste.", ["Ctrl+X"];
    Paste, "paste", Files, "Paste",
        "Paste files here (or into the single selected folder).", ["Ctrl+V", "Shift+Insert"];
    PasteEarlier, "paste_earlier", Files, "Paste from Earlier…",
        "Paste one of the last nine sets copied or cut this session; the clipboard keeps only the latest.", ["Ctrl+Shift+V"];
    CopyTo, "copy_to", Files, "Copy To…",
        "Copy the selection into a folder picked as in Go To, the folders copied and moved to last first.", ["Shift+F5"];
    MoveTo, "move_to", Files, "Move To…",
        "Move the selection into a folder picked as in Go To, the folders copied and moved to last first.", ["Shift+F6"];
    CopyPath, "copy_path", Files, "Copy Path for a Shell",
        "Copy as path: full paths, in quotes where a shell needs them; the folder if nothing is selected.", ["Ctrl+Shift+C"];
    CopyPathRaw, "copy_path_raw", Files, "Copy Path",
        "Copy as path: full paths as they are, never in quotes.", [];
    CopyName, "copy_name", Files, "Copy Name",
        "Copy just the file names.", [];
    CopyPathRelative, "copy_path_relative", Files, "Copy Relative Path",
        "Copy paths written from the top of the project.", [];
    CopyPathLine, "copy_path_line", Files, "Copy Path with Line",
        "Copy path:line for the line a search showed in this file.", [];
    CopyCodeBlocks, "copy_code_blocks", Files, "Copy as Code Blocks",
        "Copy the selected files' text as Markdown code blocks under their paths; a folder gives the files git keeps.", [];
    CopyWebLink, "copy_web_link", Files, "Copy Web Link",
        "Copy a link to the selection on GitHub, GitLab or Codeberg at this commit, with the line a search showed.", [];
    OpenWebLink, "open_web_link", Files, "Open Web Link",
        "Open the selection on GitHub, GitLab or Codeberg in your browser, at this commit and the line a search showed.", [];
    Email, "email", Files, "Email",
        "Attach the selected files to a new email in your mail app.", [];
    PinToTop, "pin_to_top", Files, "Pin to Top",
        "Keep the selection first in its folder, whatever the sort; again to unpin.", [];
    ToggleSharePlace, "toggle_share_place", Files, "Toggle Share Without Place",
        "Send and attach photos without where they were taken and the camera's details.", [];
    SendToPhone, "send_to_phone", Files, "Send to Phone…",
        "Share the selection on this network for five minutes, through a code the phone's camera reads; folders go as zips.", [];
    Print, "print", Files, "Print…",
        "Print the selected files on one of your printers.", [];
    RotateLeft, "rotate_left", Files, "Rotate Left",
        concat!("Turn the selected pictures a quarter to the left, in place; the originals go to ", the_bin!(), "."), [];
    RotateRight, "rotate_right", Files, "Rotate Right",
        concat!("Turn the selected pictures a quarter to the right, in place; the originals go to ", the_bin!(), "."), [];
    ResizeHalf, "resize_half", Files, "Resize to Half",
        "Save a copy of each selected picture at half its size, beside it.", [];
    ResizeQuarter, "resize_quarter", Files, "Resize to a Quarter",
        "Save a copy of each selected picture at a quarter of its size, beside it.", [];
    ResizeFit, "resize_fit", Files, "Resize to Fit 1920 px",
        "Save a copy of each selected picture no larger than 1920 pixels on its longer side, beside it.", [];
    ResizeCustom, "resize_custom", Files, "Resize To…",
        "Save a copy of each selected picture at a size you type: its longer side, width × height, or a percentage.", [];
    CropPicture, "crop_picture", Files, "Crop…",
        "Drag over the part of the picture to keep in the inspector, then press Enter to save it as a copy.", [];
    SetWallpaper, "set_wallpaper", Files, "Set as Wallpaper",
        "Make the selected picture the desktop's wallpaper.", [];
    CompareFiles, "compare_files", Files, "Compare Files",
        "Show how the two selected files differ, in the inspector.", [];
    GitIgnore, "git_ignore", Files, "Add to .gitignore",
        "Ignore the selected files or folders in this repository's .gitignore.", [];
    GitIgnoreExt, "git_ignore_ext", Files, "Ignore Files Like This",
        "Ignore every file with the selected file's extension in this repository's .gitignore.", [];
    AddToShelf, "add_to_shelf", Files, "Add to Shelf",
        "Gather the selection on the shelf, to move or copy it with things from other folders.", ["Alt+S"];
    ShelfMoveHere, "shelf_move_here", Files, "Move Shelf Here",
        "Move everything on the shelf into this folder.", [];
    ShelfCopyHere, "shelf_copy_here", Files, "Copy Shelf Here",
        "Copy everything on the shelf into this folder, keeping the shelf.", [];
    ClearShelf, "clear_shelf", Files, "Clear Shelf",
        "Take everything off the shelf; the files stay where they are.", [];
    Trash, "trash", Files, concat!("Move to ", bin!()),
        concat!("Move the selection to ", the_bin!(), "."), ["Delete"];
    DeletePermanent, "delete_permanent", Files, "Delete Permanently…",
        concat!("Delete the selection without using ", the_bin!(), " (asks first)."), ["Shift+Delete"];
    EditTags, "edit_tags", Files, "Edit Music Tags…",
        "Title, artist, album, track, year, genre and cover of the selected sound files; a picture selected with them can be their cover.", [];
    BatchRename, "batch_rename", Files, "Batch Rename…",
        "Rename the selected items together, numbered or found and replaced, seeing every new name first.", [];
    Rename, "rename", Files, "Rename",
        "Rename in place; with several items selected, edit all names at once.", ["F2"];
    NewFolder, "new_folder", Files, "New Folder",
        "Create a folder here and start naming it.", ["Ctrl+Shift+N"];
    NewFile, "new_file", Files, "New File",
        "Create an empty file here and start naming it.", ["Ctrl+Alt+N"];
    CreateLink, "create_link", Files, "Create Link",
        "Create symbolic links to the selection.", [];
    Duplicate, "duplicate", Files, "Duplicate",
        "Make copies of the selection in the same folder.", ["Ctrl+Shift+D"];
    OpenWith, "open_with", Files, "Open With…",
        "Pick an application to open the selection with.", [];
    RunAsAdministrator, "run_as_administrator", Files, "Run as Administrator",
        "Start the selected program with an administrator's rights, after Windows has asked.", [];
    OpenInEditor, "open_in_editor", Files, "Open in Editor",
        "Open the selected files in your code editor (chosen in Options).", ["F4"];
    ShowInSystem, "show_in_system", Files, "Show in Explorer",
        "Show the selection, or this folder, in the file manager that came with Windows.", [];
    SystemProperties, "system_properties", Files, "Properties of Windows",
        "What Windows shows for the selection, or this folder, with who may do what under Security.", [];
    WhatsUsing, "whats_using", Files, "What's Using This…",
        "List the programs that have the selection open or work inside it, and stop your own.", [];
    FindDuplicates, "find_duplicates", Files, "Find Duplicates…",
        concat!("Find files with the same contents under this folder, whatever their names, and put the extra copies in ", the_bin!(), "."), [];
    TidyFolder, "tidy_folder", Files, "Tidy Folder…",
        "Sort this folder's loose files into folders by kind, or its photos into a folder a month by when they were taken, seeing every move first.", [];
    Transfers, "transfers", Files, "Show Jobs",
        "Everything under way, transfers (copies and moves) and the rest: pause one, start a waiting one now, or drag them into another order.", ["Ctrl+Shift+J"];
    SpaceUsed, "space_used", Files, "Show Space Used",
        "This folder's contents biggest first, each with its share, to find what fills the disk.", [];
    FreeUpSpace, "free_up_space", Files, "Free Up Space…",
        concat!("What could go to make room on this folder's disk: build output, download caches, thumbnails, ", the_bin!(), "."), [];
    PreviousVersions, "previous_versions", Files, "Previous Versions…",
        "Earlier copies of the file kept in the disk's snapshots, to look at and restore.", [];
    CleanBuilds, "clean_build_folders", Files, "Clean Build Folders…",
        concat!("Find build output and installed packages under this folder and put the ones you pick in ", the_bin!(), "."), [];
    CleanBuildsHome, "clean_build_folders_home", Files, "Clean Build Folders in Home…",
        "Find build output and installed packages in every project under your home folder.", [];
    ContextMenu, "context_menu", Files, "Context Menu",
        "Open the action menu at the file cursor.", ["Shift+F10", "Menu"];
    RestoreTrash, "restore_trash", Files, concat!("Restore from ", bin!()),
        "Put what was deleted back where it came from.", [];
    Undo, "undo", Files, "Undo",
        "Reverse the last rename, move, copy, creation or deletion.", ["Ctrl+Z"];
    Redo, "redo", Files, "Redo",
        "Do again what Undo took back.", ["Ctrl+Shift+Z", "Ctrl+Y"];
    UndoHistory, "undo_history", Files, "Undo History…",
        "The changes Undo can take back, newest first; take back several at once.", ["Ctrl+Alt+Z"];
    EmptyTrash, "empty_trash", Files, concat!("Empty ", bin!(), "…"),
        concat!("Permanently remove everything in ", the_bin!(), " (asks first)."), [];
    ExtractHere, "extract_here", Files, "Extract Here",
        "Unpack the selected archives (or what is selected inside one) beside them.", [];
    CompressZip, "compress_zip", Files, "Compress to Zip",
        "Pack the selection into a .zip archive.", [];
    CompressTarGz, "compress_tar_gz", Files, "Compress to Tar.gz",
        "Pack the selection into a .tar.gz archive.", [];
    CompressTarXz, "compress_tar_xz", Files, "Compress to Tar.xz",
        "Pack the selection into a .tar.xz archive.", [];
    Compress7z, "compress_7z", Files, "Compress to 7z",
        "Pack the selection into a .7z archive.", [];
    CompressLocked, "compress_locked", Files, "Compress with Password…",
        "Pack the selection into a .zip (AES-256) or a .7z that opens only with the password you type; a 7z hides the names too.", [];
    ConvertJpg, "convert_jpg", Files, "Convert to JPG",
        "Save a JPG copy of each selected picture beside it, upright and on white where it was see-through.", [];
    ConvertPng, "convert_png", Files, "Convert to PNG",
        "Save a PNG copy of each selected picture beside it.", [];
    ConvertWebp, "convert_webp", Files, "Convert to WebP",
        "Save a WebP copy of each selected picture beside it.", [];
    ConvertPdf, "convert_pdf", Files, "Convert Pictures to PDF…",
        "Put the selected pictures into one PDF, a page each, upright and fitted to A4.", [];
    ConvertMp3, "convert_mp3", Files, "Convert to MP3",
        "Save an MP3 copy of each selected sound file beside it, with its tags and cover.", [];
    ConvertOpus, "convert_opus", Files, "Convert to Opus",
        "Save an Opus copy of each selected sound file beside it.", [];
    ConvertFlac, "convert_flac", Files, "Convert to FLAC",
        "Save a lossless FLAC copy of each selected sound file beside it.", [];
    ConvertMp4, "convert_mp4", Files, "Convert to MP4",
        "Save an MP4 (H.264) copy of each selected video beside it, one that plays almost anywhere.", [];
    ConvertWebm, "convert_webm", Files, "Convert to WebM",
        "Save a WebM (VP9) copy of each selected video beside it.", [];
    ConvertSoundMp3, "convert_sound_mp3", Files, "Save Sound as MP3",
        "Save the sound of each selected video as an MP3 beside it.", [];
    MergePdfs, "merge_pdfs", Files, "Merge PDFs…",
        "Join the selected PDFs into one, in the order they are listed.", [];
    SplitPdf, "split_pdf", Files, "Split PDF into Pages",
        "Save every page of the selected PDF as a PDF of its own, in a folder beside it.", [];
    SelectAll, "select_all", Selection, "Select All",
        "Select every item without scrolling.", ["Ctrl+A"];
    SelectNone, "select_none", Selection, "Select None",
        "Clear the selection.", ["Ctrl+Shift+A"];
    InvertSelection, "invert_selection", Selection, "Invert Selection",
        "Select what isn't selected and vice versa.", [];
    ToggleSelection, "toggle_selection", Selection, "Toggle Selection",
        "Select or unselect the item under the cursor.", ["Ctrl+Space"];
    SelectMatching, "select_matching", Selection, "Select Matching…",
        "Add what is shown whose name matches a pattern to the selection, ignoring case: *.jpg, IMG_*, *.{png,jpg}, or src/*.rs in a flattened folder.", [];
    SaveLayout, "save_layout", Layouts, "Save Layout As…",
        "Save panels, tabs and window size under a name.", [];
    LoadLayout, "load_layout", Layouts, "Load Layout…",
        "Switch to a saved layout.", [];
    DeleteLayout, "delete_layout", Layouts, "Delete Layout…",
        "Remove a saved layout.", [];
    Palette, "palette", General, "Command Palette",
        "Search every command and assign hotkeys.", ["Ctrl+Shift+P"];
    Options, "options", General, "Options",
        "Change appearance, behavior, defaults and keyboard shortcuts.", ["Ctrl+Comma"];
    WhatsUsingPort, "whats_using_port", General, "What's Using a Port…",
        "List the network ports programs listen on, whose they are, and stop your own.", [];
    CheckUpdates, "check_updates", General, "Check for Updates",
        "Ask GitHub whether a newer Maia is out, and update from Options.", [];
    UpdateMaia, "update_maia", General, "Update Maia",
        "Get the newest Maia, compare it with its checksum and put it in place. Options shows how far it is.", [];
    ChooseTheme, "choose_theme", General, "Choose Theme",
        "See every colour theme side by side, with its code colours, and pick one.", [];
    MainMenu, "main_menu", General, "Main Menu",
        "Open the main menu.", ["F10"];
    QuickMenu, "quick_menu", General, "Quick Menu",
        "Your starred commands in a small menu.", [];
    NewWindow, "new_window", General, "New Window",
        "Open another window.", [];
    Hints, "click_by_letters", General, "Click by Letters",
        "Tag every control with letters; type a tag to click it, a capital last letter to right-click.", ["Ctrl+J"];
    Quit, "quit", General, "Quit",
        "Close this window.", ["Ctrl+Q"];
    FontBigger, "font_bigger", General, "Increase Font Size",
        "Make text larger.", ["Ctrl+Shift+Equals"];
    FontSmaller, "font_smaller", General, "Decrease Font Size",
        "Make text smaller.", ["Ctrl+Shift+Minus"];
    ToggleAnimations, "toggle_animations", General, "Toggle Animations",
        "Turn all animations on or off.", [];
    ToggleSmooth, "toggle_smooth_animations", General, "Toggle Smooth Animations",
        "Have menus, dialogs, panels and lists glide, or change at once.", [];
    OpenConfig, "open_config", General, "Open Config",
        "Open the settings file in your editor.", [];
    RevealConfig, "reveal_config", General, "Reveal Config Folder",
        "Open the folder that holds Maia's settings.", [];
    ResetConfig, "reset_config", General, "Reset Settings…",
        "Restore all options and hotkeys to defaults (asks first).", [];
    Install, "install", General, "Install Maia",
        "Add Maia to your app launcher and ~/.local/bin.", [];
    SetDefault, "set_default_fm", General, "Set as Default File Manager",
        "Make Maia open folders for other apps.", [];
    Uninstall, "uninstall", General, "Uninstall Maia…",
        "Remove the launcher entry and installed binary.", [];
    Welcome, "welcome_tour", General, "Welcome Tour",
        "The pages shown on the first start: what Maia does, and a few choices to make it yours.", [];
    WhatsNew, "whats_new", General, "What's New in Maia",
        "What this version added, with the main changes shown at work.", [];
    About, "about", General, "About Maia",
        "Version and credits.", [];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Keymap;
    use std::collections::{BTreeMap, HashSet};

    #[test]
    fn ids_are_unique_and_lead_back() {
        let ids: HashSet<&str> = Command::ALL
            .iter()
            .map(|command| command.info().id)
            .collect();
        assert_eq!(ids.len(), Command::ALL.len());
        for &command in Command::ALL {
            assert_eq!(Command::from_id(command.info().id), Some(command));
        }
        assert_eq!(Command::from_id("make_coffee"), None);
    }

    #[test]
    fn no_two_have_the_same_key() {
        let keys = Keymap::new(&BTreeMap::new());
        for &command in Command::ALL {
            let bindings = keys.bindings(command);
            assert_eq!(bindings.len(), command.info().keys.len(), "{command:?}");
            for binding in bindings {
                assert_eq!(keys.owner(binding, command), None, "{command:?}");
            }
        }
    }

    #[test]
    fn every_grouping_and_order_has_a_command() {
        let groups = Command::ALL
            .iter()
            .filter(|command| command.group().is_some())
            .count();
        assert_eq!(groups, GROUPINGS.len());
        assert!(GROUPINGS.iter().all(|command| command.group().is_some()));
        for command in Command::ALL
            .iter()
            .filter(|c| c.info().category == Category::Sort)
        {
            assert!(command.sort().is_some() || *command == Command::ToggleFoldersFirst);
        }
    }
}
