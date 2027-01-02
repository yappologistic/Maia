//! Every option: what it is called, where it stands and how it is read and written.

use maia_base::{can, the_bin};
use maia_config::settings::{
    CharKeyAction, IgnoredFiles, InspectorLayout, MiddleClick, RecentsStore, Settings, ThumbMode,
    WindowGround,
};
use maia_desktop::join;
use maia_ui::Style;
use maia_ui::icons;
use rune::Icon;

use crate::manner;
use crate::size;

/// A part of Options.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    /// How the window looks.
    #[default]
    Look,
    /// What lists show and how files are treated.
    Files,
    /// Clicks, the wheel and letters.
    Hands,
    /// The inspector.
    Preview,
    /// Finding.
    Search,
    /// Git and GitHub.
    Git,
    /// Starting, the desktop, updates.
    System,
    /// The keys of every command.
    Keys,
}

impl Part {
    /// All of them, from the top.
    pub const ALL: [Self; 8] = [
        Self::Look,
        Self::Files,
        Self::Hands,
        Self::Preview,
        Self::Search,
        Self::Git,
        Self::System,
        Self::Keys,
    ];

    /// What it is called.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Look => "Appearance",
            Self::Files => "Files & folders",
            Self::Hands => "Mouse & typing",
            Self::Preview => "Preview",
            Self::Search => "Search",
            Self::Git => "Git",
            Self::System => "System",
            Self::Keys => "Keys",
        }
    }

    /// Its sign.
    pub fn icon(self) -> &'static Icon {
        match self {
            Self::Look => &icons::PALETTE,
            Self::Files => &icons::FOLDER,
            Self::Hands => &icons::MOUSE_POINTER_CLICK,
            Self::Preview => &icons::EYE,
            Self::Search => &icons::SEARCH,
            Self::Git => &icons::GIT_BRANCH,
            Self::System => &icons::MONITOR,
            Self::Keys => &icons::KEYBOARD,
        }
    }
}

/// How an option is set.
pub enum Deed {
    /// On or off.
    Switch(fn(&Settings) -> bool, fn(&mut Settings, bool)),
    /// One of a few.
    Choice(
        &'static [&'static str],
        fn(&Settings) -> usize,
        fn(&mut Settings, usize),
    ),
    /// A number between two others.
    Number(&'static Number),
    /// Something typed. The words stand in the empty field.
    Text(
        &'static str,
        fn(&Settings) -> &str,
        fn(&mut Settings, String),
    ),
    /// Something with a control of its own.
    Own(Own),
}

/// An option that is a number.
pub struct Number {
    /// The least and the most.
    pub ends: [f32; 2],
    /// From one value to the next.
    pub step: f32,
    /// What it is now.
    pub get: fn(&Settings) -> f32,
    /// Sets it.
    pub set: fn(&mut Settings, f32),
    /// It in words.
    pub says: fn(f32) -> String,
    /// Whether it is set only once the knob is let go, since it moves the knob itself.
    pub late: bool,
}

/// Options that are more than a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    /// The theme.
    Theme,
    /// What a first window shows.
    Startup,
    /// What a new tab shows.
    NewTab,
    /// The editor, with the one that is found when none is set.
    Editor,
    /// The person's own commands.
    Actions,
    /// Whether folders open in Maia.
    Default,
    /// Whether Maia asks for files.
    Picker,
    /// The tour and what is new.
    Tour,
    /// Updates.
    Update,
    /// Installing and uninstalling.
    Install,
    /// The file of the settings.
    File,
    /// Putting all of them back.
    Reset,
}

/// Where an option is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Here {
    Always,
    Never,
    /// Where the manner of Windows can be had.
    Windows,
    /// Where that of macOS can.
    Mac,
}

/// One option.
pub struct Opt {
    /// Where it stands.
    pub part: Part,
    /// The heading it stands under there.
    pub group: &'static str,
    /// What it is called.
    pub title: &'static str,
    /// What there is to know about it.
    pub about: &'static str,
    /// Words that find it besides those.
    pub also: &'static str,
    /// The option it depends on, when that has to be on.
    pub under: Option<fn(&Settings) -> bool>,
    /// Whether this system can do it.
    here: Here,
    /// How it is set.
    pub deed: Deed,
}

impl Opt {
    /// Whether it does something now.
    pub fn is_live(&self, settings: &Settings) -> bool {
        self.under.is_none_or(|under| under(settings))
    }

    /// The option it depends on: the last before it that depends on none.
    pub fn waits_for(&'static self) -> Option<&'static Self> {
        self.under?;
        let at = ALL.iter().position(|opt| std::ptr::eq(opt, self))?;
        ALL.iter().take(at).rev().find(|opt| opt.under.is_none())
    }

    /// The settings that Maia came with, in the style that `now` has: the manner of macOS has some
    /// of its own that begin otherwise. What turns that manner on and off begins with it off.
    fn usual(&self, now: &Settings) -> Settings {
        let mut usual = Settings::default();
        usual.mac_style = now.mac_style && self.here != Here::Mac;
        usual
    }

    /// Whether it is as Maia came.
    pub fn is_usual(&self, now: &Settings) -> bool {
        let usual = self.usual(now);
        match &self.deed {
            Deed::Switch(get, _) => get(now) == get(&usual),
            Deed::Choice(_, get, _) => get(now) == get(&usual),
            Deed::Number(it) => ((it.get)(now) - (it.get)(&usual)).abs() < it.step / 2.0,
            Deed::Text(_, get, _) => get(now) == get(&usual),
            Deed::Own(Own::Theme) => manner::is_usual(now),
            Deed::Own(Own::Startup) => now.startup == usual.startup,
            Deed::Own(Own::NewTab) => now.new_tab == usual.new_tab,
            Deed::Own(Own::Editor) => now.editor == usual.editor,
            Deed::Own(_) => true,
        }
    }

    /// Puts it back to how it came.
    pub fn put_back(&self, now: &mut Settings) {
        let usual = self.usual(now);
        match &self.deed {
            Deed::Switch(get, set) => set(now, get(&usual)),
            Deed::Choice(_, get, set) => set(now, get(&usual)),
            Deed::Number(it) => (it.set)(now, (it.get)(&usual)),
            Deed::Text(_, get, set) => set(now, get(&usual).to_owned()),
            Deed::Own(Own::Theme) => manner::back_to_the_usual(now),
            Deed::Own(Own::Startup) => now.startup = usual.startup,
            Deed::Own(Own::NewTab) => now.new_tab = usual.new_tab,
            Deed::Own(Own::Editor) => now.editor = usual.editor,
            Deed::Own(_) => {}
        }
    }
}

/// A switch for the setting at a path.
macro_rules! switch {
    ($($at:ident).+) => {
        Deed::Switch(|now| now.$($at).+, |now, on| now.$($at).+ = on)
    };
}

/// A choice among the values of an enum, in the order of the names.
macro_rules! choice {
    ($at:ident, [$($name:literal => $value:expr),+ $(,)?]) => {
        Deed::Choice(
            &[$($name),+],
            |now| [$($value),+].iter().position(|value| *value == now.$at).unwrap_or(0),
            |now, at| if let Some(value) = [$($value),+].get(at) {
                now.$at = *value;
            },
        )
    };
}

/// A field for the text of a setting.
macro_rules! text {
    ($at:ident, $hint:literal) => {
        Deed::Text($hint, |now| &now.$at, |now, typed| now.$at = typed)
    };
}

macro_rules! number {
    ($at:ident, $ends:expr, $step:expr, $says:expr) => {
        number!($at, $ends, $step, $says, false)
    };
    ($at:ident, $ends:expr, $step:expr, $says:expr, $late:expr) => {
        Deed::Number(&Number {
            ends: $ends,
            step: $step,
            get: |now| now.$at,
            set: |now, to| now.$at = to,
            says: $says,
            late: $late,
        })
    };
}

const fn opt(
    part: Part,
    group: &'static str,
    title: &'static str,
    about: &'static str,
    also: &'static str,
    deed: Deed,
) -> Opt {
    Opt {
        part,
        group,
        title,
        about,
        also,
        under: None,
        here: Here::Always,
        deed,
    }
}

/// One that is only listed where the system can do it.
const fn only(can: bool, opt: Opt) -> Opt {
    let here = if can { Here::Always } else { Here::Never };
    Opt { here, ..opt }
}

/// One that is there where the system has a look for Maia to take on.
const fn on_mac(opt: Opt) -> Opt {
    Opt {
        here: Here::Mac,
        ..opt
    }
}

const fn on_windows(opt: Opt) -> Opt {
    Opt {
        here: Here::Windows,
        ..opt
    }
}

const fn below(under: fn(&Settings) -> bool, opt: Opt) -> Opt {
    Opt {
        under: Some(under),
        ..opt
    }
}

fn points(size: f32) -> String {
    format!("{size} pt")
}

fn share(of_one: f32) -> String {
    format!("{:.0} %", of_one * 100.0)
}

/// The sizes of the store of pictures, each twice the one before.
const STORE: [u32; 7] = [32, 64, 128, 256, 512, 1024, 2048];

fn store_at(now: &Settings) -> usize {
    let near = |size: &u32| *size >= now.asset_cache_mb;
    STORE.iter().position(near).unwrap_or(STORE.len() - 1)
}

/// Days after which the trash is emptied.
const DAYS: [u32; 4] = [0, 7, 30, 90];

fn days_at(now: &Settings) -> usize {
    let near = |days: &u32| *days >= now.trash_days;
    DAYS.iter().position(near).unwrap_or(DAYS.len() - 1)
}

/// What the window can lie on here, and what each is called.
const GROUNDS: &[WindowGround] = if can::MATERIALS {
    &[
        WindowGround::Solid,
        WindowGround::Mica,
        WindowGround::MicaAlt,
        WindowGround::Acrylic,
    ]
} else {
    &[WindowGround::Solid, WindowGround::Blur]
};
const GROUND_NAMES: &[&str] = if can::MATERIALS {
    &["Solid", "Mica", "Mica Alt", "Acrylic"]
} else {
    &["Solid", "Blurred"]
};
const GROUND: &str = if can::MATERIALS {
    "Around the lists. Mica and Acrylic need Windows 11 22H2 and a graphics card; elsewhere it stays solid."
} else {
    "Around the lists. Blurred needs a Wayland desktop that can do it; elsewhere it stays solid."
};
/// The least of the theme's colour with which text is still read.
const LEAST: f32 = if can::MATERIALS {
    maia_theme::LEAST_OVER_MATERIAL
} else {
    maia_theme::LEAST_OVER_DESKTOP
};

fn ground_at(now: &Settings) -> usize {
    let set = |ground: &WindowGround| *ground == now.window_ground;
    GROUNDS.iter().position(set).unwrap_or(0)
}

/// Those that are listed here, and the place of each in [`ALL`].
pub fn listed() -> impl Iterator<Item = (usize, &'static Opt)> {
    let is_here = |opt: &Opt| match opt.here {
        Here::Always => true,
        Here::Never => false,
        Here::Windows => manner::is_had(Style::Windows),
        Here::Mac => manner::is_had(Style::Mac),
    };
    ALL.iter().enumerate().filter(move |(_, opt)| is_here(opt))
}

const HIDDEN: &str = if can::LISTS_HIDE {
    "Those whose names begin with a dot or are in the folder's list “.hidden”."
} else if can::DOTS_HIDE {
    "Those whose names begin with a dot."
} else {
    "Those that are marked as hidden."
};

/// All of them, in the order they stand.
#[rustfmt::skip]
pub static ALL: &[Opt] = &[
    on_windows(opt(Part::Look, "Style", "Windows style", "Shapes, colours, icons and font in the manner of Windows 11. Off, what was there before is back.", "fluent winui mica look design", Deed::Switch(|now| now.windows_style, manner::turn))),
    on_windows(below(|now| now.windows_style, opt(Part::Look, "Style", "Command bar", "New, cut, copy, paste, rename and delete below the path.", "toolbar buttons ribbon", switch!(command_bar)))),
    on_mac(opt(Part::Look, "Style", "macOS style", "Glass, shapes, colours, icons and font in the manner of macOS 26. Return renames, Command with the arrow down opens, and Command with 1 to 4 chooses the view. Off, all is as it was before.", "liquid glass apple tahoe look design", switch!(mac_style))),
    on_mac(below(|now| now.mac_style, opt(Part::Look, "Style", "Icons of macOS", "Files, folders and drives look as in the Finder.", "system finder", switch!(mac_icons)))),
    on_mac(below(|now| now.mac_style, opt(Part::Look, "Style", "Fonts of macOS", "San Francisco for words and SF Mono for code, where no other font is named.", "san francisco system typeface sf", switch!(mac_fonts)))),
    on_mac(below(|now| now.mac_style, opt(Part::Look, "Style", "Buttons as on macOS", "The signs on buttons that programs of macOS have.", "sf symbols system icons", switch!(mac_signs)))),
    opt(Part::Look, "Theme", "Colour theme", "The colours of the window.", "color scheme dark light", Deed::Own(Own::Theme)),
    opt(Part::Look, "Theme", "Follow the desktop", "Light or dark as the desktop is, with the other half of the theme.", "system scheme", Deed::Switch(manner::follows_desktop, manner::follow_desktop)),
    opt(Part::Look, "Theme", "Theme colours in code", "Previews of code take their colours from the theme.", "syntax highlight color", switch!(syntax_theme)),
    only(can::MATERIALS || can::BLUR, opt(Part::Look, "Theme", "Window background", GROUND, "mica acrylic transparency translucent blur material", Deed::Choice(
        GROUND_NAMES,
        ground_at,
        |now, at| if let Some(ground) = GROUNDS.get(at) { now.window_ground = *ground; },
    ))),
    only(can::MATERIALS || can::BLUR, below(|now| ground_at(now) > 0, opt(Part::Look, "Theme", "Colour over it", "How much of the theme's colour lies over what comes through.", "transparency opacity tint", number!(window_colour, [LEAST, 1.0], 0.05, share)))),
    opt(Part::Look, "Text", "Font", "A font that is installed. Empty for the one Maia comes with.", "typeface family", text!(font_family, "Built in")),
    on_windows(opt(Part::Look, "Text", "Fonts of Windows", "Segoe UI for words and Cascadia Mono for code, where no other font is named.", "segoe system typeface", switch!(system_fonts))),
    opt(Part::Look, "Text", "Size of everything", "Text, signs and rows grow and shrink together.", "font zoom scale percent smaller larger", number!(font_size, size::ENDS, size::STEP, size::says, true)),
    opt(Part::Look, "Layout", "Spacing", "From compact to roomy.", "density", number!(spacing, [0.8, 1.6], 0.05, share)),
    opt(Part::Look, "Layout", "Button for a second panel", "Beside the menu of the panel. It splits the window, and closes the second panel again.", "split right dual pane columns two", switch!(split_button)),
    opt(Part::Look, "Layout", "Round corners", "On buttons, rows and sheets.", "", switch!(round_corners)),
    opt(Part::Look, "Layout", "Button outlines", "Buttons show their edges before they are pointed at.", "rectangular window", switch!(rect_buttons)),
    opt(Part::Look, "Layout", "Striped rows", "Every other row is shaded.", "alternating", Deed::Switch(manner::has_stripes, manner::set_stripes)),
    opt(Part::Look, "Layout", "Panels without the keyboard", "How strong they are drawn beside the one you are in.", "inactive opacity dim", number!(inactive_opacity, [0.4, 1.0], 0.05, share)),
    opt(Part::Look, "Layout", "Animations", "Things move to where they go.", "motion", switch!(animations)),
    below(|now| now.animations, opt(Part::Look, "Layout", "Smooth animations", "Menus, dialogs, panels and lists glide in place of changing at once.", "motion transition fade slide", Deed::Switch(manner::glides, manner::set_glides))),
    opt(Part::Look, "Layout", "Tooltips", "Pointing at a button says what it does and its keys.", "help hints", switch!(tooltips)),
    opt(Part::Look, "Layout", "Short lists", "The palette and Options without the line that explains each.", "compact descriptions", switch!(compact_lists)),
    only(can::ICON_THEMES, opt(Part::Look, "Icons and paths", "Icons of the desktop", "The icon theme of the desktop in place of Maia's signs.", "system theme", switch!(system_icons))),
    on_windows(opt(Part::Look, "Icons and paths", "Icons of Windows", "Files, folders and drives look as in the Explorer.", "system explorer theme", switch!(system_icons))),
    on_windows(opt(Part::Look, "Icons and paths", "Buttons as in Windows", "The signs on buttons that programs of Windows have.", "segoe fluent system icons", switch!(system_signs))),
    opt(Part::Look, "Icons and paths", "Path as buttons", "Each folder of the path can be pressed.", "breadcrumbs", switch!(breadcrumbs)),
    opt(Part::Look, "Icons and paths", "Short paths", "Begins at the home folder or the drive instead of at the top.", "compact", switch!(compact_paths)),

    opt(Part::Files, "List", "Hidden files", HIDDEN, "show dotfiles", switch!(show_hidden)),
    opt(Part::Files, "List", "System files", "Backups (*~, *.bak), sockets and devices.", "show", switch!(show_system)),
    opt(Part::Files, "List", "File extensions", "Names with what comes after the last dot.", "show", switch!(show_ext)),
    opt(Part::Files, "List", "Folders first", "Before the files, whatever the order.", "sort", Deed::Switch(manner::has_folders_first, manner::set_folders_first)),
    opt(Part::Files, "List", "Selection boxes", "A box to tick at the start of each item.", "checkbox", Deed::Switch(manner::has_boxes, manner::set_boxes)),
    opt(Part::Files, "List", "README of a folder", "Shown below its files.", "markdown", switch!(show_readme)),
    opt(Part::Files, "List", "Dates", "Empty says “Yesterday 09:04”. Or a pattern like %Y-%m-%d %H:%M.", "date format time", text!(date_format, "Yesterday 09:04")),
    opt(Part::Files, "Folder sizes", "Add up folders", "What is in a folder counts as its size.", "calculate size", Deed::Switch(manner::adds_up, manner::set_adds_up)),
    below(manner::adds_up, opt(Part::Files, "Folder sizes", "On solid-state drives", "", "ssd", switch!(sizes_ssd))),
    below(manner::adds_up, opt(Part::Files, "Folder sizes", "On spinning drives", "Slower, and it can be heard.", "hdd hard", switch!(sizes_hdd))),
    below(manner::adds_up, opt(Part::Files, "Folder sizes", "On the network", "Every folder below is asked for over the line.", "", switch!(sizes_network))),
    opt(Part::Files, "Small pictures", "Pictures in lists", "Small pictures of photos, films and documents in place of signs.", "thumbnails", choice!(thumbnails, [
        "Local drives" => ThumbMode::LocalDisks,
        "Everywhere" => ThumbMode::AllDrives,
        "Never" => ThumbMode::Never,
    ])),
    opt(Part::Files, "Small pictures", "Fill the square", "Cut off what is too long instead of leaving room beside it.", "thumbnail crop", switch!(thumb_fill)),
    opt(Part::Files, "Small pictures", "Memory for pictures", "At most this much is kept to show them again at once.", "asset cache size", Deed::Choice(
        &["32 MB", "64 MB", "128 MB", "256 MB", "512 MB", "1 GB", "2 GB"],
        store_at,
        |now, at| if let Some(size) = STORE.get(at) { now.asset_cache_mb = *size; },
    )),
    opt(Part::Files, "Recent files", "Remember recent files", "For Recents, Go To and the marks in lists.", "history privacy", choice!(recents_store, [
        "Always" => RecentsStore::Persistent,
        "Until Maia quits" => RecentsStore::Session,
        "Never" => RecentsStore::Off,
    ])),
    below(Settings::tracks_recents, opt(Part::Files, "Recent files", "Mark them in lists", "A dot at files used lately.", "highlight", switch!(highlight_recents))),
    below(Settings::tracks_recents, opt(Part::Files, "Recent files", "List them first", "Before everything else in a folder.", "recents on top", switch!(recents_on_top))),
    opt(Part::Files, "Copying and deleting", "Check copies", "Reads each copy back and compares it. Takes about twice as long.", "verify", switch!(check_copies)),
    opt(Part::Files, "Copying and deleting", "Photos without place", "What is sent or attached goes without where it was taken and with what camera.", "share location privacy exif", switch!(share_without_place)),
    only(can::TRASH, opt(Part::Files, "Copying and deleting", concat!("Empty ", the_bin!()), "What has been in it longer is deleted for good.", "days automatic", Deed::Choice(
        &["Never", "After 7 days", "After 30 days", "After 90 days"],
        days_at,
        |now, at| if let Some(days) = DAYS.get(at) { now.trash_days = *days; },
    ))),
    opt(Part::Files, "Menu", "Your own actions", "Commands of your own in the menu of files and folders.", "custom actions right-click context", Deed::Own(Own::Actions)),

    opt(Part::Hands, "Clicks", "One click opens", "Instead of two.", "single click", switch!(single_click)),
    below(|now| now.single_click, opt(Part::Hands, "Clicks", "Only folders", "Files still take two.", "single click", switch!(single_click_folders_only))),
    opt(Part::Hands, "Clicks", "Act on press", "When the button goes down, not when it comes up again.", "", switch!(act_on_press)),
    opt(Part::Hands, "Clicks", "Folders open in a tab", "The one you are in stays as it is.", "new", switch!(open_folders_new_tab)),
    opt(Part::Hands, "Clicks", "Two clicks beside the files go up", "To the folder this one is in.", "double-click background parent", switch!(dblclick_bg_parent)),
    opt(Part::Hands, "Clicks", "Pictures open in Maia", "In its own viewer instead of another program.", "image viewer", switch!(picture_viewer)),
    opt(Part::Hands, "Clicks", "Wheel click on a folder", "Where it opens.", "middle-click", choice!(middle_click, [
        "Beside" => MiddleClick::OpenInSplit,
        "New tab" => MiddleClick::OpenInNewTab,
    ])),
    opt(Part::Hands, "Scrolling", "Turn the wheel's way round", "", "reverse scroll direction natural", switch!(reverse_scroll)),
    opt(Part::Hands, "Scrolling", "Scroll past the end", "Leaves room under the last item.", "beyond", switch!(scroll_beyond)),
    opt(Part::Hands, "Typing", "A letter over the list", "Starts the filter, or goes to the next name that begins with it.", "character keys", choice!(char_key_action, [
        "Hotkeys, else filter" => CharKeyAction::TriggerHotkey,
        "Filter" => CharKeyAction::Filter,
        "Jump to name" => CharKeyAction::Jump,
    ])),

    opt(Part::Preview, "Inspector", "Where it is", "At the side or below. Automatic takes where more room is.", "layout position", choice!(inspector_layout, [
        "Automatic" => InspectorLayout::Auto,
        "Right" => InspectorLayout::Right,
        "Below" => InspectorLayout::Bottom,
    ])),
    opt(Part::Preview, "Text", "Font of code", "Empty for the one Maia comes with. The terminal has it too.", "inspector monospace", text!(inspector_font, "Built in")),
    opt(Part::Preview, "Text", "Size of code", "", "inspector font size", number!(inspector_font_size, [8.0, 28.0], 0.5, points)),
    opt(Part::Preview, "Text", "Room between lines", "", "line spacing height", number!(preview_line_spacing, [1.0, 2.0], 0.05, share)),
    opt(Part::Preview, "As it is written", "Markdown as text", "Instead of as a page.", "source raw", switch!(source_views.markdown)),
    opt(Part::Preview, "As it is written", "Data as text", "JSON, TOML and the like, instead of as a tree.", "source raw", switch!(source_views.data)),
    opt(Part::Preview, "As it is written", "Tables as text", "CSV and the like, instead of in columns.", "source raw", switch!(source_views.table)),
    opt(Part::Preview, "Changes", "Old beside new", "Instead of one above the other.", "diff side by side split", switch!(diff_side)),

    opt(Part::Search, "Everywhere below", "Go into other drives", "Lists of everything below a folder take in what is mounted there.", "cross filesystems", switch!(cross_filesystems)),
    opt(Part::Search, "By meaning", "Search by what files are about", "With a model on this computer, through Ollama. Nothing leaves it.", "semantic ai", switch!(semantic_search)),
    below(|now| now.semantic_search, opt(Part::Search, "By meaning", "Folders to read", "With commas between them.", "semantic", text!(semantic_folders, "~/Documents"))),
    below(|now| now.semantic_search, opt(Part::Search, "By meaning", "Read pictures too", "What is on them is described first, which takes longer.", "semantic", switch!(semantic_pictures))),

    opt(Part::Git, "Lists", "Ignored files", "Those that .gitignore names.", "dim hide", choice!(git_ignored, [
        "Faint" => IgnoredFiles::Dim,
        "Hidden" => IgnoredFiles::Hide,
        "Like others" => IgnoredFiles::Show,
    ])),
    opt(Part::Git, "GitHub", "Pictures of authors", "Asks GitHub for them by their address. Off, they have their letters.", "avatars", switch!(github_pictures)),

    opt(Part::System, "Starting", "A first window shows", "", "startup session layout home computer folder", Deed::Own(Own::Startup)),
    opt(Part::System, "Starting", "A new tab shows", "", "home computer folder", Deed::Own(Own::NewTab)),
    opt(Part::System, "Starting", "Use the open window", "Starting Maia again opens a tab in it.", "single instance reuse", switch!(single_instance)),
    only(can::OPEN_FOLDERS, opt(Part::System, "The desktop", "Open folders in Maia", join::FOLDERS, "default file manager explorer", Deed::Own(Own::Default))),
    only(can::JOIN, opt(Part::System, "The desktop", "Open and Save for other programs", "They ask with Maia which file it is to be.", "dialog picker portal", Deed::Own(Own::Picker))),
    opt(Part::System, "The desktop", "Code editor", "Or a command with {file} and {line} in it.", "developer", Deed::Own(Own::Editor)),
    opt(Part::System, "Maia", "Updates", "Asks GitHub for the latest version.", "check version", Deed::Own(Own::Update)),
    opt(Part::System, "Maia", "Look for updates every day", "Asks GitHub once a day and tells you when a newer Maia is out. Nothing is installed until you say so.", "automatic check version", switch!(check_updates)),
    opt(Part::System, "Maia", "Getting to know it", "The tour of the first start, and what this version brought.", "welcome tour what's new", Deed::Own(Own::Tour)),
    only(can::JOIN, opt(Part::System, "Maia", "Install", "Copies Maia to ~/.local/bin and adds it to the applications.", "uninstall remove", Deed::Own(Own::Install))),
    opt(Part::System, "Settings", "The file they are in", "Everything here and a little more, to change by hand.", "config json", Deed::Own(Own::File)),
    opt(Part::System, "Settings", "Start afresh", "Puts every option and key back to how it came.", "reset defaults", Deed::Own(Own::Reset)),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The name comes from the order of the table. Were a line moved, people would be told to turn
    /// on something that has nothing to do with it.
    #[test]
    fn what_an_option_waits_for_does_decide_over_it() {
        for opt in ALL {
            let (Some(under), Some(named)) = (opt.under, opt.waits_for()) else {
                assert!(opt.under.is_none(), "{} says nothing", opt.title);
                continue;
            };
            let mut seen = [false; 2];
            let mut look = |set: &dyn Fn(&mut Settings)| {
                let mut settings = Settings::default();
                set(&mut settings);
                seen[usize::from(under(&settings))] = true;
            };
            match &named.deed {
                Deed::Switch(_, set) => {
                    for on in [false, true] {
                        look(&|it| set(it, on));
                    }
                }
                Deed::Choice(ways, _, set) => {
                    for way in 0..ways.len() {
                        look(&|it| set(it, way));
                    }
                }
                _ => panic!("{} is no switch and no choice", named.title),
            }
            assert_eq!(seen, [true; 2], "{} by {}", opt.title, named.title);
        }
    }
}
