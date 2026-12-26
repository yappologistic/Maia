//! What kind of thing a file is, by its name: enough for its icon, its colour and the choice of a
//! preview. The precise type comes from the desktop's database.

/// A broad kind of file.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Kind {
    /// A folder.
    Folder,
    /// A picture, camera raw files included.
    Picture,
    /// A film or a recording with pictures.
    Video,
    /// Music, speech, any sound.
    Audio,
    /// Files packed into one.
    Archive,
    /// Source code, scripts and settings.
    Code,
    /// A word processor's document.
    Document,
    /// Plain text, notes, logs.
    Text,
    /// A spreadsheet or a table.
    Sheet,
    /// A presentation.
    Slides,
    /// A PDF.
    Pdf,
    /// A font.
    Font,
    /// An image of a disk, or a bundled app.
    Disk,
    /// A book or a comic.
    Book,
    /// A file marked as a program.
    Program,
    /// Anything else.
    Other,
}

impl Kind {
    /// Every kind, in the order they are listed to a person.
    pub const ALL: [Self; 16] = [
        Self::Folder,
        Self::Picture,
        Self::Video,
        Self::Audio,
        Self::Archive,
        Self::Code,
        Self::Document,
        Self::Text,
        Self::Sheet,
        Self::Slides,
        Self::Pdf,
        Self::Font,
        Self::Disk,
        Self::Book,
        Self::Program,
        Self::Other,
    ];

    /// The kind of a file by its extension, in any case. `Other` when it says nothing.
    pub fn of_extension(extension: &[u8]) -> Self {
        // The longest known one has 8 letters; a longer one is known without looking.
        let mut lower = [0_u8; 8];
        let Some(lower) = lower.get_mut(..extension.len()) else {
            return Self::Other;
        };
        lower.copy_from_slice(extension);
        lower.make_ascii_lowercase();
        match &*lower {
            b"png" | b"apng" | b"jpg" | b"jpeg" | b"jpe" | b"jfif" | b"gif" | b"bmp" | b"webp"
            | b"svg" | b"svgz" | b"ico" | b"tif" | b"tiff" | b"heic" | b"heif" | b"avif"
            | b"jxl" | b"jp2" | b"qoi" | b"psd" | b"xcf" | b"kra" | b"dng" | b"cr2" | b"cr3"
            | b"nef" | b"arw" | b"orf" | b"rw2" | b"raf" | b"pef" | b"srw" => Self::Picture,
            b"mp4" | b"mkv" | b"webm" | b"mov" | b"avi" | b"wmv" | b"flv" | b"m4v" | b"mpg"
            | b"mpeg" | b"3gp" | b"ogv" | b"m2ts" | b"mts" => Self::Video,
            b"mp3" | b"flac" | b"wav" | b"ogg" | b"oga" | b"opus" | b"m4a" | b"aac" | b"wma"
            | b"aiff" | b"aif" | b"ape" | b"mka" | b"mid" | b"midi" => Self::Audio,
            b"zip" | b"tar" | b"gz" | b"xz" | b"zst" | b"bz2" | b"7z" | b"rar" | b"tgz"
            | b"txz" | b"tbz2" | b"tzst" | b"lz" | b"lz4" | b"lzma" | b"cab" | b"cpio" | b"deb"
            | b"rpm" | b"pkg" | b"apk" | b"jar" | b"whl" | b"crate" => Self::Archive,
            b"iso" | b"img" | b"dmg" | b"qcow2" | b"vmdk" | b"vdi" | b"vhd" | b"vhdx"
            | b"appimage" | b"flatpak" | b"snap" => Self::Disk,
            b"rs" | b"c" | b"h" | b"cpp" | b"cc" | b"cxx" | b"hpp" | b"hh" | b"py" | b"pyi"
            | b"js" | b"mjs" | b"cjs" | b"ts" | b"tsx" | b"jsx" | b"go" | b"java" | b"kt"
            | b"kts" | b"rb" | b"php" | b"pl" | b"r" | b"jl" | b"sh" | b"bash" | b"fish"
            | b"zsh" | b"ps1" | b"lua" | b"json" | b"jsonc" | b"jsonl" | b"toml" | b"yaml"
            | b"yml" | b"xml" | b"html" | b"htm" | b"css" | b"scss" | b"less" | b"sql" | b"zig"
            | b"cs" | b"fs" | b"swift" | b"m" | b"mm" | b"conf" | b"ini" | b"cfg" | b"env"
            | b"desktop" | b"service" | b"vue" | b"svelte" | b"astro" | b"dart" | b"hs" | b"ml"
            | b"ex" | b"exs" | b"erl" | b"clj" | b"scala" | b"nix" | b"cmake" | b"mk"
            | b"gradle" | b"proto" | b"graphql" | b"glsl" | b"wgsl" | b"diff" | b"patch"
            | b"ipynb" => Self::Code,
            b"txt" | b"md" | b"markdown" | b"mdx" | b"log" | b"nfo" | b"rst" | b"org" | b"adoc"
            | b"srt" | b"vtt" => Self::Text,
            b"doc" | b"docx" | b"odt" | b"rtf" | b"tex" | b"pages" => Self::Document,
            b"xls" | b"xlsx" | b"ods" | b"csv" | b"tsv" | b"numbers" | b"db" | b"sqlite"
            | b"sqlite3" => Self::Sheet,
            b"ppt" | b"pptx" | b"odp" | b"key" => Self::Slides,
            b"epub" | b"mobi" | b"azw3" | b"djvu" | b"fb2" | b"cbz" | b"cbr" => Self::Book,
            b"ttf" | b"otf" | b"woff" | b"woff2" | b"ttc" | b"pfb" => Self::Font,
            b"pdf" => Self::Pdf,
            _ => Self::Other,
        }
    }

    /// The kind of an item: its extension decides, being a program only when that says nothing.
    pub fn of(name: &[u8], folder: bool, program: bool) -> Self {
        if folder {
            return Self::Folder;
        }
        let extension = name
            .get(maia_base::names::extension_at(name)..)
            .unwrap_or_default();
        match Self::of_extension(extension) {
            Self::Other if program => Self::Program,
            kind => kind,
        }
    }

    /// What several of them are called.
    pub fn plural(self) -> &'static str {
        match self {
            Self::Folder => "Folders",
            Self::Picture => "Pictures",
            Self::Video => "Videos",
            Self::Audio => "Music and sound",
            Self::Archive => "Archives",
            Self::Code => "Code",
            Self::Document => "Documents",
            Self::Text => "Text",
            Self::Sheet => "Spreadsheets",
            Self::Slides => "Presentations",
            Self::Pdf => "PDFs",
            Self::Font => "Fonts",
            Self::Disk => "Disk images",
            Self::Book => "Books",
            Self::Program => "Programs",
            Self::Other => "Other",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_tell_kinds() {
        for (name, kind) in [
            ("a.JPG", Kind::Picture),
            ("a.tar.gz", Kind::Archive),
            (".mp4", Kind::Other),
            ("notes", Kind::Other),
            ("x.appimage", Kind::Disk),
            ("x.averylongextension", Kind::Other),
        ] {
            assert_eq!(Kind::of(name.as_bytes(), false, false), kind, "{name}");
        }
        assert_eq!(Kind::of(b"a.mp4", true, false), Kind::Folder);
        assert_eq!(Kind::of(b"run", false, true), Kind::Program);
        assert_eq!(Kind::of(b"run.sh", false, true), Kind::Code);
    }
}
