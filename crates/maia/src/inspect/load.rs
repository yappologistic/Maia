//! Reading a file for its preview, on another thread.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::files::{self, read_start};
use maia_base::work::Cancel;
use maia_base::{Wake, say};
use maia_desktop::mime::Catalogue;
use maia_git::Repository;
use maia_media::preview::{Means, Preview, Subject as File};
use maia_media::{books, font};
use maia_ops::archive::{Archives, Lock, is_archive, is_single, split};
use maia_text::database::{Database, is_database, is_database_name};
use maia_text::large::View;
use maia_text::preview::{self, Body, Shape};

use super::base::Base;
use super::book::Book;
use super::bytes::Bytes;
use super::contents::Contents;
use super::facts::Facts;
use super::film::Film;
use super::font::Font;
use super::grid::Grid;
use super::leaves::Leaves;
use super::page::Page;
use super::picture::Picture;
use super::shaped::Shaped;
use super::show::Show;
use super::sign::Sign;
use super::subject::Subject;
use super::text::Text;
use super::tree::Values;
use crate::app::App;

/// The largest file that is unpacked from an archive to be seen, and the largest one that is
/// compressed on its own.
const MOST_UNPACKED: u64 = 64 << 20;
const MOST_ALONE: u64 = 16 << 20;
/// Said of what is larger than that.
const TOO_LARGE: &str = "Too large to unpack for a preview";
/// Said of a file whose content a cloud service keeps.
const ELSEWHERE: &str = "Not on this computer. Opening it fetches it.";

/// What reading takes, for a thread of its own.
pub struct Loader {
    archives: Archives,
    means: Means,
    catalogue: Arc<Catalogue>,
    has_thumbnail: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    /// Where files are unpacked to be seen.
    unpacked: PathBuf,
    /// Pixels to a point.
    density: f32,
    /// What the frames of a picture that moves may take.
    budget: usize,
    dates: String,
    /// Whether the program that opens a file is looked for too.
    names_program: bool,
    wake: Wake,
}

/// A file with its preview.
pub struct Loaded {
    /// The file.
    pub subject: Subject,
    /// Its preview.
    pub show: Box<dyn Show>,
    /// What else is known of it.
    pub facts: Facts,
    /// The program that opens it, where that is shown.
    pub opens_with: Option<String>,
}

/// Lets books and comics be read out of archives.
#[derive(Debug)]
struct Shelf(Archives);

impl books::Archive for Shelf {
    fn files(&self, archive: &Path) -> Result<Vec<PathBuf>, String> {
        let listing = self
            .0
            .list(archive, &Cancel::new())
            .map_err(|error| say::error(&error))?;
        let files = listing.all().iter().filter(|item| !item.folder);
        Ok(files.map(|item| item.path.clone()).collect())
    }

    fn read(&self, archive: &Path, member: &Path, most: usize) -> Result<Vec<u8>, String> {
        self.0
            .read(archive, member, most, &Cancel::new())
            .map_err(|error| say::error(&error))
    }
}

/// The preview of a file that was read as text.
fn show_of(
    file: &Path,
    mut read: preview::Preview,
    repository: Option<Repository>,
) -> Box<dyn Show> {
    if let Body::Large(large) = read.body {
        if large.view() == View::Bytes {
            return Box::new(Bytes::new(large));
        }
        read.body = Body::Large(large);
    }
    let shape: Box<dyn Show> = match read.shape.take() {
        Some(Shape::Markdown(page)) => Box::new(Page::new(page, file)),
        Some(Shape::Tree(tree)) => Box::new(Values::new(tree)),
        Some(Shape::Table(table)) => Box::new(Grid::new(Arc::new(table), 0)),
        other => {
            read.shape = other;
            return Box::new(Text::new(file, read, repository));
        }
    };
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let text = Text::new(file, read, repository);
    Box::new(Shaped::new(text, shape, preview::Kind::of(&name)))
}

impl App {
    /// What a thread needs to read files for previews.
    pub(super) fn loader(&self) -> Loader {
        let engines = &self.engines;
        let around = &engines.around;
        let ours = &around.ours;
        let maker = Arc::clone(&engines.pictures.maker);
        Loader {
            archives: engines.archives.clone(),
            means: Means {
                tools: around.tools.clone(),
                documents: ours.join("documents"),
                fonts: font::folder(&around.folders.home, &around.folders.data),
                archive: Some(Arc::new(Shelf(engines.archives.clone()))),
            },
            catalogue: Arc::clone(&engines.catalogue),
            has_thumbnail: Arc::new(move |name| maker.can(name)),
            unpacked: ours.join("seen"),
            density: engines.pictures.density(),
            budget: self.settings.asset_cache_mb as usize * (1 << 20),
            dates: self.settings.date_format.clone(),
            names_program: self.look.is_mac(),
            wake: engines.bell.wake(),
        }
    }
}

impl Loader {
    /// Reads `subject`. Blocks.
    pub fn load(self, mut subject: Subject, cancel: &Cancel) -> Loaded {
        let mut file = None;
        let show = self
            .show(&mut subject, &mut file, cancel)
            .unwrap_or_else(|why| Box::new(Sign::new(why)));
        let facts = Facts::read(&subject, file.as_deref(), &self.dates);
        let is_file = !subject.folder && subject.special.is_none();
        let opens_with = (self.names_program && is_file)
            .then(|| {
                self.catalogue
                    .programs_for(&subject.name)
                    .into_iter()
                    .next()
            })
            .flatten()
            .map(|program| program.name);
        Loaded {
            subject,
            show,
            facts,
            opens_with,
        }
    }

    /// The preview, or why there is none. `at` becomes where the bytes of the file are.
    fn show(
        &self,
        subject: &mut Subject,
        at: &mut Option<PathBuf>,
        cancel: &Cancel,
    ) -> Result<Box<dyn Show>, Option<String>> {
        if let Some(what) = subject.special {
            // Reading one may wait forever, or eat what is meant for someone else.
            return Err(Some(what.to_owned()));
        }
        if subject.folder {
            return self.folder(subject, cancel);
        }
        let mut file = subject.path.clone();
        if !subject.real {
            file = self.unpack(&subject.path, cancel)?;
        }
        if fs::metadata(&file).is_ok_and(|about| files::is_elsewhere(&about)) {
            // To look into it would fetch it, and it may be a film.
            return Err(Some(ELSEWHERE.into()));
        }
        *at = Some(file.clone());
        if subject.size == Some(0) && subject.real {
            return Err(Some("Empty".into()));
        }
        let name = file.file_name().unwrap_or_default().to_owned();
        let is_book = file
            .extension()
            .and_then(|end| end.to_str())
            .is_some_and(|end| books::is_book(end) || books::is_comic(end));
        if is_archive(&name) && !is_book {
            if !is_single(&name) {
                return self.archive(&file, cancel);
            }
            file = self.alone(&file, cancel)?;
        }
        self.file(&file, subject)
    }

    fn folder(&self, subject: &Subject, cancel: &Cancel) -> Result<Box<dyn Show>, Option<String>> {
        if subject.real {
            let found = Contents::of_folder(&subject.path);
            return match found {
                Ok(contents) => Ok(Box::new(contents)),
                Err(error) => Err(Some(say::error(&error))),
            };
        }
        let (archive, below) = split(&subject.path).ok_or(None)?;
        let listing = self.archives.list(&archive, cancel);
        let listing = listing.map_err(|error| Some(say::error(&error)))?;
        let contents = Contents::of_archive(&listing, &below);
        Ok(Box::new(contents))
    }

    fn archive(&self, file: &Path, cancel: &Cancel) -> Result<Box<dyn Show>, Option<String>> {
        match self.archives.list(file, cancel) {
            Ok(listing) => Ok(Box::new(Contents::of_archive(&listing, Path::new("")))),
            Err(error) => Err(Some(match Lock::of(&error) {
                Some(lock) => lock.to_string(),
                None => say::error(&error),
            })),
        }
    }

    /// Where a file in an archive can be read, once it is unpacked.
    fn unpack(&self, path: &Path, cancel: &Cancel) -> Result<PathBuf, Option<String>> {
        let (archive, member) = split(path).ok_or(None)?;
        self.unpack_from(&archive, &member, MOST_UNPACKED, cancel)
    }

    /// The file that `archive` is, when it is one that was compressed on its own.
    fn alone(&self, archive: &Path, cancel: &Cancel) -> Result<PathBuf, Option<String>> {
        let listing = self.archives.list(archive, cancel);
        let listing = listing.map_err(|error| Some(say::error(&error)))?;
        let member = listing.all().first().ok_or(None)?.path.clone();
        self.unpack_from(archive, &member, MOST_ALONE, cancel)
    }

    fn unpack_from(
        &self,
        archive: &Path,
        member: &Path,
        most: u64,
        cancel: &Cancel,
    ) -> Result<PathBuf, Option<String>> {
        let said = |error: std::io::Error| {
            Some(match Lock::of(&error) {
                Some(lock) => lock.to_string(),
                None => say::error(&error),
            })
        };
        let listing = self.archives.list(archive, cancel).map_err(said)?;
        let size = listing.get(member).and_then(|item| item.size);
        let is_single = is_single(archive);
        if size.map_or(!is_single, |size| size > most) {
            return Err(Some(TOO_LARGE.into()));
        }
        if is_single {
            // What one of these says of its size may be wrong, or nothing. It is undone once, as far
            // as is wanted, before anything goes to the disk.
            let read = self.archives.read(archive, member, most as usize, cancel);
            read.map_err(|error| match error.kind() {
                std::io::ErrorKind::FileTooLarge => Some(TOO_LARGE.into()),
                _ => said(error),
            })?;
        }
        self.archives
            .copy_to_open(archive, member, &self.unpacked, cancel)
            .map_err(said)
    }

    /// The preview of a file on the disk.
    fn file(&self, file: &Path, subject: &mut Subject) -> Result<Box<dyn Show>, Option<String>> {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        // Before anything else: what cannot be opened is not said to be broken.
        if let Err(error) = fs::File::open(file) {
            return Err(Some(say::error(&error)));
        }
        let start = is_database_name(&name)
            .then(|| read_start(file, 16))
            .flatten();
        if start.is_some_and(|start| is_database(&start)) {
            let base = Database::open(file, &self.means.tools, self.wake.clone());
            return Ok(Box::new(Base::new(base)));
        }
        let types = self.catalogue.types();
        types.of_path(file).clone_into(&mut subject.mime);
        let asked = File {
            path: file,
            mime: &subject.mime,
            has_thumbnail: (self.has_thumbnail)(&name),
        };
        match Preview::open(asked, &self.means, self.density, self.wake.clone()) {
            Some(Preview::Picture) => {
                let picture = Picture::new(file, self.budget, &self.wake);
                return picture
                    .map(|picture| Box::new(picture) as Box<dyn Show>)
                    .ok_or(None);
            }
            Some(Preview::Note(note)) => return Err(Some(note.to_owned())),
            Some(Preview::Pages(pages)) => return Ok(Box::new(Leaves::new(pages, file))),
            Some(Preview::Book(book)) => return Ok(Box::new(Book::new(book, file))),
            Some(Preview::Font(sheet)) => return Ok(Box::new(Font::new(sheet, file))),
            Some(Preview::Media(media)) => return Ok(Box::new(Film::new(media, file))),
            None => {}
        }
        let read = preview::read(file, self.wake.clone()).ok_or(None)?;
        let folder = file.parent().filter(|_| subject.real);
        let repository = folder.and_then(|folder| Repository::around(folder, &self.means.tools));
        Ok(show_of(file, read, repository))
    }
}
