//! What is known of files besides what their folder says, for the lists that sort, group and
//! filter by it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use maia_base::work::lock;
use maia_config::Settings;
use maia_desktop::mime::{Catalogue, Shape};
use maia_fs::facts::{Facts, Path, Room, Trashed, taken_key};
use maia_fs::learn::Learned;
use maia_fs::listing::Item;
use maia_fs::look::SortKey;
use maia_fs::mounts::DriveKinds;
use maia_fs::origin::Origin;
use maia_fs::stats::{Known, Total};
use maia_fs::tags::Tags;
use maia_media::colours::ColourOrder;
use maia_media::facts::{Fact, Facts as Insides};

use crate::app::App;
use crate::kinds::{Kinds, in_usual_list};
use crate::manner;

/// Everything a list may ask.
pub struct Knowledge {
    /// What is in folders.
    pub totals: Known,
    /// What kind of drive a folder is on.
    pub drives: DriveKinds,
    /// On which of them folders are added up.
    pub settings: Mutex<Arc<Settings>>,
    /// The tags on files.
    pub tags: Arc<Tags>,
    /// Where downloads came from.
    pub origins: Arc<Learned<Origin>>,
    /// What types of files are called.
    pub catalogue: Arc<Catalogue>,
    /// What the system calls them, for the style of macOS.
    pub kinds: Kinds,
    /// What pictures, films and music say about themselves.
    pub insides: Arc<Insides>,
    /// The colours of pictures, to sort by.
    pub colours: ColourOrder,
    /// The drives on the Computer page.
    pub rooms: Arc<Mutex<HashMap<PathBuf, Room>>>,
    /// Where things in the trash come from.
    pub trashed: Arc<Mutex<HashMap<PathBuf, Trashed>>>,
    /// How often that was read.
    pub trash_reads: AtomicU64,
}

/// What an item is to the types of files.
pub fn shape(item: &Item<'_>) -> Shape {
    if item.is_folder() {
        Shape::Folder
    } else if item.is_program() {
        Shape::Executable
    } else {
        Shape::File
    }
}

impl Knowledge {
    /// What the item's type is called, in full or as a row has room for.
    fn type_words(&self, item: &Item<'_>, full: bool) -> String {
        match item.special() {
            Some(special) => special.to_owned(),
            None => self.kind_of(&item.text(), shape(item), full),
        }
    }

    /// What the type of a file called `name` is called, in full or as a row has room for.
    pub fn kind_of(&self, name: &str, shape: Shape, full: bool) -> String {
        let types = self.catalogue.types();
        let is_mac = lock(&self.settings).mac_style;
        if let Some(words) = is_mac.then(|| self.kinds.of(&types, name, shape)).flatten() {
            return if full { words } else { in_usual_list(words) };
        }
        let words = if full {
            types.label(name, shape)
        } else {
            types.short(name, shape)
        };
        words.into_owned()
    }

    /// Whether the system has words for the kind of `item`, which a list shows in its own way.
    pub fn has_system_kind(&self, item: &Item<'_>) -> bool {
        let is_mac = lock(&self.settings).mac_style;
        let name = item.text();
        is_mac
            && (self.kinds)
                .of(&self.catalogue.types(), &name, shape(item))
                .is_some()
    }

    /// Whether the person wants the folder at `path` added up. That reads every folder below it.
    fn adds_up(&self, path: &std::path::Path) -> bool {
        let drive = self.drives.of(path.parent().unwrap_or(path));
        lock(&self.settings).sizes_on(drive)
    }

    /// The same for the folders in the one at `path`.
    pub fn adds_up_in(&self, path: &std::path::Path) -> bool {
        lock(&self.settings).sizes_on(self.drives.of(path))
    }

    /// What is in the folder at `path`, if it is known: it is not worked out for this. Where it is
    /// not worked out again after a change, what was known before counts for nothing.
    pub fn total_by_now(&self, path: &std::path::Path) -> Option<Total> {
        if self.adds_up(path) {
            self.totals.get(path)
        } else {
            self.total_at_hand(path)
        }
    }

    /// The total of a folder that the person does not want added up. One that was worked out for
    /// something else is shown too, but not in the style of macOS: Finder has none in a list then.
    fn total_at_hand(&self, path: &std::path::Path) -> Option<Total> {
        if lock(&self.settings).mac_style {
            self.totals.given(path)
        } else {
            self.totals.holding(path)
        }
    }

    /// What a file says about itself, as far as it was read by now.
    pub fn inside_of(&self, item: &Item<'_>, path: &std::path::Path) -> Option<Fact> {
        (!item.is_folder())
            .then(|| self.insides.get(path))
            .flatten()
    }

    /// Takes in where the things in the trash come from.
    pub fn learn_trash(&self, known: HashMap<PathBuf, Trashed>) {
        *lock(&self.trashed) = known;
        self.trash_reads.fetch_add(1, Ordering::Relaxed);
    }

    /// Changes whenever anything was learned or forgotten.
    pub fn generation(&self) -> u64 {
        let parts = [
            self.totals.generation(),
            self.drives.generation(),
            self.tags.generation(),
            self.origins.generation(),
            self.kinds.generation(),
            self.insides.generation(),
            self.colours.generation(),
            self.trash_reads.load(Ordering::Relaxed),
        ];
        parts.iter().fold(0, |sum, part| sum.wrapping_add(*part))
    }
}

impl App {
    /// Hands the settings to what works on other threads, where nothing is known of a style.
    pub(crate) fn settings_known(&mut self) {
        let mut known = self.settings.clone();
        let is_mac = manner::worn(&self.settings) == maia_ui::Style::Mac;
        known.folder_sizes = manner::adds_up(&known);
        known.mac_style = is_mac;
        *lock(&self.engines.knowledge.settings) = Arc::new(known);
        self.engines.rooms.count_clearable(is_mac);
        self.sidebar.wear_mac(is_mac);
        if self.sidebar.name_system(is_mac) {
            self.drives_changed();
        }
        self.pictures_known();
    }
}

impl Facts for Knowledge {
    fn total(&self, path: Path<'_>) -> Option<Total> {
        let path = path();
        if self.adds_up(&path) {
            self.totals.ask(&path)
        } else {
            self.total_at_hand(&path)
        }
    }

    fn has_tag(&self, path: Path<'_>, tag: &str) -> bool {
        self.tags.has(&path(), tag)
    }

    fn leading_tag(&self, path: Path<'_>) -> Option<String> {
        self.tags.leading(&path())
    }

    fn site(&self, path: Path<'_>) -> Option<String> {
        self.origins.ask(&path())??.site.clone()
    }

    fn inside(&self, item: &Item<'_>, path: Path<'_>, key: SortKey) -> Option<u64> {
        if item.is_folder() {
            return None;
        }
        let path = path();
        if key == SortKey::Colour {
            return self.colours.number(&path);
        }
        let fact = self.insides.get(&path)?;
        match key {
            SortKey::Taken => fact.taken.map(taken_key),
            SortKey::Dimensions => fact.pixels(),
            SortKey::Duration => fact.milliseconds(),
            _ => None,
        }
    }

    fn trashed(&self, path: Path<'_>) -> Option<Trashed> {
        lock(&self.trashed).get(&path()).cloned()
    }

    fn room(&self, path: Path<'_>) -> Option<Room> {
        lock(&self.rooms).get(&path()).cloned()
    }

    fn type_name(&self, item: &Item<'_>) -> String {
        self.type_words(item, true)
    }

    fn short_type_name(&self, item: &Item<'_>) -> String {
        self.type_words(item, false)
    }

    fn is_named(&self, name: &[u8]) -> bool {
        std::str::from_utf8(name).is_ok_and(|name| self.catalogue.types().is_named(name))
    }
}
