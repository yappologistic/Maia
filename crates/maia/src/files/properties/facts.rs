//! What is read from the disk for the dialog.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::SystemTime;

use maia_base::names::shown;
use maia_base::{mounts, time};
use maia_desktop::mime::Shape;
use maia_fs::tags;

use crate::app::App;
use crate::sys::{self, Owned};

/// One of the items, as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub folder: bool,
    /// A plain file, and no pipe or device.
    pub file: bool,
    pub size: u64,
    pub owned: Owned,
    /// When it was changed.
    pub modified: Option<SystemTime>,
}

/// All of it. The last ones are there only for one item alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// Those that are still there.
    pub items: Vec<Item>,
    /// How much its drive holds, and how much of that is free.
    pub room: Option<[u64; 2]>,
    /// "PDF document, application/pdf".
    pub kind: String,
    /// Where a link leads.
    pub link: Option<String>,
    pub tags: Vec<String>,
    /// The program that opens it.
    pub opens: Option<String>,
    /// Made, changed and opened, in seconds since 1970.
    pub dates: [Option<i64>; 3],
}

/// Has them read away from the window.
pub fn read(app: &App, paths: &[PathBuf]) -> Receiver<Facts> {
    let paths = paths.to_vec();
    let catalogue = std::sync::Arc::clone(&app.engines.catalogue);
    let knowledge = std::sync::Arc::clone(&app.engines.knowledge);
    // As much as the foot of the window says.
    let with_clearable = app.look.is_mac();
    let room = move |path: &Path| {
        let all = with_clearable.then(|| mounts::space_with_clearable(path));
        all.flatten().or_else(|| mounts::space(path))
    };
    app.engines.long_errand(move || {
        let mut facts = Facts {
            items: paths.iter().filter_map(|path| item(path)).collect(),
            room: paths
                .first()
                .and_then(|first| room(first))
                .map(|(total, free)| [total, free]),
            ..Facts::default()
        };
        let ([path], [item]) = (paths.as_slice(), facts.items.as_slice()) else {
            return facts;
        };
        let types = catalogue.types();
        let shape = match (item.folder, item.file && item.owned.mode & 0o111 != 0) {
            (true, _) => Shape::Folder,
            (_, true) => Shape::Executable,
            _ => Shape::File,
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mime = types.of_name(&name, shape);
        facts.kind = format!("{} · {mime}", knowledge.kind_of(&name, shape, true));
        let usual = catalogue.programs_for(&name).into_iter().next();
        facts.opens = usual.map(|it| it.name);
        facts.link = fs::read_link(path).ok().map(shown);
        facts.tags = tags::read(path);
        if let Ok(about) = fs::symlink_metadata(path) {
            let seconds = |at: std::io::Result<_>| at.ok().map(time::seconds);
            facts.dates = [
                seconds(about.created()),
                seconds(about.modified()),
                seconds(about.accessed()),
            ];
        }
        facts
    })
}

fn item(path: &Path) -> Option<Item> {
    let about = fs::symlink_metadata(path).ok()?;
    Some(Item {
        path: path.to_path_buf(),
        folder: about.is_dir(),
        file: about.is_file(),
        size: about.len(),
        owned: sys::owned(&about),
        modified: about.modified().ok(),
    })
}
