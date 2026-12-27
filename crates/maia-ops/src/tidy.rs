//! Sorting a folder's loose files into folders by kind, or its photos and videos into one for
//! each month. Every move is shown before anything happens; then they run as one
//! [`Task::Sort`], which Undo takes back whole. Folders, links, hidden files and files of no
//! known kind stay where they are.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::names::{extension_at, natural};
use maia_base::work::split;
use maia_base::{say, time};

use crate::archive::{is_archive, is_single};
use crate::job::{Task, name_of};

/// What files are sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// Pictures, documents, music and so on.
    Kind,
    /// Photos and videos by the month they were taken in.
    Month,
}

/// The folder a file of this name goes to when it is sorted by kind.
pub fn kind_folder(name: &OsStr) -> Option<&'static str> {
    let as_name = name;
    let name = name.as_encoded_bytes().to_ascii_lowercase();
    let ending = name.get(extension_at(&name)..).unwrap_or_default();
    // Packages first: many are archives too. A comic is one as well, but it is read, not
    // unpacked.
    match ending {
        b"deb" | b"rpm" | b"appimage" | b"flatpakref" | b"flatpakrepo" | b"flatpak" | b"snap"
        | b"exe" | b"msi" | b"dmg" | b"pkg" => return Some("Installers"),
        b"cbz" | b"cbr" | b"epub" | b"mobi" | b"azw3" | b"fb2" => return Some("Documents"),
        b"" => return None,
        _ => {}
    }
    if is_archive(as_name) || is_single(as_name) {
        let package = memchr::memmem::find(&name, b".pkg.tar.").is_some();
        return Some(if package { "Installers" } else { "Archives" });
    }
    Some(match ending {
        b"jpg" | b"jpeg" | b"jpe" | b"png" | b"gif" | b"webp" | b"heic" | b"heif" | b"avif"
        | b"bmp" | b"tif" | b"tiff" | b"svg" | b"raw" | b"dng" | b"cr2" | b"cr3" | b"nef"
        | b"arw" | b"orf" | b"rw2" | b"raf" | b"jxl" => "Pictures",
        b"pdf" | b"doc" | b"docx" | b"odt" | b"rtf" | b"txt" | b"md" | b"xls" | b"xlsx"
        | b"ods" | b"csv" | b"ppt" | b"pptx" | b"odp" | b"pages" | b"numbers" | b"key"
        | b"djvu" => "Documents",
        b"mp3" | b"flac" | b"ogg" | b"oga" | b"opus" | b"m4a" | b"aac" | b"wav" | b"wma"
        | b"aiff" | b"aif" | b"mid" | b"midi" => "Music",
        b"mp4" | b"mkv" | b"webm" | b"mov" | b"avi" | b"m4v" | b"wmv" | b"flv" | b"mpg"
        | b"mpeg" | b"3gp" | b"mts" => "Videos",
        _ => return None,
    })
}

/// "2024/2024-06": a month's folder still says which one it is when it turns up on its own.
fn month_folder((year, month): (i32, u32)) -> String {
    format!("{year}/{year}-{month:02}")
}

/// A file to be moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    /// The file.
    pub file: PathBuf,
    /// The folder it goes into, below the one that is tidied.
    pub into: String,
    /// The month is not known from the photo itself; it is when the file was last changed.
    pub guessed: bool,
}

/// What tidying a folder would do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plans {
    folder: PathBuf,
    kind: Vec<Move>,
    month: Vec<Move>,
}

impl Plans {
    /// Looks through `folder`. `taken` reads the year and month in which a photo was taken, on
    /// several threads. Blocks, for as long as reading a little of each photo takes.
    ///
    /// # Errors
    ///
    /// When the folder can't be read.
    pub fn of(
        folder: &Path,
        taken: impl Fn(&Path) -> Option<(i32, u32)> + Sync,
    ) -> io::Result<Self> {
        let mut files = files_in(folder)?;
        files.sort_unstable_by(|a, b| natural(a.0.as_encoded_bytes(), b.0.as_encoded_bytes()));
        // One that is called Pictures already keeps its pictures.
        let own = folder.file_name().unwrap_or_default();
        let mut plans = Self {
            folder: folder.to_path_buf(),
            ..Self::default()
        };
        let mut photos = Vec::new();
        for (name, changed) in files {
            let Some(kind) = kind_folder(&name) else {
                continue;
            };
            let file = folder.join(name);
            if matches!(kind, "Pictures" | "Videos") {
                photos.push((file.clone(), changed));
            }
            if !own.eq_ignore_ascii_case(kind) {
                plans.kind.push(Move {
                    file,
                    into: kind.to_owned(),
                    guessed: false,
                });
            }
        }
        let month = |(file, changed): &(PathBuf, i64)| {
            // A camera without a clock says year 0.
            let real = |&(year, month): &(i32, u32)| {
                (1800..=9999).contains(&year) && (1..=12).contains(&month)
            };
            let taken = taken(file).filter(real);
            let changed = || {
                let day = time::local(*changed);
                (day.year, day.month)
            };
            Move {
                file: file.clone(),
                into: month_folder(taken.unwrap_or_else(changed)),
                guessed: taken.is_none(),
            }
        };
        let count = u32::try_from(photos.len()).unwrap_or(u32::MAX);
        let stretch = |numbers: std::ops::Range<u32>| -> Vec<Move> {
            let numbers = numbers.start as usize..numbers.end as usize;
            photos
                .get(numbers)
                .unwrap_or_default()
                .iter()
                .map(month)
                .collect()
        };
        plans.month = split(count, 16, stretch).concat();
        Ok(plans)
    }

    /// The moves, in the order of the names.
    pub fn moves(&self, by: By) -> &[Move] {
        match by {
            By::Kind => &self.kind,
            By::Month => &self.month,
        }
    }

    /// "12 files into 3 folders", or that there is nothing to do.
    pub fn status(&self, by: By) -> String {
        let moves = self.moves(by);
        let folders: HashSet<&str> = moves.iter().map(|to| &*to.into).collect();
        match by {
            By::Kind if moves.is_empty() => "Nothing here to sort by kind".to_owned(),
            By::Month if moves.is_empty() => "No photos or videos here".to_owned(),
            _ => {
                let files = say::count(moves.len(), "file", "files");
                let folders = say::count(folders.len(), "folder", "folders");
                format!("{files} into {folders}")
            }
        }
    }

    /// What does it; `None` when there is nothing to do.
    pub fn task(&self, by: By) -> Option<Task> {
        let into = |to: &Move| (to.file.clone(), self.folder.join(&to.into));
        let moves: Vec<_> = self.moves(by).iter().map(into).collect();
        let what = name_of(&self.folder);
        (!moves.is_empty()).then_some(Task::Sort { moves, what })
    }
}

/// The files of a folder that may be moved, and when each was changed.
fn files_in(folder: &Path) -> io::Result<Vec<(OsString, i64)>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.as_encoded_bytes().starts_with(b".") {
            continue;
        }
        // One that is gone by now is no reason to give up.
        let Ok(about) = entry.metadata() else {
            continue;
        };
        if about.is_file() {
            files.push((name, about.modified().map_or(0, time::seconds)));
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Fixture;
    use crate::undo::Stack;

    #[test]
    fn a_name_says_its_kind() {
        for (name, kind) in [
            ("setup.deb", Some("Installers")),
            ("Game.AppImage", Some("Installers")),
            ("yay-12.4-1-x86_64.pkg.tar.zst", Some("Installers")),
            ("photos.tar.gz", Some("Archives")),
            ("a.ZIP", Some("Archives")),
            ("notes.txt.gz", Some("Archives")),
            ("IMG_1.JPG", Some("Pictures")),
            ("report.pdf", Some("Documents")),
            ("Harbour.cbz", Some("Documents")),
            ("song.flac", Some("Music")),
            ("clip.MOV", Some("Videos")),
            ("main.rs", None),
            ("README", None),
            (".zip", None),
        ] {
            assert_eq!(kind_folder(OsStr::new(name)), kind, "{name}");
        }
    }

    fn moves(plans: &Plans, by: By) -> Vec<(String, &str, bool)> {
        let moves = plans.moves(by).iter();
        moves
            .map(|to| (name_of(&to.file), &*to.into, to.guessed))
            .collect()
    }

    #[test]
    fn a_folder_is_sorted_and_put_back() {
        let f = Fixture::new("tidy");
        let day = time::from_local(2025, 5, 20, 12, 0, 0).unwrap();
        for name in [
            "trip.jpg",
            "clip 10.mp4",
            "clip 9.mp4",
            "bad.png",
            "a.pdf",
            "main.rs",
            ".x.png",
        ] {
            let path = f.write(&format!("Downloads/{name}"), name);
            let file = fs::File::options().write(true).open(path).unwrap();
            file.set_modified(time::from_seconds(day)).unwrap();
        }
        f.write("Downloads/folder.zip/x", "x");
        f.write("Downloads/Videos/clip 9.mp4", "was here");
        // It has no kind of its own, so it stays; one that cannot be made is not there to stay.
        maia_testkit::link("trip.jpg", &f.path("Downloads/link.jpg"));
        let folder = f.path("Downloads");
        let taken = |path: &Path| match &*name_of(path) {
            "trip.jpg" => Some((2022, 3)),
            "bad.png" => Some((0, 0)),
            _ => None,
        };
        let plans = Plans::of(&folder, taken).unwrap();
        let kinds = moves(&plans, By::Kind);
        let expected = [
            ("a.pdf", "Documents"),
            ("bad.png", "Pictures"),
            ("clip 9.mp4", "Videos"),
            ("clip 10.mp4", "Videos"),
            ("trip.jpg", "Pictures"),
        ];
        assert_eq!(
            kinds,
            expected.map(|(name, into)| (name.to_owned(), into, false))
        );
        let months = moves(&plans, By::Month);
        assert_eq!(months[0], ("bad.png".to_owned(), "2025/2025-05", true));
        assert_eq!(months[3], ("trip.jpg".to_owned(), "2022/2022-03", false));
        assert_eq!(plans.status(By::Kind), "5 files into 3 folders");
        let before = f.tree();
        for by in [By::Kind, By::Month] {
            let mut stack = Stack::default();
            let task = plans.task(by).unwrap();
            assert_eq!(task.label().doing(), "Tidying Downloads");
            f.done(task, &mut stack);
            if by == By::Kind {
                assert_eq!(f.read("Downloads/Videos/clip 9 (1).mp4"), "clip 9.mp4");
                assert_eq!(f.read("Downloads/Videos/clip 9.mp4"), "was here");
            } else {
                assert!(f.path("Downloads/2022/2022-03/trip.jpg").exists());
            }
            f.undo(&mut stack);
            assert_eq!(f.tree(), before, "the folders it made are gone too");
        }
    }

    #[test]
    fn a_folder_of_one_kind_keeps_it() {
        let f = Fixture::new("own-kind");
        f.write("pictures/a.png", "");
        let plans = Plans::of(&f.path("pictures"), |_| None).unwrap();
        assert_eq!(plans.status(By::Kind), "Nothing here to sort by kind");
        assert!(plans.task(By::Kind).is_none() && plans.task(By::Month).is_some());
        f.folder("empty");
        let plans = Plans::of(&f.path("empty"), |_| None).unwrap();
        assert_eq!(plans.status(By::Month), "No photos or videos here");
        assert!(Plans::of(&f.path("gone"), |_| None).is_err());
    }
}
