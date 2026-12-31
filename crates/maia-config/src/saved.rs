//! What Maia remembers for the person, written in `userdata.json`: bookmarks, recent files, saved
//! views and searches, layouts.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use maia_fs::kind::Kind;
use maia_fs::look::{SaveScope, ViewSettings};
use maia_fs::smart::SmartFolder;
use serde::{Deserialize, Serialize};

use crate::commands::Command;
use crate::read;
use crate::session::Layout;
use crate::shared::{Known, Shared};
use crate::visits::Visit;

/// A folder's own view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedView {
    /// Whether the folders below it have it too.
    pub scope: SaveScope,
    /// The view.
    pub view: ViewSettings,
}

/// Recent files kept.
const RECENTS: usize = 200;
/// Folders that things were sent to kept.
const DESTINATIONS: usize = 12;
/// Commands chosen from the palette kept.
const COMMANDS: usize = 12;
/// Folders without their README kept.
const READMES: usize = 500;
/// Servers kept.
const SERVERS: usize = 20;

/// Everything Maia remembers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// Places in the sidebar, in its order.
    pub bookmarks: Vec<PathBuf>,
    /// Files opened, the newest first.
    pub recents: Vec<PathBuf>,
    /// Entries pinned in the menu.
    pub pinned_ctx: Vec<String>,
    /// Commands with a star, by id.
    pub quick: Vec<String>,
    /// Other names of commands, by id.
    pub aliases: HashMap<String, String>,
    /// Commands chosen from the palette, the newest first.
    pub recent_cmds: Vec<String>,
    /// The windows of git projects as they were left, by the project's folder.
    #[serde(deserialize_with = "read::each_named")]
    pub workspaces: HashMap<PathBuf, Layout>,
    /// Places marked with a letter.
    pub marks: BTreeMap<String, PathBuf>,
    /// Layouts saved under a name.
    #[serde(deserialize_with = "read::each_named")]
    pub layouts: BTreeMap<String, Layout>,
    /// Views saved for folders.
    #[serde(deserialize_with = "read::each_named")]
    pub views: HashMap<PathBuf, SavedView>,
    /// The view of all others.
    pub default_view: Option<ViewSettings>,
    /// Groups that are folded, by what they are called.
    pub collapsed_groups: Vec<String>,
    /// Parts of the sidebar that are folded.
    pub sidebar_collapsed: Vec<String>,
    /// Addresses connected to, the newest first, never with a password.
    pub servers: Vec<String>,
    /// Smart folders, in the sidebar's order.
    #[serde(deserialize_with = "read::each")]
    pub smart: Vec<SmartFolder>,
    /// The newest version that was started.
    pub seen_version: String,
    /// When GitHub last answered whether there is a newer version, in seconds since 1970; 0 before
    /// that was ever thought of.
    pub update_looked: u64,
    /// Tags known to be on some file.
    pub tags: Vec<String>,
    /// Folders things were copied and moved to, the newest first.
    pub destinations: Vec<PathBuf>,
    /// How often folders were gone to.
    pub visits: HashMap<PathBuf, Visit>,
    /// Items kept first in their folder.
    pub pinned: Vec<PathBuf>,
    /// Folders whose README was closed.
    pub readme_hidden: Vec<PathBuf>,
    /// Kinds of files whose facts were opened or closed below their preview.
    #[serde(deserialize_with = "read::each_named")]
    pub facts: BTreeMap<Kind, bool>,
}

/// Puts `new` first and drops what is too many.
fn put_first<T: PartialEq>(list: &mut Vec<T>, new: T, most: usize) {
    list.retain(|known| *known != new);
    list.insert(0, new);
    list.truncate(most);
}

impl Shared for Saved {
    const FILE: &str = Self::FILE;

    fn fresh() -> Self {
        Self::fresh()
    }

    fn sound(mut self) -> Self {
        self.workspaces.retain(|_, layout| layout.is_whole());
        self.layouts.retain(|_, layout| layout.is_whole());
        // Two windows together can have more than each of them keeps.
        self.recents.truncate(RECENTS);
        self.destinations.truncate(DESTINATIONS);
        self.recent_cmds.truncate(COMMANDS);
        self.servers.truncate(SERVERS);
        self.readme_hidden.truncate(READMES);
        // Early versions counted, each window by itself.
        let mut most = self.smart.iter().map(|smart| smart.id).max().unwrap_or(0);
        let mut known = HashSet::new();
        for smart in &mut self.smart {
            if !known.insert(smart.id) {
                most += 1;
                smart.id = most;
            }
        }
        self
    }

    /// Without what JSON cannot hold: paths that are no text. One of them would otherwise keep
    /// everything else from being written.
    fn writable(mut self) -> Self {
        let is_text = |path: &PathBuf| path.to_str().is_some();
        for list in [
            &mut self.bookmarks,
            &mut self.recents,
            &mut self.destinations,
            &mut self.pinned,
            &mut self.readme_hidden,
        ] {
            list.retain(is_text);
        }
        self.marks.retain(|_, path| is_text(path));
        self.views.retain(|path, _| is_text(path));
        self.visits.retain(|path, _| is_text(path));
        self.smart.retain(|smart| is_text(&smart.root));
        self.workspaces.retain(|path, _| is_text(path));
        for layout in self
            .workspaces
            .values_mut()
            .chain(self.layouts.values_mut())
        {
            *layout = layout.clone().writable();
        }
        self
    }
}

impl Saved {
    /// What a new person starts with.
    pub fn fresh() -> Self {
        let quick = [
            Command::OpenInNewTab,
            Command::ToggleFlatten,
            Command::SortNameAsc,
            Command::SortNameDesc,
            Command::SortSizeAsc,
            Command::SortSizeDesc,
            Command::ToggleInspector,
            Command::SplitRight,
            Command::SplitBottom,
            Command::NewTab,
            Command::CloseTab,
            Command::ToggleExtensions,
            Command::ToggleHidden,
            Command::ToggleSystem,
            Command::ToggleRecents,
        ];
        Self {
            quick: quick.map(|command| command.info().id.to_owned()).to_vec(),
            sidebar_collapsed: vec!["recents".into()],
            ..Self::default()
        }
    }

    /// The file it is written to, below the folder Maia has for such things.
    pub const FILE: &str = "userdata.json";

    /// Reads it.
    pub fn load(folder: &Path) -> Self {
        Known::load(folder).value
    }

    /// Whether it says what files were opened or which folders were gone to.
    pub fn has_history(&self) -> bool {
        !self.recents.is_empty() || !self.visits.is_empty()
    }

    /// The same without that.
    #[must_use]
    pub fn without_history(mut self) -> Self {
        self.recents.clear();
        self.visits.clear();
        self
    }

    /// Notes that the README of `folder` is not to be shown.
    pub fn hide_readme(&mut self, folder: &Path) {
        put_first(&mut self.readme_hidden, folder.to_path_buf(), READMES);
    }

    /// Whether the facts about a file of this kind are open below its preview. Most previews need
    /// the room themselves; the rest say little without them.
    pub fn shows_facts(&self, kind: Kind) -> bool {
        let is_usual = matches!(kind, Kind::Audio | Kind::Disk | Kind::Program | Kind::Other);
        self.facts.get(&kind).copied().unwrap_or(is_usual)
    }

    /// `path` was used just now.
    pub fn note_recent(&mut self, path: &Path) {
        put_first(&mut self.recents, path.to_path_buf(), RECENTS);
    }

    /// Something was sent to `folder`.
    pub fn note_destination(&mut self, folder: &Path) {
        put_first(&mut self.destinations, folder.to_path_buf(), DESTINATIONS);
    }

    /// `command` was chosen from the palette.
    pub fn note_command(&mut self, command: Command) {
        put_first(
            &mut self.recent_cmds,
            command.info().id.to_owned(),
            COMMANDS,
        );
    }

    /// `address` was connected to.
    pub fn note_server(&mut self, address: &str) {
        put_first(&mut self.servers, address.to_owned(), SERVERS);
    }

    /// The view of `folder` and, when it was saved for just that folder, how far it reaches.
    pub fn view_for(&self, folder: &Path) -> (ViewSettings, Option<SaveScope>) {
        let usual = || (self.default_view.clone().unwrap_or_default(), None);
        self.saved_view_for(folder).unwrap_or_else(usual)
    }

    /// The view saved for `folder`, or for the ones below a folder it is in.
    pub fn saved_view_for(&self, folder: &Path) -> Option<(ViewSettings, Option<SaveScope>)> {
        if let Some(saved) = self.views.get(folder) {
            return Some((saved.view.clone(), Some(saved.scope)));
        }
        let mut above = folder
            .ancestors()
            .skip(1)
            .filter_map(|above| self.views.get(above));
        let saved = above.find(|saved| saved.scope == SaveScope::Subfolders)?;
        Some((saved.view.clone(), None))
    }

    /// Follows something that was moved or renamed, and everything below it, wherever it is
    /// remembered.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        let follow = |path: &Path| {
            let below = path.strip_prefix(from).ok()?;
            Some(if below.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(below)
            })
        };
        let lists = [
            &mut self.bookmarks,
            &mut self.recents,
            &mut self.destinations,
            &mut self.pinned,
            &mut self.readme_hidden,
        ];
        let roots = self.smart.iter_mut().map(|smart| &mut smart.root);
        for path in lists
            .into_iter()
            .flatten()
            .chain(self.marks.values_mut())
            .chain(roots)
        {
            if let Some(new) = follow(path) {
                *path = new;
            }
        }
        move_keys(&mut self.views, follow);
        move_keys(&mut self.visits, follow);
        move_keys(&mut self.workspaces, follow);
    }
}

fn move_keys<T>(map: &mut HashMap<PathBuf, T>, follow: impl Fn(&Path) -> Option<PathBuf>) {
    let moves: Vec<(PathBuf, PathBuf)> = map
        .keys()
        .filter_map(|path| Some((path.clone(), follow(path)?)))
        .collect();
    let values: Vec<_> = moves
        .into_iter()
        .filter_map(|(from, to)| Some((to, map.remove(&from)?)))
        .collect();
    map.extend(values);
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_fs::look::SortKey;

    fn view(sort: SortKey, scope: SaveScope) -> SavedView {
        SavedView {
            scope,
            view: ViewSettings {
                sort,
                ..ViewSettings::default()
            },
        }
    }

    #[test]
    fn the_nearest_saved_view_counts() {
        let mut saved = Saved::fresh();
        saved
            .views
            .insert("/a".into(), view(SortKey::Size, SaveScope::Subfolders));
        saved
            .views
            .insert("/a/b".into(), view(SortKey::Type, SaveScope::ThisFolder));
        let of = |path: &str| {
            let (view, scope) = saved.view_for(Path::new(path));
            (view.sort, scope)
        };
        assert_eq!(of("/a"), (SortKey::Size, Some(SaveScope::Subfolders)));
        assert_eq!(of("/a/b"), (SortKey::Type, Some(SaveScope::ThisFolder)));
        assert_eq!(of("/a/b/c"), (SortKey::Size, None));
        assert_eq!(of("/b"), (SortKey::Name, None));
    }

    #[test]
    fn a_strange_name_does_not_keep_the_rest_from_being_saved() {
        let strange = PathBuf::from(maia_base::names::from_bytes(b"/\xed\xa0\x80".to_vec()));
        let mut saved = Saved::fresh();
        saved.note_recent(&strange);
        saved.note_recent(Path::new("/fine"));
        saved
            .views
            .insert(strange.clone(), view(SortKey::Name, SaveScope::ThisFolder));
        crate::visits::note(&mut saved.visits, &strange, 0);
        assert!(serde_json::to_string(&saved).is_err());
        let written = serde_json::to_string(&saved.writable()).unwrap();
        assert_eq!(
            serde_json::from_str::<Saved>(&written).unwrap().recents,
            [Path::new("/fine")]
        );
    }

    #[test]
    fn what_is_moved_is_followed() {
        let mut saved = Saved::fresh();
        saved.bookmarks = vec!["/a/b".into(), "/ab".into()];
        saved.marks.insert("x".into(), "/a".into());
        saved
            .views
            .insert("/a/b/c".into(), view(SortKey::Size, SaveScope::ThisFolder));
        saved.moved(Path::new("/a"), Path::new("/z"));
        assert_eq!(saved.bookmarks, [Path::new("/z/b"), Path::new("/ab")]);
        assert_eq!(saved.marks["x"], Path::new("/z"));
        assert!(saved.views.contains_key(Path::new("/z/b/c")) && saved.views.len() == 1);
    }

    #[test]
    fn lists_stay_short_and_the_newest_is_first() {
        let mut saved = Saved::fresh();
        for n in 0..300 {
            saved.note_recent(Path::new(&format!("/{}", n % 250)));
        }
        assert_eq!(
            (saved.recents.len(), saved.recents[0].as_path()),
            (RECENTS, Path::new("/49"))
        );
        saved.note_command(Command::Copy);
        saved.note_command(Command::Copy);
        assert_eq!(saved.recent_cmds, ["copy"]);
    }

    #[test]
    fn lists_of_two_windows_together_are_no_longer_than_one() {
        let many: Vec<PathBuf> = (0..=READMES).map(|n| format!("/{n}").into()).collect();
        let saved = Saved {
            recents: many.clone(),
            destinations: many.clone(),
            readme_hidden: many,
            ..Saved::fresh()
        };
        let saved = saved.sound();
        assert_eq!(saved.recents.len(), RECENTS);
        assert_eq!(saved.destinations.len(), DESTINATIONS);
        assert_eq!(saved.readme_hidden.len(), READMES);
    }
}
