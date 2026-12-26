//! Many files grouped by the folders they are in.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::changed::ChangedFile;

/// Up to this many files are quicker to see in a plain list.
const FEW: usize = 8;

/// A row of the grouped list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeRow {
    /// A folder, by its place in [`Tree::folder`].
    Folder(usize),
    /// A file, by its place in the list that was grouped.
    File(usize),
}

/// A heading of the grouped list. A folder that holds only one other folder is one heading with
/// it: "src/ui".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeFolder {
    /// Its path from the top.
    pub path: PathBuf,
    /// What the heading says.
    pub name: String,
    /// How many files are in it and below.
    pub files: usize,
    /// Rows below it until its end.
    rows: usize,
}

/// The files of a list by folder: folders first, then files, each by name.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    folders: Vec<TreeFolder>,
    rows: Vec<(TreeRow, u16)>,
    folded: HashSet<usize>,
}

#[derive(Default)]
struct Folder<'a> {
    folders: BTreeMap<&'a OsStr, Folder<'a>>,
    files: Vec<usize>,
}

impl Folder<'_> {
    fn count(&self) -> usize {
        self.files.len() + self.folders.values().map(Self::count).sum::<usize>()
    }
}

/// Deeper folders are one heading with the last that is not. Paths come from anywhere, and a
/// thousand folders in each other would be a thousand steps in.
const DEEPEST: usize = 64;

impl Tree {
    /// Groups `files`. `None` when there is nothing to gain: they are few, or in one folder.
    pub fn of(files: &[ChangedFile]) -> Option<Self> {
        let folder = |file: &ChangedFile| file.path.parent().map(Path::to_path_buf);
        let first = folder(files.first()?);
        if files.len() <= FEW || files.iter().all(|file| folder(file) == first) {
            return None;
        }
        let mut top = Folder::default();
        for (at, file) in files.iter().enumerate() {
            let mut into = &mut top;
            let folders = file.path.parent().into_iter().flat_map(Path::iter);
            for name in folders.take(DEEPEST) {
                into = into.folders.entry(name).or_default();
            }
            into.files.push(at);
        }
        let mut tree = Self::default();
        tree.add(top, Path::new(""), 0, files);
        Some(tree)
    }

    fn add(&mut self, folder: Folder<'_>, above: &Path, depth: u16, files: &[ChangedFile]) {
        for (name, mut inner) in folder.folders {
            let mut path = above.join(name);
            while inner.files.is_empty() && inner.folders.len() == 1 {
                let Some((name, only)) = inner.folders.pop_first() else {
                    break;
                };
                path.push(name);
                inner = only;
            }
            let (at, row) = (self.folders.len(), self.rows.len());
            let name = path.strip_prefix(above).unwrap_or(&path);
            self.folders.push(TreeFolder {
                name: name.to_string_lossy().into_owned(),
                files: inner.count(),
                rows: 0,
                path: path.clone(),
            });
            self.rows.push((TreeRow::Folder(at), depth));
            self.add(inner, &path, depth + 1, files);
            let rows = self.rows.len() - row - 1;
            if let Some(folder) = self.folders.get_mut(at) {
                folder.rows = rows;
            }
        }
        let mut own = folder.files;
        own.sort_by(|&a, &b| {
            files
                .get(a)
                .map(|f| &f.path)
                .cmp(&files.get(b).map(|f| &f.path))
        });
        self.rows
            .extend(own.into_iter().map(|at| (TreeRow::File(at), depth)));
    }

    /// A heading.
    pub fn folder(&self, at: usize) -> Option<&TreeFolder> {
        self.folders.get(at)
    }

    /// Folds a folder, or unfolds it.
    pub fn toggle(&mut self, folder: usize) {
        if !self.folded.remove(&folder) && folder < self.folders.len() {
            self.folded.insert(folder);
        }
    }

    /// Whether a folder is folded.
    pub fn is_folded(&self, folder: usize) -> bool {
        self.folded.contains(&folder)
    }

    /// The rows to show, each with how many folders it is in.
    pub fn rows(&self) -> Vec<(TreeRow, u16)> {
        let mut shown = Vec::with_capacity(self.rows.len());
        let mut at = 0;
        while let Some(&(row, depth)) = self.rows.get(at) {
            shown.push((row, depth));
            at += 1;
            if let TreeRow::Folder(folder) = row
                && self.is_folded(folder)
            {
                at += self.folder(folder).map_or(0, |folder| folder.rows);
            }
        }
        shown
    }

    /// The files in the order they are listed, those in folded folders too: the way from one to
    /// the next.
    pub fn files(&self) -> impl Iterator<Item = usize> {
        self.rows.iter().filter_map(|(row, _)| match row {
            TreeRow::File(at) => Some(*at),
            TreeRow::Folder(_) => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::MAIN_SEPARATOR;

    use super::*;
    use crate::changed::Change;

    fn files(paths: &[&str]) -> Vec<ChangedFile> {
        let file = |path: &&str| ChangedFile {
            change: Change::Modified,
            path: path.into(),
            from: None,
            lines: None,
        };
        paths.iter().map(file).collect()
    }

    const PATHS: [&str; 9] = [
        "z.txt",
        "src/ui/b.rs",
        "src/ui/a.rs",
        "src/ui/deep/er/c.rs",
        "docs/en/guide.md",
        "docs/en/index.md",
        "a.txt",
        "src/ui/d.rs",
        "src/ui/e.rs",
    ];

    fn drawn(tree: &Tree, files: &[ChangedFile]) -> Vec<String> {
        let row = |&(row, depth): &(TreeRow, u16)| {
            let name = match row {
                TreeRow::Folder(at) => {
                    let folder = tree.folder(at).unwrap();
                    format!("{}/ {}", folder.name, folder.files)
                }
                TreeRow::File(at) => files[at].shown(),
            };
            let name = name.replace(MAIN_SEPARATOR, "/");
            format!("{}{name}", "  ".repeat(depth.into()))
        };
        tree.rows().iter().map(row).collect()
    }

    #[test]
    fn folders_come_first_and_lone_ones_are_joined() {
        let files = files(&PATHS);
        let mut tree = Tree::of(&files).unwrap();
        let all = [
            "docs/en/ 2",
            "  docs/en/guide.md",
            "  docs/en/index.md",
            "src/ui/ 5",
            "  deep/er/ 1",
            "    src/ui/deep/er/c.rs",
            "  src/ui/a.rs",
            "  src/ui/b.rs",
            "  src/ui/d.rs",
            "  src/ui/e.rs",
            "a.txt",
            "z.txt",
        ];
        assert_eq!(drawn(&tree, &files), all);
        assert_eq!(tree.folder(2).unwrap().path, Path::new("src/ui/deep/er"));
        tree.toggle(1);
        assert_eq!(drawn(&tree, &files), [&all[..4], &all[10..]].concat());
        assert_eq!(tree.files().count(), 9, "folded ones too");
        tree.toggle(1);
        assert_eq!(drawn(&tree, &files), all);
    }

    #[test]
    fn few_files_or_one_folder_stay_a_list() {
        assert!(Tree::of(&files(&PATHS[..8])).is_none());
        let one: Vec<String> = (0..20).map(|n| format!("src/{n}.rs")).collect();
        let one: Vec<&str> = one.iter().map(String::as_str).collect();
        assert!(Tree::of(&files(&one)).is_none());
        assert!(Tree::of(&[]).is_none());
    }

    #[test]
    fn a_path_of_a_thousand_folders_is_no_trouble() {
        let mut paths = PATHS.map(str::to_owned).to_vec();
        for n in 0..3 {
            paths.push(format!("{}x{n}", format!("d{n}/x.txt/").repeat(2000)));
        }
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let files = files(&paths);
        assert_eq!(Tree::of(&files).unwrap().files().count(), 12);
    }
}
