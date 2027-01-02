//! The file that is previewed: what is known of it before it is opened.

use std::path::{Path, PathBuf};

use maia_desktop::mime::Shape;
use maia_fs::facts::Facts;
use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_ui::{Look, file_sign};
use rune::El;

use crate::app::App;
use crate::knowledge::shape;
use crate::panels::Id;
use crate::signs;
use crate::tab::Tab;

/// A file, folder or drive the keyboard is at.
#[derive(Clone, Debug)]
pub struct Subject {
    /// Where the list has it. In an archive that is no place on the disk.
    pub path: PathBuf,
    /// Its name.
    pub name: String,
    /// What it is called in full: "PNG image".
    pub what: String,
    /// What kind of thing it is.
    pub kind: Kind,
    /// Its type.
    pub mime: String,
    /// Its size in bytes, nothing for a folder.
    pub size: Option<u64>,
    /// When it was changed, in nanoseconds since 1970.
    pub modified: Option<i64>,
    /// Whether it is a link.
    pub link: bool,
    /// Whether it is a folder, or a link to one.
    pub folder: bool,
    /// What it is when it is neither a file nor a folder, which is never opened.
    pub special: Option<&'static str>,
    /// Whether it is where the system says, and not packed in something.
    pub real: bool,
}

/// What makes it another file, or the same one with something else in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    path: PathBuf,
    modified: Option<i64>,
    size: Option<u64>,
}

impl Subject {
    /// The item `id` of the list of `tab`.
    pub fn of(app: &App, tab: &Tab, id: u32) -> Option<Self> {
        let item = tab.item(id)?;
        Some(Self::new(
            app,
            &item,
            tab.path_of(id)?,
            tab.archive.is_none(),
        ))
    }

    /// `item`, which is at `path`.
    fn new(app: &App, item: &Item<'_>, path: PathBuf, real: bool) -> Self {
        let types = app.engines.catalogue.types();
        let name = item.text().into_owned();
        let folder = item.is_folder();
        Self {
            what: Facts::type_name(&*app.engines.knowledge, item),
            kind: item.kind(),
            mime: types.of_name(&name, shape(item)).to_owned(),
            size: (!folder).then(|| item.size()),
            modified: item.modified(),
            link: item.is_link(),
            folder,
            special: item.special(),
            real,
            name,
            path,
        }
    }

    /// The folder at `path` itself, when nothing in it is chosen.
    fn place(app: &App, path: &Path, real: bool) -> Self {
        let types = app.engines.catalogue.types();
        let name = app.name_of_path(path);
        Self {
            what: types.label(&name, Shape::Folder).into_owned(),
            kind: Kind::Folder,
            mime: types.of_name(&name, Shape::Folder).to_owned(),
            size: None,
            modified: None,
            link: false,
            folder: true,
            special: None,
            real,
            name,
            path: path.to_owned(),
        }
    }

    /// What tells it from another, and from how it was.
    pub fn version(&self) -> Version {
        Version {
            path: self.path.clone(),
            modified: self.modified,
            size: self.size,
        }
    }

    /// Its sign, `size` points high.
    pub fn sign(&self, app: &App, size: f32) -> El {
        let look: &Look = &app.look;
        let of_finder = self
            .real
            .then(|| app.finder_sign(&self.path, self.folder, size));
        if let Some(sign) = of_finder.flatten() {
            return sign;
        }
        if self.folder {
            return app.folder_at(&self.path, size);
        }
        let end = Path::new(&self.name)
            .extension()
            .and_then(|end| end.to_str());
        let word = end.filter(|end| end.len() <= 5).map(str::to_uppercase);
        file_sign(look, signs::of_kind(self.kind), size, word).a11y_hidden()
    }
}

impl App {
    /// What the inspector of the panel `id` is to show: where the keyboard is, else the only
    /// thing that is chosen, else the folder itself. Large over the list it is always one that the
    /// keys would do something to, for nobody sees then what is chosen.
    pub fn subject_of(&self, id: Id) -> Option<Subject> {
        let tab = self.tab_of(id)?;
        let marks = &tab.choice.marks;
        let only = (marks.len() == 1).then(|| marks.iter().next()).flatten();
        let here = tab.choice.cursor.filter(|id| tab.item(*id).is_some());
        let here = if self.is_quick(id) {
            let meant = here.filter(|here| tab.is_meant(*here));
            meant.or_else(|| tab.first_meant(1).0.first().copied())
        } else {
            here
        };
        if let Some(id) = here.or(only).or_else(|| tab.in_front()) {
            return Subject::of(self, tab, id);
        }
        let shows_place = tab.smart.is_none() && !crate::place::is_drawn(&tab.path);
        shows_place.then(|| Subject::place(self, &tab.path, tab.archive.is_none()))
    }
}
