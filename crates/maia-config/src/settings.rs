//! The settings: what Options changes, and what is written in `config.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use maia_fs::mounts::DriveKind;
use serde::{Deserialize, Serialize};

use crate::before::Before;
use crate::read;
use crate::shared::{Known, Shared};

/// How the file is written. Version 2 left the date pattern empty for "as dates are read best".
const VERSION: u32 = 2;

/// What the window lies on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowGround {
    /// The colour of the theme.
    #[default]
    Solid,
    /// Mica of Windows 11: a little of the wallpaper's colour.
    Mica,
    /// The same, with more of it.
    MicaAlt,
    /// Acrylic of Windows 11: what is behind, blurred.
    Acrylic,
    /// What is behind, blurred by the desktop. On Linux.
    Blur,
}

/// How much of the theme's colour is over a ground that lets something through. More is needed
/// where that can be anything.
const WINDOW_COLOUR: f32 = if maia_base::can::BLUR { 0.85 } else { 0.6 };

/// How long recent files are remembered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecentsStore {
    /// Always.
    #[default]
    Persistent,
    /// Until Maia quits.
    Session,
    /// Not at all.
    Off,
}

/// Where thumbnails are made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThumbMode {
    /// Everywhere but on a network.
    #[default]
    LocalDisks,
    /// Everywhere.
    #[serde(alias = "Always")]
    AllDrives,
    /// Nowhere.
    Never,
}

/// How files that git ignores are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IgnoredFiles {
    /// Faded.
    #[default]
    Dim,
    /// Not at all.
    Hide,
    /// Like the others.
    Show,
}

/// What a letter typed over the list does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CharKeyAction {
    /// The command it is bound to, else it starts the filter.
    #[default]
    TriggerHotkey,
    /// It starts the filter, whatever it is bound to.
    Filter,
    /// It goes to the next name that begins with it.
    Jump,
}

/// What a click with the wheel opens a folder in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MiddleClick {
    /// A panel beside this one.
    #[default]
    OpenInSplit,
    /// A tab.
    OpenInNewTab,
}

/// Where the inspector is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InspectorLayout {
    /// Wherever there is more room.
    #[default]
    Auto,
    /// Beside the list.
    Right,
    /// Under it.
    Bottom,
}

/// Which previews are shown as they are written instead of rendered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceViews {
    /// Markdown.
    pub markdown: bool,
    /// JSON, TOML and other data.
    pub data: bool,
    /// Tables.
    pub table: bool,
}

/// What a first window shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Startup {
    /// What the last one did.
    #[default]
    LastSession,
    /// The home folder.
    Home,
    /// The drives.
    Computer,
    /// A folder.
    Custom(PathBuf),
    /// A saved layout.
    Layout(String),
}

/// What a new tab shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NewTabShows {
    /// The folder of the tab it was opened from.
    #[default]
    Current,
    /// The home folder.
    Home,
    /// The drives.
    Computer,
    /// A folder.
    Custom(PathBuf),
}

/// A command of the person's own for the menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomAction {
    /// What the menu says.
    pub name: String,
    /// What is run. `%f` is the first path, `%F` all of them, `%d` the folder, `%n` the names.
    pub command: String,
    /// Extensions it is offered for, with commas between them; none for any.
    pub extensions: String,
    /// Whether it is offered for files.
    pub files: bool,
    /// Whether it is offered for folders.
    pub folders: bool,
    /// Whether it is offered for the folder shown, with nothing selected.
    pub background: bool,
    /// Whether it runs in a terminal.
    pub terminal: bool,
    /// Whether Maia asks first.
    pub confirm: bool,
}

impl Default for CustomAction {
    fn default() -> Self {
        Self {
            name: String::new(),
            command: String::new(),
            extensions: String::new(),
            files: true,
            folders: true,
            background: false,
            terminal: false,
            confirm: false,
        }
    }
}

/// Everything Options changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    version: u32,
    /// The theme by its name; one that is not known is the usual one.
    pub theme: String,
    /// Light or dark as the desktop is, with the theme's counterpart when it has one.
    pub follow_system_theme: bool,
    /// Code in the theme's own colours instead of the same for all.
    pub syntax_theme: bool,
    /// What the window lies on.
    pub window_ground: WindowGround,
    /// How much of the theme's colour is over that, from 0 to 1.
    pub window_colour: f32,
    /// Rounded corners on buttons, rows and cards.
    pub round_corners: bool,
    /// Buttons with a ground of their own when nothing points at them.
    pub rect_buttons: bool,
    /// The font of the interface; empty for the one Maia comes with.
    pub font_family: String,
    /// Its size.
    pub font_size: f32,
    /// The size of text in previews.
    pub inspector_font_size: f32,
    /// How far lines are apart in previews, as a multiple of what the font asks for.
    pub preview_line_spacing: f32,
    /// Megabytes of thumbnails kept in memory at most.
    pub asset_cache_mb: u32,
    /// Room between things, as a multiple of the usual.
    pub spacing: f32,
    /// Whether anything moves.
    pub animations: bool,
    /// Whether what opens, closes and changes place glides, where anything moves.
    pub smooth_animations: bool,
    /// The same for the window in the manner of Windows 11 or of macOS, whose own programs all do it.
    pub style_animations: bool,
    /// Whether pointing at something says what it is.
    pub tooltips: bool,
    /// Every other row on a ground of its own.
    pub alt_rows: bool,
    /// How strong a panel without the keyboard is drawn.
    pub inactive_opacity: f32,
    /// The path as a row of folders to click.
    pub breadcrumbs: bool,
    /// Long paths shortened in the middle.
    pub compact_paths: bool,
    /// Extensions in names.
    pub show_ext: bool,
    /// Files whose names begin with a dot.
    pub show_hidden: bool,
    /// Backups, sockets and devices.
    pub show_system: bool,
    /// Folders before files.
    pub folders_first: bool,
    /// A dot at files used lately.
    pub highlight_recents: bool,
    /// Files used lately before the others.
    pub recents_on_top: bool,
    /// How long recent files are remembered.
    pub recents_store: RecentsStore,
    /// Photos sent and attached without where they were taken and with what camera.
    pub share_without_place: bool,
    /// A folder's README below its files.
    pub show_readme: bool,
    /// The height it was dragged to; 0 for its own.
    pub readme_height: f32,
    /// Whether folders are added up at all.
    pub folder_sizes: bool,
    /// On quick disks.
    pub sizes_ssd: bool,
    /// On turning ones.
    pub sizes_hdd: bool,
    /// On a network.
    pub sizes_network: bool,
    /// Boxes to select items by.
    pub selection_boxes: bool,
    /// Icons of the desktop's theme, or of the system, instead of Maia's.
    pub system_icons: bool,
    /// The fonts of the system where no other is named.
    pub system_fonts: bool,
    /// The signs on buttons that the system's own programs have.
    pub system_signs: bool,
    /// The parts in the manner of Windows 11. It is turned by [`Settings::set_windows_style`].
    pub windows_style: bool,
    /// The window in the manner of macOS. What it wears then is in the settings below, and those for
    /// every other look stay as they are, so turning it off needs nothing to go back to.
    pub mac_style: bool,
    /// The theme in that manner. Empty for the pair that goes with it.
    pub mac_theme: String,
    /// Light or dark as the desktop is, in that manner.
    pub mac_follow_system_theme: bool,
    /// Every other row on a ground of its own, in that manner.
    pub mac_alt_rows: bool,
    /// Boxes to select items by, in that manner.
    pub mac_selection_boxes: bool,
    /// Folders before files, in that manner. Finder has them among the files.
    pub mac_folders_first: bool,
    /// Whether folders are added up, in that manner. Finder does not say how large they are.
    pub mac_folder_sizes: bool,
    /// Files, folders and drives with the icons of macOS, in that manner.
    pub mac_icons: bool,
    /// The fonts of macOS, in that manner.
    pub mac_fonts: bool,
    /// The signs on buttons that programs of macOS have, in that manner.
    pub mac_signs: bool,
    /// The bar with what can be done to files, in the manner of Windows 11.
    pub command_bar: bool,
    /// What was chosen before that manner was, to go back to.
    pub before_windows: Option<Before>,
    /// Options and the palette without the line that explains each.
    pub compact_lists: bool,
    /// The font of code; empty for the one Maia comes with.
    pub inspector_font: String,
    /// Where thumbnails are made.
    pub thumbnails: ThumbMode,
    /// Whether they fill their square instead of fitting in it.
    pub thumb_fill: bool,
    /// A button beside the menu of a panel that opens a second one and closes it again.
    pub split_button: bool,
    /// Whether copies are read back and compared.
    pub check_copies: bool,
    /// Whether lists scroll past their end.
    pub scroll_beyond: bool,
    /// A `strftime` pattern for dates; empty says them as they are read best.
    pub date_format: String,
    /// Whether pressing the button acts, not letting go of it.
    pub act_on_press: bool,
    /// Whether one click opens.
    pub single_click: bool,
    /// Whether that is for folders only.
    pub single_click_folders_only: bool,
    /// Whether folders open in a tab.
    pub open_folders_new_tab: bool,
    /// Whether another start opens a tab in the window that is there.
    pub single_instance: bool,
    /// Whether files are searched by what they are about, with a model on this computer. Nothing
    /// is started or stored while it is off.
    pub semantic_search: bool,
    /// The folders it reads, with commas between them.
    pub semantic_folders: String,
    /// Whether it reads pictures.
    pub semantic_pictures: bool,
    /// Whether a double click beside the items goes up.
    pub dblclick_bg_parent: bool,
    /// Whether pictures open in Maia.
    pub picture_viewer: bool,
    /// Whether the wheel turns the other way.
    pub reverse_scroll: bool,
    /// What a letter typed over the list does.
    pub char_key_action: CharKeyAction,
    /// What a click with the wheel opens a folder in.
    pub middle_click: MiddleClick,
    /// Where the inspector is.
    pub inspector_layout: InspectorLayout,
    /// Which previews are shown as written.
    pub source_views: SourceViews,
    /// Changes with the old beside the new instead of above it.
    pub diff_side: bool,
    /// What a first window shows.
    pub startup: Startup,
    /// What a new tab shows.
    pub new_tab: NewTabShows,
    /// Whether the pictures of authors are fetched from GitHub. It is never asked otherwise.
    pub github_pictures: bool,
    /// Whether GitHub is asked once a day if there is a newer Maia. Nothing is installed by that.
    pub check_updates: bool,
    /// The editor files open in at a line; empty for the one found.
    pub editor: String,
    /// How files that git ignores are listed.
    pub git_ignored: IgnoredFiles,
    /// Days something stays in the trash; 0 for always.
    pub trash_days: u32,
    /// Whether everything below a folder includes other disks.
    pub cross_filesystems: bool,
    /// Keys chosen for commands, by the command's id.
    #[serde(deserialize_with = "read::each_named")]
    pub hotkeys: BTreeMap<String, Vec<String>>,
    /// The person's own commands.
    #[serde(deserialize_with = "read::each")]
    pub custom_actions: Vec<CustomAction>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            theme: String::new(),
            follow_system_theme: true,
            syntax_theme: true,
            window_ground: WindowGround::Solid,
            window_colour: WINDOW_COLOUR,
            round_corners: true,
            rect_buttons: false,
            font_family: String::new(),
            font_size: 12.0,
            inspector_font_size: 12.5,
            preview_line_spacing: 1.25,
            asset_cache_mb: 256,
            spacing: 1.0,
            animations: true,
            smooth_animations: false,
            style_animations: true,
            tooltips: true,
            alt_rows: false,
            inactive_opacity: 0.85,
            breadcrumbs: true,
            compact_paths: true,
            show_ext: true,
            show_hidden: false,
            show_system: false,
            folders_first: true,
            highlight_recents: true,
            recents_on_top: false,
            recents_store: RecentsStore::Persistent,
            share_without_place: false,
            show_readme: true,
            split_button: false,
            readme_height: 0.0,
            folder_sizes: true,
            sizes_ssd: true,
            sizes_hdd: false,
            sizes_network: false,
            selection_boxes: true,
            system_icons: false,
            system_fonts: false,
            system_signs: false,
            windows_style: false,
            mac_style: false,
            mac_theme: String::new(),
            mac_follow_system_theme: true,
            mac_alt_rows: true,
            mac_selection_boxes: false,
            mac_folders_first: false,
            mac_folder_sizes: false,
            mac_icons: true,
            mac_fonts: true,
            mac_signs: true,
            command_bar: true,
            before_windows: None,
            compact_lists: false,
            inspector_font: String::new(),
            thumbnails: ThumbMode::LocalDisks,
            thumb_fill: false,
            check_copies: false,
            scroll_beyond: false,
            date_format: String::new(),
            act_on_press: true,
            single_click: false,
            single_click_folders_only: false,
            open_folders_new_tab: false,
            single_instance: true,
            semantic_search: false,
            semantic_folders: "~/Documents".into(),
            semantic_pictures: true,
            dblclick_bg_parent: false,
            picture_viewer: false,
            reverse_scroll: false,
            char_key_action: CharKeyAction::TriggerHotkey,
            middle_click: MiddleClick::OpenInSplit,
            inspector_layout: InspectorLayout::Auto,
            source_views: SourceViews::default(),
            diff_side: false,
            startup: Startup::LastSession,
            new_tab: NewTabShows::Current,
            github_pictures: false,
            check_updates: true,
            editor: String::new(),
            git_ignored: IgnoredFiles::Dim,
            trash_days: 0,
            cross_filesystems: false,
            hotkeys: BTreeMap::new(),
            custom_actions: vec![CustomAction {
                name: "Make executable".into(),
                command: "chmod +x %F".into(),
                extensions: "sh,py,AppImage,run".into(),
                folders: false,
                ..CustomAction::default()
            }],
        }
    }
}

impl Shared for Settings {
    const FILE: &str = Self::FILE;

    fn fresh() -> Self {
        Self::default()
    }

    fn sound(self) -> Self {
        self.brought_up_to_date()
    }

    fn of_both(self, base: &Self, mine: &Self, theirs: &Self) -> Self {
        self.with_choices_of(base, mine, theirs)
    }

    /// Without a folder that is no text, which JSON cannot hold. It would keep every other setting
    /// from being written.
    fn writable(mut self) -> Self {
        if matches!(&self.new_tab, NewTabShows::Custom(path) if path.to_str().is_none()) {
            self.new_tab = NewTabShows::default();
        }
        if matches!(&self.startup, Startup::Custom(path) if path.to_str().is_none()) {
            self.startup = Startup::default();
        }
        self
    }
}

impl Settings {
    /// The file they are written to, below the folder Maia has for such things.
    pub const FILE: &str = "config.json";

    /// Reads them from the disk.
    pub fn load(folder: &Path) -> Self {
        Known::load(folder).value
    }

    fn brought_up_to_date(mut self) -> Self {
        // Before version 2 the usual pattern was written out as if it had been chosen.
        if self.version < 2 && self.date_format == "%x %H:%M" {
            self.date_format.clear();
        }
        self.version = self.version.max(VERSION);
        // Numbers typed into the file by hand can be anything.
        let keep = |value: f32, least: f32, most: f32, usual: f32| {
            if value.is_finite() {
                value.clamp(least, most)
            } else {
                usual
            }
        };
        self.font_size = keep(self.font_size, 8.0, 28.0, 12.0);
        self.inspector_font_size = keep(self.inspector_font_size, 7.0, 32.0, 12.5);
        self.preview_line_spacing = keep(self.preview_line_spacing, 1.0, 2.5, 1.25);
        self.spacing = keep(self.spacing, 0.5, 2.0, 1.0);
        self.inactive_opacity = keep(self.inactive_opacity, 0.3, 1.0, 0.85);
        self.window_colour = keep(self.window_colour, 0.4, 1.0, WINDOW_COLOUR);
        self.readme_height = keep(self.readme_height, 0.0, 10_000.0, 0.0);
        self.asset_cache_mb = self.asset_cache_mb.clamp(16, 4_096);
        self
    }

    /// Whether recent files are remembered at all.
    pub fn tracks_recents(&self) -> bool {
        self.recents_store != RecentsStore::Off
    }

    /// Whether folders are added up on such a drive.
    pub fn sizes_on(&self, drive: DriveKind) -> bool {
        self.folder_sizes
            && match drive {
                DriveKind::Ssd => self.sizes_ssd,
                DriveKind::Hdd => self.sizes_hdd,
                DriveKind::Network => self.sizes_network,
            }
    }

    /// Whether thumbnails are made on such a drive.
    pub fn thumbnails_on(&self, drive: DriveKind) -> bool {
        match self.thumbnails {
            ThumbMode::Never => false,
            ThumbMode::AllDrives => true,
            ThumbMode::LocalDisks => drive != DriveKind::Network,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_an_earlier_version_reads_as_it_was_meant() {
        let old = r#"{"version":1,"theme":"Nord","date_format":"%x %H:%M","thumbnails":"Always",
            "startup":{"Layout":"work"},"new_tab":"Computer","font_size":900,
            "custom_actions":[{"name":"a"},7]}"#;
        let read = serde_json::from_str::<Settings>(old)
            .unwrap()
            .brought_up_to_date();
        assert_eq!(
            (read.version, read.theme.as_str(), read.date_format.as_str()),
            (2, "Nord", "")
        );
        assert_eq!(read.startup, Startup::Layout("work".into()));
        assert_eq!(
            (read.thumbnails, read.font_size),
            (ThumbMode::AllDrives, 28.0)
        );
        assert_eq!(read.custom_actions.len(), 1);
        let chosen = r#"{"version":2,"date_format":"%x %H:%M"}"#;
        let read = serde_json::from_str::<Settings>(chosen)
            .unwrap()
            .brought_up_to_date();
        assert_eq!(read.date_format, "%x %H:%M");
    }

    #[test]
    fn slow_drives_are_left_alone_unless_asked() {
        let mut settings = Settings::default();
        assert!(settings.sizes_on(DriveKind::Ssd) && !settings.sizes_on(DriveKind::Network));
        assert!(
            settings.thumbnails_on(DriveKind::Hdd) && !settings.thumbnails_on(DriveKind::Network)
        );
        settings.folder_sizes = false;
        assert!(!settings.sizes_on(DriveKind::Ssd));
    }
}
