//! What a folder or an archive holds, as a short list.

use std::path::Path;

use maia_base::names::shown;
use maia_base::{names, say};
use maia_fs::gather::read_folder;
use maia_fs::kind::Kind;
use maia_ops::archive::Listing;
use maia_ui::{empty, icons, line, style};
use rune::{El, GrowthSpec, ScrollSpec};

use super::facts::{EDGE, Fact};
use super::show::{Place, Show};
use crate::app::App;
use crate::signs;

/// Items that are listed; what comes after them is only counted.
const MOST: usize = 5_000;
/// The height of one.
const ROW: f32 = 26.0;

struct Entry {
    name: String,
    folder: bool,
    kind: Kind,
    size: Option<u64>,
}

/// The items of a folder.
pub struct Contents {
    entries: Vec<Entry>,
    /// How many there are in all.
    count: usize,
    /// Those that are not listed because their names say that they are hidden.
    hidden: usize,
}

impl Contents {
    fn new(mut entries: Vec<Entry>, hidden: usize) -> Self {
        entries.sort_by(|a, b| {
            let order = names::natural(a.name.as_bytes(), b.name.as_bytes());
            b.folder.cmp(&a.folder).then(order)
        });
        let count = entries.len();
        entries.truncate(MOST);
        Self {
            entries,
            count,
            hidden,
        }
    }

    /// How many items there are, those that are hidden left out.
    pub fn count(&self) -> usize {
        self.count
    }

    /// What is in the folder at `path`. Blocks.
    pub fn of_folder(path: &Path) -> std::io::Result<Self> {
        let batch = read_folder(path, Path::new(""))?;
        let mut listing = maia_fs::listing::Listing::new(path);
        listing.push(batch);
        let all = (0..listing.end()).filter_map(|id| listing.item(id));
        let (hidden, seen): (Vec<_>, Vec<_>) = all.partition(maia_fs::listing::Item::is_hidden);
        let entries = seen.iter().map(|item| Entry {
            name: shown(&*item.text()),
            folder: item.is_folder(),
            kind: item.kind(),
            size: (!item.is_folder()).then(|| item.size()),
        });
        Ok(Self::new(entries.collect(), hidden.len()))
    }

    /// What is in the folder `below` of an archive.
    pub fn of_archive(listing: &Listing, below: &Path) -> Self {
        let entries = listing.folder(below).iter().filter_map(|item| {
            let name = item.path.file_name()?;
            Some(Entry {
                kind: Kind::of(name.as_encoded_bytes(), item.folder, false),
                name: shown(name),
                folder: item.folder,
                size: item.size.filter(|_| !item.folder),
            })
        });
        Self::new(entries.collect(), 0)
    }

    fn row(app: &App, entry: &Entry, wide: f32) -> El {
        let look = &app.look;
        let c = &look.colors;
        let sign = if entry.folder {
            maia_ui::folder_sign(look, 16.0, None, None)
        } else {
            maia_ui::file_sign(look, signs::of_kind(entry.kind), 16.0, None)
        };
        let size = entry
            .size
            .map(|size| line(say::size(size), style::META, c.quiet));
        rune::row()
            .size(wide, ROW)
            .px(EDGE)
            .gap(8.0)
            .items_center()
            .child(sign.a11y_hidden())
            .child(
                line(entry.name.clone(), style::TEXT, c.ink)
                    .truncate()
                    .min_w(0.0)
                    .shrink()
                    .grow(1.0),
            )
            .children(size)
    }
}

impl Show for Contents {
    fn view(&self, app: &App, at: Place) -> El {
        let look = &app.look;
        let [wide, high] = at.size;
        if self.entries.is_empty() {
            let why = if self.hidden > 0 {
                format!("{} hidden", say::number(self.hidden as u64))
            } else {
                String::new()
            };
            return rune::col().size(wide, high).child(empty(
                look,
                &icons::FOLDER_OPEN,
                "Empty folder",
                why,
                None,
            ));
        }
        let panel = at.panel;
        let row = move |app: &App, place: usize| {
            let contents = app.inspect.show(panel).and_then(|show| show.as_a::<Self>());
            let entry = contents.and_then(|contents| contents.entries.get(place));
            entry.map_or_else(rune::el, |entry| Self::row(app, entry, wide))
        };
        let rows = rune::col()
            .w(wide)
            .growth(GrowthSpec::default())
            .virtual_rows(
                self.entries.len(),
                ROW,
                |_: &App, place| place.to_string().into(),
                row,
            );
        rune::col()
            .key(at.key("contents"))
            .size(wide, high)
            .scroll(ScrollSpec::default())
            .role("list")
            .label("Contents")
            .py(6.0)
            .child(rows)
    }

    fn bar(&self, app: &App, _: Place) -> Vec<El> {
        let mut words = say::count(self.count, "item", "items");
        if self.count > self.entries.len() {
            words = format!("The first {} of {words}", say::number(MOST as u64));
        }
        if self.hidden > 0 && !self.entries.is_empty() {
            words = format!("{words} · {} hidden", say::number(self.hidden as u64));
        }
        vec![line(words, style::META, app.look.colors.quiet)]
    }

    fn facts(&self, _: &App) -> Vec<Fact> {
        let all: u64 = self.entries.iter().filter_map(|entry| entry.size).sum();
        let is_known = all > 0 && self.count <= self.entries.len();
        let words = is_known.then(|| Fact::new("Files here", say::size(all)));
        words.into_iter().collect()
    }
}
