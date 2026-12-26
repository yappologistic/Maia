//! Smart folders: searches that are kept. Each is a folder to look in and a query in the filter's
//! language. Opening one searches again, so it is never out of date.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::paths;
use serde::{Deserialize, Serialize};

use crate::facts::{self, Facts, Nothing};
use crate::fuzzy::Scratch;
use crate::gather::Choose;
use crate::listing::{About, Item, Lone};
use crate::look::{GroupBy, SortKey, ViewSettings};
use crate::query::{Filter, Search, With, parse};
use crate::tags::{self, Tags};
use crate::walk::Folder;
use maia_base::people;

/// A search that is kept, as it is written in the person's data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SmartFolder {
    /// Its number; saved ones count up from 1.
    pub id: u64,
    /// What it is called.
    pub name: String,
    /// The folder to look in.
    pub root: PathBuf,
    /// What to find, as typed in the filter: `invoice type:pdfs modified<30d`.
    pub query: String,
    // What early versions kept instead of a query. Still read, and searched as the query it
    // amounts to; saving one writes it as that.
    /// Part of the name, or a pattern for the whole.
    pub name_has: String,
    /// Any of these kinds.
    pub kinds: Vec<String>,
    /// Changed within this many days.
    pub days: Option<u32>,
    /// Bigger than this many bytes.
    pub bigger: Option<u64>,
    /// A tag, whose files and folders are shown whatever else is asked.
    pub tag: String,
}

/// The number of the Timeline, which is always there.
pub const TIMELINE: u64 = u64::MAX;
/// How far back the Timeline looks.
const TIMELINE_DAYS: u32 = 31;
/// Numbers of tags' views have these bits set, above any that are counted up to.
const TAG_IDS: u64 = 0xFFFE << 48;

/// The kinds early smart folders could ask for.
const KINDS: [&str; 7] = [
    "pictures",
    "documents",
    "pdfs",
    "videos",
    "music",
    "archives",
    "code",
];

/// Every file changed in the last month in the home folder.
pub fn timeline() -> SmartFolder {
    SmartFolder {
        id: TIMELINE,
        name: "Timeline".into(),
        root: paths::home(),
        days: Some(TIMELINE_DAYS),
        ..SmartFolder::default()
    }
}

/// The Timeline's look: the newest first, by day.
pub fn timeline_view(view: ViewSettings) -> ViewSettings {
    ViewSettings {
        sort: SortKey::Modified,
        desc: true,
        group: GroupBy::Modified,
        ..view
    }
}

/// The number of a tag's view: the same each time, so that a saved session finds it again.
pub fn tag_id(tag: &str) -> u64 {
    // FNV-1a.
    let hash = tag
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    TAG_IDS | hash & 0xFFFF_FFFF_FFFF
}

/// Every file and folder in the home folder with this tag.
pub fn tag_view(tag: &str) -> SmartFolder {
    SmartFolder {
        id: tag_id(tag),
        name: tag.to_owned(),
        root: paths::home(),
        tag: tag.to_owned(),
        ..SmartFolder::default()
    }
}

/// A number for one that is new. It is random: two windows may each make one at the same time.
pub fn fresh_id() -> u64 {
    let random = RandomState::new().build_hasher().finish();
    // Below those of tags' views, with room to count on, and never 0.
    random >> 20 | 1
}

/// The one numbered `id` among those saved, the known tags' views and the Timeline.
pub fn by_id(saved: &[SmartFolder], tags: &[String], id: u64) -> Option<SmartFolder> {
    if id == TIMELINE {
        return Some(timeline());
    }
    if id & (0xFFFF << 48) == TAG_IDS {
        return tags
            .iter()
            .find(|tag| tag_id(tag) == id)
            .map(|tag| tag_view(tag));
    }
    saved.iter().find(|smart| smart.id == id).cloned()
}

impl SmartFolder {
    /// The query it searches for: its own, after what an early version kept.
    pub fn query_text(&self) -> String {
        let mut parts = Vec::new();
        let has = self.name_has.trim().replace('"', "");
        if has.contains(|c: char| c.is_whitespace() || "|()".contains(c)) {
            parts.push(format!("name:\"{has}\""));
        } else if !has.is_empty() {
            parts.push(format!("name:{has}"));
        }
        // One that a later version added is left out.
        let known = |kind: &&str| KINDS.contains(kind);
        let kinds: Vec<&str> = self
            .kinds
            .iter()
            .map(String::as_str)
            .filter(known)
            .collect();
        if !kinds.is_empty() {
            parts.push(format!("type:{}", kinds.join(",")));
        }
        parts.extend(self.days.map(|days| format!("modified<{days}d")));
        parts.extend(self.bigger.map(|bytes| {
            let units = [
                (1_000_000_000_000, "T"),
                (1_000_000_000, "G"),
                (1_000_000, "M"),
                (1_000, "K"),
            ];
            let whole = |unit: &(u64, &str)| bytes >= unit.0 && bytes.is_multiple_of(unit.0);
            let (unit, letter) = units.into_iter().find(whole).unwrap_or((1, ""));
            format!("size>{}{letter}", bytes / unit)
        }));
        let query = self.query.trim();
        let either = query.contains('|') || query.split_whitespace().any(|word| word == "OR");
        if !parts.is_empty() && either {
            // Its alternatives stay together.
            parts.push(format!("({query})"));
        } else if !query.is_empty() {
            parts.push(query.to_owned());
        }
        parts.join(" ")
    }

    /// The folder and the query in one line.
    pub fn summary(&self) -> String {
        let (query, root) = (self.query_text(), paths::short(&self.root));
        if query.is_empty() {
            root
        } else {
            format!("{root} · “{query}”")
        }
    }

    /// One that finds what `filter` does in `folder`, named after the words in it.
    pub fn from_filter(folder: &Path, filter: &str, now: i64) -> Self {
        let words = parse(filter, now, &people::numbers).words;
        let folder_name = || {
            folder
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        };
        let name = Some(words.trim().to_owned()).filter(|words| !words.is_empty());
        Self {
            name: name.or_else(folder_name).unwrap_or_else(|| "Search".into()),
            root: folder.to_path_buf(),
            query: filter.trim().to_owned(),
            ..Self::default()
        }
    }
}

/// Folders a search leaves alone, by what they are called and what is beside them: build output,
/// installed packages.
pub type Skip = Arc<dyn Fn(&Folder<'_>, usize) -> bool + Send + Sync>;

/// Finds what a smart folder looks for.
pub struct Finder {
    what: What,
    root: PathBuf,
    skip: Skip,
}

enum What {
    /// Files that match a query.
    Query(Filter, Reading),
    /// Files and folders with a tag.
    Tag(String, Arc<Tags>),
}

/// Reads tags off the files, being on a worker, and asks someone else about types.
struct Reading(Arc<dyn Facts>);

impl Facts for Reading {
    fn has_tag(&self, path: facts::Path<'_>, tag: &str) -> bool {
        tags::read(&path())
            .iter()
            .any(|known| known.eq_ignore_ascii_case(tag))
    }

    fn type_name(&self, item: &Item<'_>) -> String {
        self.0.type_name(item)
    }

    fn is_named(&self, name: &[u8]) -> bool {
        self.0.is_named(name)
    }
}

impl Finder {
    /// Looks for `smart` as of `now`.
    pub fn new(
        smart: &SmartFolder,
        facts: Arc<dyn Facts>,
        tags: Arc<Tags>,
        skip: Skip,
        now: i64,
    ) -> Self {
        let what = if smart.tag.is_empty() {
            What::Query(
                parse(&smart.query_text(), now, &people::numbers),
                Reading(facts),
            )
        } else {
            What::Tag(smart.tag.clone(), tags)
        };
        Self {
            what,
            root: smart.root.clone(),
            skip,
        }
    }

    fn fits(&self, name: &[u8], about: &About, folder: &Folder<'_>, only_names: bool) -> bool {
        let What::Query(filter, facts) = &self.what else {
            return true;
        };
        let lone = Lone::new(name, about, folder.below_root());
        let facts: &dyn Facts = if only_names { &Nothing } else { facts };
        let with = With {
            root: &self.root,
            facts,
            search: Search::NameAndPath,
            only_names,
        };
        filter
            .score(&lone.item(), &with, &mut Scratch::default())
            .is_some()
    }
}

impl Choose for Finder {
    fn enter(&self, folder: &Folder<'_>, index: usize) -> bool {
        !folder.names.hidden(index) && !(self.skip)(folder, index)
    }

    fn may(&self, folder: &Folder<'_>, index: usize) -> bool {
        use maia_base::folder::Kind;
        if folder.names.hidden(index) {
            return false;
        }
        match &self.what {
            What::Tag(..) => true,
            What::Query(..) => {
                folder.names.what(index) == Kind::File
                    && self.fits(
                        folder.names.name(index),
                        &About::made_up(false, 0, None),
                        folder,
                        true,
                    )
            }
        }
    }

    fn want(&self, name: &[u8], about: &About, folder: &Folder<'_>) -> bool {
        let What::Tag(tag, store) = &self.what else {
            return self.fits(name, about, folder, false);
        };
        let path = Lone::new(name, about, folder.below_root())
            .item()
            .path(&self.root);
        let tags = tags::read(&path);
        let has = tags.iter().any(|known| known.eq_ignore_ascii_case(tag));
        if !tags.is_empty() {
            store.learn(&path, tags);
        }
        has
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gather::{Gather, Piece};
    use crate::listing::Listing;
    use crate::walk::Options;
    use maia_base::Wake;
    use std::fs;

    #[test]
    fn what_early_versions_kept_reads_as_a_query() {
        let smart = SmartFolder {
            name_has: "tax (old)".into(),
            kinds: vec!["pdfs".into(), "holograms".into()],
            days: Some(7),
            bigger: Some(1_500_000),
            query: "a | b".into(),
            ..SmartFolder::default()
        };
        assert_eq!(
            smart.query_text(),
            "name:\"tax (old)\" type:pdfs modified<7d size>1500K (a | b)"
        );
        let kept: SmartFolder = serde_json::from_str(r#"{"id":3,"name":"x","root":"/r"}"#).unwrap();
        assert_eq!((kept.id, kept.query_text()), (3, String::new()));
    }

    #[test]
    fn every_kind_is_found_by_its_number() {
        let tags = ["Work".to_owned()];
        let saved = [SmartFolder {
            id: 1,
            ..SmartFolder::default()
        }];
        assert_eq!(by_id(&saved, &tags, 1), Some(saved[0].clone()));
        assert_eq!(by_id(&saved, &tags, tag_id("work")).unwrap().tag, "Work");
        assert_eq!(
            by_id(&saved, &tags, TIMELINE).unwrap().days,
            Some(TIMELINE_DAYS)
        );
        assert_eq!(by_id(&saved, &[], tag_id("work")), None);
    }

    #[test]
    fn a_filter_becomes_one() {
        let smart = SmartFolder::from_filter(Path::new("/r/docs"), " tax size>1M ", 0);
        assert_eq!(
            (smart.name.as_str(), smart.query.as_str()),
            ("tax", "tax size>1M")
        );
        assert_eq!(
            SmartFolder::from_filter(Path::new("/r/docs"), "size>1M", 0).name,
            "docs"
        );
    }

    #[test]
    fn it_finds_files_and_leaves_build_output_alone() {
        let folder = maia_testkit::TempFolder::new();
        let root = folder.path().to_path_buf();
        for name in ["a", "target", ".git"] {
            fs::create_dir_all(root.join(name)).unwrap();
            fs::write(root.join(name).join("tax.pdf"), "1234").unwrap();
            fs::write(root.join(name).join("tax.txt"), "").unwrap();
        }
        maia_testkit::hide(&root.join(".git"));
        let smart = SmartFolder {
            root: root.clone(),
            query: "tax size>3".into(),
            ..SmartFolder::default()
        };
        let skip: Skip = Arc::new(|folder, index| folder.names.name(index) == b"target");
        let store = Arc::new(Tags::new(Wake::none()));
        let finder = Finder::new(&smart, Arc::new(Nothing), store, skip, 0);
        let options = Options {
            hidden: false,
            other_disks: false,
            threads: 2,
        };
        let mut gather = Gather::below(root.clone(), options, finder, Wake::none());
        let mut listing = Listing::new(&root);
        while !gather.is_done() {
            if let Some(Piece::Part(batch)) = gather.take() {
                listing.push(batch);
            }
        }
        let mut found = Vec::new();
        listing.each(0..listing.end(), |_, item| {
            found.push(item.path(Path::new("")));
        });
        assert_eq!(found, [Path::new("a").join("tax.pdf")]);
    }
}
