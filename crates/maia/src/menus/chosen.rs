//! What is chosen, in short: enough to say which commands have something to do with it.

use maia_fs::kind::Kind;
use maia_ops::convert;

use crate::app::App;
use crate::place;
use crate::tab::Tab;

/// Items looked at. A menu of a hundred thousand chosen files must come as fast as one of three;
/// those past these are taken to be like them, and the command itself looks at all.
const LOOKED: usize = 1000;

/// One of the first items that are chosen.
pub struct One {
    pub name: String,
    /// Its extension in small letters, without the dot.
    pub extension: String,
    pub is_folder: bool,
    pub is_link: bool,
    pub kind: Kind,
}

/// The items a command would be about.
#[derive(Default)]
pub struct Chosen {
    /// How many there are.
    pub count: usize,
    /// The first of them.
    pub first: Vec<One>,
}

impl Chosen {
    /// What is chosen in `tab`, else what the keyboard is at.
    pub fn of(tab: &Tab) -> Self {
        let ids = tab.choice.targets(&tab.view);
        let first = ids.iter().take(LOOKED).filter_map(|id| {
            let item = tab.item(*id)?;
            Some(One {
                name: item.text().into_owned(),
                extension: String::from_utf8_lossy(item.extension()).to_lowercase(),
                is_folder: item.is_folder(),
                is_link: item.is_link(),
                kind: item.kind(),
            })
        });
        Self {
            first: first.collect(),
            count: ids.len(),
        }
    }

    /// Whether there is anything.
    pub fn is_some(&self) -> bool {
        self.count > 0
    }

    /// The only one.
    pub fn one(&self) -> Option<&One> {
        self.first.first().filter(|_| self.count == 1)
    }

    /// The only one, when it is a file.
    pub fn one_file(&self) -> Option<&One> {
        self.one().filter(|one| !one.is_folder)
    }

    /// Whether there is something and all of it is so.
    pub fn all(&self, is: impl Fn(&One) -> bool) -> bool {
        self.is_some() && self.first.iter().all(is)
    }

    /// Whether some of it is so.
    pub fn any(&self, is: impl Fn(&One) -> bool) -> bool {
        self.first.iter().any(is)
    }

    /// Whether all are files.
    pub fn is_files(&self) -> bool {
        self.all(|one| !one.is_folder)
    }

    /// Whether all are folders.
    pub fn is_folders(&self) -> bool {
        self.all(|one| one.is_folder)
    }

    /// The extension that all files among them share.
    pub fn extension(&self) -> Option<&str> {
        let mut files = self.first.iter().filter(|one| !one.is_folder);
        let first = files.next()?.extension.as_str();
        let same = !first.is_empty() && files.all(|one| one.extension == first);
        same.then_some(first)
    }

    /// What all of them are, as far as converting goes.
    pub fn converts_as(&self) -> Option<convert::Kind> {
        let files = self.is_files();
        let names = self.first.iter().map(|one| one.name.as_ref());
        files.then(|| convert::Kind::of_all(names)).flatten()
    }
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
        let tab = self.tab();
        if tab.archive.is_some() {
            Where::Archive
        } else if place::is_computer(&tab.path) {
            Where::Computer
        } else if place::is_drawn(&tab.path) {
            Where::Page
        } else if maia_ops::destination::is_trash(&tab.path, &self.engines.around.trash) {
            Where::Trash
        } else {
            Where::Folder
        }
    }
}
