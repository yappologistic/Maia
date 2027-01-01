//! What the icons of files and folders are called.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use maia_base::files;
use maia_base::paths::Known;

/// Names to try for one icon, the most fitting first. An absolute path is a file of its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IconNames(pub(super) Arc<[String]>);

/// What a system that has icons of its own is asked for one of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SystemIcon {
    /// Any folder.
    Folder,
    /// A folder with this ending, like [`SystemIcon::Package`], and a colour label, by its place
    /// among red, orange, yellow, green, blue, purple and gray.
    Labelled(String, usize),
    /// A folder everybody has, such as the one for downloads.
    Place(Known),
    /// A folder with this ending, in small letters. Some systems show such a one as one thing.
    Package(String),
    /// Any file with this ending, without the dot and in small letters.
    Kind(String),
    /// A program without an ending.
    Program,
    /// What brings its own, such as a program, a shortcut or a folder that was given one, as it was
    /// at this time.
    Own(PathBuf, Option<SystemTime>),
    /// What lies over the icon of something that leads elsewhere, as large as that.
    Link,
    /// A drive.
    Drive(DriveIcon),
    /// The computer itself, where its drives are.
    Computer,
    /// The trash.
    Bin,
}

/// What a drive is, as far as an icon says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DriveIcon {
    /// It stays in the computer.
    Fixed,
    /// It can be taken out.
    Removable,
    /// Another computer has it.
    Network,
}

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
/// those everybody has. `config` is the folder of all programs' settings. Blocks.
pub fn special_folders(home: &Path, config: &Path, trash: PathBuf) -> Vec<(PathBuf, &'static str)> {
    let icon = |known| match known {
        Known::Desktop => "user-desktop",
        Known::Downloads => "folder-download",
        Known::Documents => "folder-documents",
        Known::Music => "folder-music",
        Known::Pictures => "folder-pictures",
        Known::Videos => "folder-videos",
        Known::Templates => "folder-templates",
        Known::Public => "folder-publicshare",
    };
    let all = Known::ALL.into_iter();
    let known = all.filter_map(|known| Some((known.of(home, config)?, icon(known))));
    [(home.to_owned(), "user-home"), (trash, "user-trash")]
        .into_iter()
        .chain(known)
        .collect()
}
