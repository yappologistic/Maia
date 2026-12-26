//! Picking a folder for "Copy to" and "Move to": which can be offered, why one is refused, and
//! those chosen last.

use std::path::{Path, PathBuf};

use maia_base::paths;

/// Folders remembered, newest first: enough for a week of sorting into the same few, and few
/// enough to be seen at once.
pub const REMEMBERED: usize = 8;

/// Whether `path` is a trash folder or in one, by its name alone: `trash` is the person's own.
/// Things go there by Move to Trash, which keeps where they came from.
pub fn is_trash(path: &Path, trash: &Path) -> bool {
    let named = |folder: &Path| {
        let name = folder.file_name().unwrap_or_default().as_encoded_bytes();
        name == b".Trash" || name.starts_with(b".Trash-")
    };
    path.ancestors().any(|above| above == trash || named(above))
}

/// Why `sources` cannot be put into the folder `into`, or `None` when they can. `trash` is the
/// person's own. This reads the disk, so it is for when a folder was chosen.
pub fn refusal(sources: &[PathBuf], into: &Path, moving: bool, trash: &Path) -> Option<String> {
    if !into.is_absolute() {
        return Some("Pick a folder".into());
    }
    if is_trash(into, trash) {
        return Some("Not into the trash: Move to Trash puts things there".into());
    }
    if !into.is_dir() {
        let mut above = into.ancestors().skip_while(|above| !above.exists());
        return Some(
            if above
                .next()
                .is_some_and(|there| there.is_file() && crate::archive::is_archive(there))
            {
                "Archives are read-only: pick a folder outside it".into()
            } else {
                format!("No folder at {}", paths::short(into))
            },
        );
    }
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let into = real(into);
    // A link to a folder goes as a link; only a folder itself can't go inside itself.
    let holds = |source: &PathBuf| {
        std::fs::symlink_metadata(source).is_ok_and(|about| about.is_dir())
            && into.starts_with(real(source))
    };
    if sources.iter().any(holds) {
        return Some("A folder can't go inside itself".into());
    }
    let there = |source: &PathBuf| source.parent().is_some_and(|folder| real(folder) == into);
    (moving && sources.iter().all(there)).then(|| "Already in that folder".into())
}

/// Puts `folder` at the front of the folders remembered.
pub fn remember(folders: &mut Vec<PathBuf>, folder: &Path) {
    folders.retain(|known| known != folder);
    folders.insert(0, folder.to_path_buf());
    folders.truncate(REMEMBERED);
}

#[cfg(test)]
mod tests {
    use maia_testkit::link;

    use super::*;
    use crate::fixture::Fixture;

    #[test]
    fn a_folder_that_makes_no_sense_is_refused_with_why() {
        let f = Fixture::new("destination");
        f.write("box/inner/x.txt", "x");
        f.write("f.txt", "f");
        f.write("bundle.zip", "PK");
        if !link(f.path("box"), &f.path("link")) {
            return;
        }
        let trash = f.path("Trash");
        let why = |sources: &[&str], into: &str, moving| {
            let sources: Vec<PathBuf> = sources.iter().map(|name| f.path(name)).collect();
            refusal(&sources, &f.path(into), moving, &trash).unwrap_or_default()
        };
        let itself = "A folder can't go inside itself";
        assert_eq!(why(&["box"], "box", false), itself);
        assert_eq!(why(&["box"], "box/inner", true), itself);
        assert_eq!(why(&["box"], "link/inner", false), itself);
        assert_eq!(
            why(&["link"], "box", true),
            "",
            "the link goes, not the folder"
        );
        assert!(why(&["box"], "bundle.zip/docs", false).starts_with("Archives are read-only"));
        assert!(why(&["box"], "nowhere", false).starts_with("No folder at "));
        assert!(why(&["box"], "f.txt", false).starts_with("No folder at "));
        assert!(why(&["f.txt"], "Trash/files", true).contains("Move to Trash"));
        assert!(why(&["f.txt"], "stick/.Trash-1000/files", false).contains("Move to Trash"));
        assert_eq!(why(&["f.txt"], "", true), "Already in that folder");
        assert_eq!(why(&["f.txt", "box/inner/x.txt"], "", true), "");
        assert_eq!(why(&["f.txt"], "", false), "", "a second one beside it");
        assert!(refusal(&[], Path::new("maia:computer"), false, &trash).is_some());
    }

    #[test]
    fn a_few_are_remembered() {
        let mut folders = Vec::new();
        for n in 0..12 {
            remember(&mut folders, Path::new(&format!("/d/{n}")));
        }
        remember(&mut folders, Path::new("/d/5"));
        let expected = [5, 11, 10, 9, 8, 7, 6, 4].map(|n| PathBuf::from(format!("/d/{n}")));
        assert_eq!(folders, expected);
    }
}
