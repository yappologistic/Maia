//! What the icons of files and folders are called.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::files;

/// Names to try for one icon, the most fitting first. An absolute path is a file of its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IconNames(pub(super) Arc<[String]>);

impl IconNames {
    /// One name, or an absolute path, such as an application's entry gives.
    pub fn one(name: &str) -> Self {
        Self([name.to_owned()].into())
    }

    /// For a file of this type, such as `image/png`.
    pub fn of_file(mime: &str, executable: bool, generic: &GenericNames) -> Self {
        let mut names = vec![mime.replace('/', "-")];
        names.extend(generic.0.get(mime).cloned());
        let top = mime.split('/').next().unwrap_or_default();
        if executable && !matches!(top, "image" | "audio" | "video" | "text") {
            names.push("application-x-executable".to_owned());
        }
        if matches!(
            top,
            "image" | "audio" | "video" | "text" | "font" | "application"
        ) {
            names.push(format!("{top}-x-generic"));
        }
        names.extend(["text-x-generic", "unknown"].map(str::to_owned));
        Self(names.into())
    }

    /// For the folder at `path`. `special` are the folders with icons of their own, see
    /// [`special_folders`].
    pub fn of_folder(path: &Path, link: bool, special: &[(PathBuf, &str)]) -> Self {
        let own = special.iter().find(|(known, _)| known == path);
        let mut names: Vec<String> = own
            .map(|(_, name)| (*name).to_owned())
            .into_iter()
            .collect();
        if link {
            names.push("folder-link".to_owned());
        }
        names.push("folder".to_owned());
        Self(names.into())
    }
}

/// What the desktop's database of file types calls the icon of a whole family of types, such as
/// `x-office-document`.
#[derive(Clone, Debug, Default)]
pub struct GenericNames(HashMap<String, String>);

impl GenericNames {
    /// Reads them from the folders of data, the most important first. Blocks.
    pub fn read(data: &[PathBuf]) -> Self {
        // A few tens of kilobytes everywhere.
        const LARGEST: u64 = 4 << 20;
        let mut names = HashMap::new();
        for folder in data {
            let bytes = files::read_start(&folder.join("mime/generic-icons"), LARGEST);
            for line in String::from_utf8_lossy(&bytes.unwrap_or_default()).lines() {
                if let Some((mime, name)) = line.split_once(':') {
                    names
                        .entry(mime.to_owned())
                        .or_insert_with(|| name.trim().to_owned());
                }
            }
        }
        Self(names)
    }
}

/// The folders of the person that have icons of their own: the home folder, the trash, and
/// those that `user-dirs.dirs` in the folder of settings names. Blocks.
pub fn special_folders(home: &Path, config: &Path, trash: PathBuf) -> Vec<(PathBuf, &'static str)> {
    const NAMES: [(&str, &str); 8] = [
        ("XDG_DESKTOP_DIR", "user-desktop"),
        ("XDG_DOWNLOAD_DIR", "folder-download"),
        ("XDG_DOCUMENTS_DIR", "folder-documents"),
        ("XDG_MUSIC_DIR", "folder-music"),
        ("XDG_PICTURES_DIR", "folder-pictures"),
        ("XDG_VIDEOS_DIR", "folder-videos"),
        ("XDG_TEMPLATES_DIR", "folder-templates"),
        ("XDG_PUBLICSHARE_DIR", "folder-publicshare"),
    ];
    // Home first: a folder that is turned off is said to be there.
    let mut special = vec![(home.to_owned(), "user-home"), (trash, "user-trash")];
    let bytes = files::read_start(&config.join("user-dirs.dirs"), 64 << 10).unwrap_or_default();
    for line in String::from_utf8_lossy(&bytes).lines() {
        let Some((variable, value)) = line.trim().split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        let folder = match value.strip_prefix("$HOME") {
            Some(below) => home.join(below.trim_start_matches('/')),
            None => PathBuf::from(value),
        };
        if let Some((_, icon)) = NAMES.iter().find(|(known, _)| *known == variable.trim())
            && folder.is_absolute()
        {
            special.push((folder, icon));
        }
    }
    special
}
