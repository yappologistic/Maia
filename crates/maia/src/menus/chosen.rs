//! What is chosen, in short: enough to say which commands have something to do with it.

use std::path::Path;

use maia_fs::listing::Item;
use maia_ops::convert;

use crate::app::App;
use crate::place;
use crate::tab::Tab;

/// Items looked at. A menu of a hundred thousand chosen files must come as fast as one of three;
/// those past these are taken to be like them, and the command itself looks at all.
const LOOKED: usize = 1000;

/// The items a command would be about.
pub struct Chosen<'a> {
    /// How many there are.
    pub count: usize,
    /// The first of them.
    pub first: Vec<Item<'a>>,
}

impl<'a> Chosen<'a> {
    /// What is chosen in `tab`, else what the keyboard is at.
    pub fn of(tab: &'a Tab) -> Self {
        let (first, count) = tab.first_meant(LOOKED);
        Self {
            first: first.into_iter().filter_map(|id| tab.item(id)).collect(),
            count,
        }
    }

    /// Whether there is anything.
    pub fn is_some(&self) -> bool {
        self.count > 0
    }

    /// The only one.
    pub fn one(&self) -> Option<&Item<'a>> {
        self.first.first().filter(|_| self.count == 1)
    }

    /// The only one, when it is a file.
    pub fn one_file(&self) -> Option<&Item<'a>> {
        self.one().filter(|one| !one.is_folder())
    }

    /// Whether there is something and all of it is so.
    pub fn all(&self, is: impl Fn(&Item<'a>) -> bool) -> bool {
        self.is_some() && self.first.iter().all(is)
    }

    /// Whether some of it is so.
    pub fn any(&self, is: impl Fn(&Item<'a>) -> bool) -> bool {
        self.first.iter().any(is)
    }

    /// Whether all are files.
    pub fn is_files(&self) -> bool {
        self.all(|one| !one.is_folder())
    }

    /// Whether all are folders.
    pub fn is_folders(&self) -> bool {
        self.all(Item::is_folder)
    }

    /// Whether all files among them have the same extension.
    pub fn is_one_extension(&self) -> bool {
        let mut files = self.first.iter().filter(|one| !one.is_folder());
        let first = files.next().map(extension).unwrap_or_default();
        !first.is_empty() && files.all(|one| extension(one) == first)
    }

    /// What all of them are, as far as converting goes.
    pub fn converts_as(&self) -> Option<convert::Kind> {
        let mut kinds = self.first.iter().map(|one| {
            let is_file = !one.is_folder();
            is_file.then(|| convert::Kind::of(Path::new(&*one.text())))?
        });
        let first = kinds.next()??;
        kinds.all(|kind| kind == Some(first)).then_some(first)
    }
}

/// The extension of `item` in small letters, without the dot.
pub fn extension(item: &Item<'_>) -> String {
    String::from_utf8_lossy(item.extension()).to_lowercase()
}

/// Where a tab is, as far as commands care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    /// A folder on a disk, or several.
    Folder,
    /// The trash.
    Trash,
    /// In an archive.
    Archive,
    /// The page with the drives.
    Computer,
    /// A page that Maia draws itself.
    Page,
}

impl App {
    /// Where the tab in front is.
    pub fn place(&self) -> Where {
        self.place_of(self.tab())
    }

    /// Where `tab` is.
    pub fn place_of(&self, tab: &Tab) -> Where {
        if tab.archive.is_some() {
            Where::Archive
        } else if tab.shows_drives() {
            Where::Computer
        } else if place::is_drawn(&tab.path) {
            Where::Page
        } else if self.engines.around.bin.holds(&tab.path) {
            Where::Trash
        } else {
            Where::Folder
        }
    }
}
