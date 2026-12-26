//! Files turned into other formats: pictures by ImageMagick, sound and video by `ffmpeg`, PDFs
//! merged and split by poppler. Each result lands beside its source under the same name with
//! the new extension, or the next one that is free, once it is whole.

mod media;
mod pdf;
mod run;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use maia_base::names::extension_at;
use maia_base::tool::Tools;

pub(crate) use self::run::run;
use crate::job::{Label, Verb, counted};
use crate::magick;

/// What a file is, as far as converting goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "each is what its name says")]
pub enum Kind {
    Picture,
    Sound,
    Video,
    Pdf,
}

impl Kind {
    /// The kind of the file at `path`, by its extension.
    pub fn of(path: &Path) -> Option<Self> {
        Some(match &*ending(path) {
            b"jpg" | b"jpeg" | b"jpe" | b"png" | b"webp" | b"heic" | b"heif" | b"avif" | b"tif"
            | b"tiff" | b"bmp" | b"gif" => Self::Picture,
            b"mp3" | b"flac" | b"ogg" | b"oga" | b"opus" | b"m4a" | b"aac" | b"wav" | b"wma"
            | b"aiff" | b"aif" => Self::Sound,
            b"mp4" | b"mkv" | b"webm" | b"mov" | b"avi" | b"m4v" | b"wmv" | b"flv" | b"mpg"
            | b"mpeg" | b"ts" | b"3gp" => Self::Video,
            b"pdf" => Self::Pdf,
            _ => return None,
        })
    }

    /// The one kind that all files are.
    pub fn of_all<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Option<Self> {
        let mut paths = paths.into_iter();
        let kind = Self::of(paths.next()?)?;
        paths
            .all(|path| Self::of(path) == Some(kind))
            .then_some(kind)
    }

    /// What to install when files of this kind can't be converted.
    pub fn needs(self) -> &'static str {
        match self {
            Self::Picture => "Converting pictures needs ImageMagick",
            Self::Sound | Self::Video => "Converting sound and video needs ffmpeg",
            Self::Pdf => "Merging and splitting PDFs needs poppler",
        }
    }
}

/// The extension of a path in small letters.
fn ending(path: &Path) -> Vec<u8> {
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    let ending = name.get(extension_at(name)..).unwrap_or_default();
    ending.to_ascii_lowercase()
}

/// What files can become.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "each is the format itself")]
pub enum Target {
    Jpg,
    Png,
    Webp,
    /// One PDF with a page for each picture.
    PicturePdf,
    Mp3,
    Opus,
    Flac,
    Mp4,
    Webm,
    /// A video's sound as MP3.
    SoundOnly,
    /// One PDF from several.
    MergedPdf,
    /// A folder with a PDF for each page.
    Pages,
}

impl Target {
    /// All, in the order of the menu.
    pub const ALL: [Self; 12] = [
        Self::Jpg,
        Self::Png,
        Self::Webp,
        Self::PicturePdf,
        Self::Mp3,
        Self::Opus,
        Self::Flac,
        Self::Mp4,
        Self::Webm,
        Self::SoundOnly,
        Self::MergedPdf,
        Self::Pages,
    ];

    /// Its kind of source, the format's name, and the extension of what is made.
    fn facts(self) -> (Kind, &'static str, &'static str) {
        match self {
            Self::Jpg => (Kind::Picture, "JPG", "jpg"),
            Self::Png => (Kind::Picture, "PNG", "png"),
            Self::Webp => (Kind::Picture, "WebP", "webp"),
            Self::PicturePdf => (Kind::Picture, "PDF", "pdf"),
            Self::Mp3 => (Kind::Sound, "MP3", "mp3"),
            Self::Opus => (Kind::Sound, "Opus", "opus"),
            Self::Flac => (Kind::Sound, "FLAC", "flac"),
            Self::Mp4 => (Kind::Video, "MP4", "mp4"),
            Self::Webm => (Kind::Video, "WebM", "webm"),
            Self::SoundOnly => (Kind::Video, "MP3", "mp3"),
            Self::MergedPdf => (Kind::Pdf, "PDF", "pdf"),
            Self::Pages => (Kind::Pdf, "PDF", ""),
        }
    }

    /// The kind of file it is made from.
    pub fn from(self) -> Kind {
        self.facts().0
    }

    fn ending(self) -> &'static str {
        self.facts().2
    }

    /// What the menu calls it. An ellipsis says that a name is asked for first.
    pub fn label(self) -> &'static str {
        match self {
            Self::PicturePdf => "PDF…",
            Self::SoundOnly => "Sound only (MP3)",
            Self::MergedPdf => "Merge into one PDF…",
            Self::Pages => "Split into pages",
            _ => self.facts().1,
        }
    }

    /// Whether one file is made of all, so that its name is to be asked for.
    pub fn is_one_of_all(self) -> bool {
        matches!(self, Self::PicturePdf | Self::MergedPdf)
    }

    /// The question for that name.
    pub fn question(self) -> &'static str {
        match self {
            Self::MergedPdf => "Name of the merged PDF",
            _ => "Name of the PDF",
        }
    }

    /// The name offered as its answer, free in the folder it goes to.
    pub fn name_for(self, sources: &[PathBuf]) -> OsString {
        let mut name = match (self, sources) {
            (Self::MergedPdf, _) => OsString::from("Merged"),
            (_, [one]) => one.file_stem().unwrap_or_default().to_owned(),
            _ => OsString::from("Pictures"),
        };
        name.push(".pdf");
        let folder = sources.first().and_then(|source| source.parent());
        let free = maia_base::files::free_name(folder.unwrap_or(Path::new("/")), &name);
        free.file_name().map_or(name, std::ffi::OsStr::to_owned)
    }

    /// What a typed answer means: the name with the extension it needs, or why it is none.
    pub fn named(typed: &str) -> Result<OsString, &'static str> {
        let name = typed.trim();
        if name.is_empty() || name.contains(['/', '\0']) || matches!(name, "." | "..") {
            return Err("Type a name for the PDF");
        }
        let has = ending(Path::new(name)) == b"pdf";
        Ok(if has {
            name.into()
        } else {
            format!("{name}.pdf").into()
        })
    }

    /// Whether the file at `path` is one already.
    fn is(self, path: &Path) -> bool {
        match self {
            Self::Jpg => matches!(&*ending(path), b"jpg" | b"jpeg" | b"jpe"),
            Self::PicturePdf | Self::SoundOnly | Self::MergedPdf | Self::Pages => false,
            _ => ending(path) == self.ending().as_bytes(),
        }
    }

    /// The label of a job that makes it.
    fn job(self, sources: &[PathBuf]) -> Label {
        let what = counted(sources, "files");
        match self {
            Self::MergedPdf => Label::new(Verb::Merge, counted(sources, "PDFs")),
            Self::Pages => Label::new(Verb::Split, format!("{what} into pages")),
            Self::SoundOnly => Label::new(Verb::Convert, format!("{what} to sound only")),
            _ => Label::new(Verb::Convert, format!("{what} to {}", self.facts().1)),
        }
    }
}

/// What these files can become with the programs there are. Nothing when they are not of one
/// kind; [`Kind::needs`] says what is missing when a program is.
pub fn offered(paths: &[PathBuf], tools: &Tools) -> Vec<Target> {
    let Some(kind) = Kind::of_all(paths.iter().map(PathBuf::as_path)) else {
        return Vec::new();
    };
    let can = match kind {
        Kind::Picture => magick::command(tools).is_some(),
        Kind::Sound | Kind::Video => tools.have("ffmpeg"),
        Kind::Pdf => true,
    };
    let fits = |target: &Target| {
        can && target.from() == kind
            && !paths.iter().all(|path| target.is(path))
            && match target {
                Target::MergedPdf => paths.len() > 1 && tools.have("pdfunite"),
                Target::Pages => paths.len() == 1 && tools.have("pdfseparate"),
                _ => true,
            }
    };
    Target::ALL.into_iter().filter(fits).collect()
}

/// Files to be converted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversion {
    /// The files, in the order of the pages when they become one.
    pub sources: Vec<PathBuf>,
    /// What becomes of them.
    pub to: Target,
    /// The name of the one file made of all; [`Target::name_for`] gives one when not said.
    pub name: Option<OsString>,
}

impl Conversion {
    pub(crate) fn label(&self) -> Label {
        self.to.job(&self.sources)
    }

    /// What it goes by when it fails as a whole.
    fn whole_name(&self) -> OsString {
        let name = self.name.clone();
        name.unwrap_or_else(|| self.to.name_for(&self.sources))
    }
}

/// `path`'s name with the extension of `to`.
fn renamed(path: &Path, to: Target) -> OsString {
    let mut name = path.file_stem().unwrap_or_default().to_owned();
    name.push(".");
    name.push(to.ending());
    name
}
