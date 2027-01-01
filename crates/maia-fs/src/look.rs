//! How a folder is looked at: the order, the groups, the columns. These are saved with a folder,
//! under the names written here.

use serde::{Deserialize, Serialize};

/// Where folders stand in a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folders {
    /// Before the files.
    First,
    /// After them.
    Last,
    /// Among them, by the same order.
    Among,
}

/// What a list is ordered by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SortKey {
    /// The name, numbers in it counting as numbers.
    Name,
    /// The kind of file, as its column says it.
    Type,
    /// The length; a folder's is that of everything in it.
    Size,
    /// When it changed.
    Modified,
    /// When it was made.
    Created,
    /// Folders below it.
    Folders,
    /// Files below it.
    Files,
    /// Its share of the folder.
    Usage,
    /// When it was last read.
    Accessed,
    /// When it was moved to the trash.
    Deleted,
    /// Where it was before.
    Original,
    /// Its first tag: colour labels in their order, then words.
    Tags,
    /// When a photo was taken or a film made.
    Taken,
    /// A picture's or a film's pixels.
    Dimensions,
    /// How long it plays.
    Duration,
    /// A picture's main colour, red through violet, then the greys.
    Colour,
}

impl SortKey {
    /// Whether the largest or newest comes first when this is first chosen.
    fn starts_descending(self) -> bool {
        !matches!(
            self,
            Self::Name | Self::Type | Self::Original | Self::Tags | Self::Colour
        )
    }
}

/// A column of the details view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[expect(
    missing_docs,
    reason = "each is named after what it shows; `title` says the rest"
)]
pub enum Column {
    Name,
    Type,
    Size,
    Modified,
    Created,
    Folders,
    Files,
    Usage,
    Permissions,
    Extension,
    Accessed,
    Deleted,
    Original,
    Tags,
    Taken,
    Dimensions,
    Duration,
}

impl Column {
    /// Every column, as offered.
    pub const ALL: [Self; 17] = [
        Self::Name,
        Self::Type,
        Self::Size,
        Self::Modified,
        Self::Created,
        Self::Folders,
        Self::Files,
        Self::Usage,
        Self::Permissions,
        Self::Extension,
        Self::Accessed,
        Self::Deleted,
        Self::Original,
        Self::Tags,
        Self::Taken,
        Self::Dimensions,
        Self::Duration,
    ];

    /// What its header says.
    pub fn title(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Type => "Type",
            Self::Size => "Size",
            Self::Modified => "Date Modified",
            Self::Created => "Date Created",
            Self::Folders => "Folders",
            Self::Files => "Files",
            Self::Usage => "Folder Usage",
            Self::Permissions => "Permissions",
            Self::Extension => "Extension",
            Self::Accessed => "Date Accessed",
            Self::Deleted => "Date Deleted",
            Self::Original => "Original Location",
            Self::Tags => "Tags",
            Self::Taken => "Date Taken",
            Self::Dimensions => "Dimensions",
            Self::Duration => "Duration",
        }
    }

    /// What a click on its header orders by.
    pub fn sort_key(self) -> Option<SortKey> {
        Some(match self {
            Self::Name => SortKey::Name,
            Self::Type | Self::Extension => SortKey::Type,
            Self::Size => SortKey::Size,
            Self::Modified => SortKey::Modified,
            Self::Created => SortKey::Created,
            Self::Folders => SortKey::Folders,
            Self::Files => SortKey::Files,
            Self::Usage => SortKey::Usage,
            Self::Accessed => SortKey::Accessed,
            Self::Deleted => SortKey::Deleted,
            Self::Original => SortKey::Original,
            Self::Tags => SortKey::Tags,
            Self::Taken => SortKey::Taken,
            Self::Dimensions => SortKey::Dimensions,
            Self::Duration => SortKey::Duration,
            Self::Permissions => return None,
        })
    }

    /// Its width before anyone drags it, in points.
    pub fn starting_width(self) -> f32 {
        match self {
            Self::Name => 320.0,
            Self::Original => 220.0,
            Self::Modified
            | Self::Created
            | Self::Accessed
            | Self::Deleted
            | Self::Tags
            | Self::Taken => 140.0,
            Self::Type => 130.0,
            Self::Usage => 120.0,
            Self::Dimensions => 110.0,
            Self::Permissions => 100.0,
            Self::Size => 90.0,
            Self::Extension | Self::Duration => 80.0,
            Self::Folders | Self::Files => 70.0,
        }
    }

    /// Whether it holds numbers to compare, which end in one line.
    pub fn is_number(self) -> bool {
        matches!(
            self,
            Self::Size | Self::Folders | Self::Files | Self::Dimensions | Self::Duration
        )
    }
}

/// What a list is grouped by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GroupBy {
    /// One run.
    #[default]
    None,
    /// First letters.
    Name,
    /// Kinds of file.
    Type,
    /// Days, weeks and months since it changed.
    #[serde(alias = "Date")]
    Modified,
    /// Since it was made.
    Created,
    /// Since it was read.
    Accessed,
    /// Sizes, small to huge.
    Size,
    /// Folders by how many items they hold.
    TotalItems,
    /// Share of the folder's size.
    Usage,
    /// Since it was moved to the trash.
    Deleted,
    /// Where it was before the trash.
    Original,
    /// Drives by the room on them.
    FreeSpace,
    /// Drives by their file system.
    FileSystem,
    /// Drives by how full they are.
    PercentFull,
    /// Its first tag.
    Tag,
    /// The month a photo was taken.
    Taken,
    /// The site a download came from.
    Origin,
}

/// How one folder is looked at.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewSettings {
    /// From a detailed list at 0 to large icons.
    pub zoom: f32,
    /// The order.
    pub sort: SortKey,
    /// The other way round.
    pub desc: bool,
    /// The columns and their widths in points.
    pub columns: Vec<(Column, f32)>,
    /// The groups.
    pub group: GroupBy,
    /// Kinds of file to show, by what their column says; none means every kind.
    pub only_types: Vec<String>,
    /// Whether folders are listed.
    pub show_folders: bool,
    /// Whether files are listed.
    pub show_files: bool,
    /// One column for each folder level. It leaves `zoom` as it was.
    pub column_view: bool,
    /// The items standing in a row, the one at the cursor facing you.
    pub stack_view: bool,
}

impl Default for ViewSettings {
    fn default() -> Self {
        let columns = [
            Column::Name,
            Column::Type,
            Column::Modified,
            Column::Folders,
            Column::Files,
            Column::Size,
        ];
        Self {
            zoom: 0.0,
            sort: SortKey::Name,
            desc: false,
            columns: columns
                .map(|column| (column, column.starting_width()))
                .to_vec(),
            group: GroupBy::None,
            only_types: Vec::new(),
            show_folders: true,
            show_files: true,
            column_view: false,
            stack_view: false,
        }
    }
}

impl ViewSettings {
    /// Orders by `key`, or turns the order round when that is the one in use.
    pub fn sort_by(&mut self, key: SortKey) {
        if self.sort == key {
            self.desc = !self.desc;
        } else {
            self.sort = key;
            self.desc = key.starts_descending();
        }
    }
}

/// Which folders a saved view is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveScope {
    /// The one it was saved in.
    #[default]
    ThisFolder,
    /// That one and those below it.
    Subfolders,
}
