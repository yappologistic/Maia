//! Fonts: their names, sample lines drawn with the font itself, and installing one for the
//! person who looks at it.

mod draw;
#[cfg(test)]
mod tests;
pub(crate) mod trace;
mod unpack;

use std::borrow::Cow;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::files;
use maia_base::tool::Tools;
use rune_font::{FontRef, name_id};

pub use draw::{Line, tile};

use crate::sys;

/// The largest font file that is read. The largest with all of Chinese in them take 30 MB.
const LARGEST: u64 = 64 << 20;

/// Whether the extension is one of a font.
pub fn is_font(extension: &str) -> bool {
    extension.eq_ignore_ascii_case("woff")
        || extension.eq_ignore_ascii_case("woff2")
        || can_install(extension)
}

/// The person's own folder of fonts, which every program sees. `home` is their folder and `data`
/// that of the data of programs. None where a font that lies in a folder is not installed by it.
pub fn folder(home: &Path, data: &Path) -> Option<PathBuf> {
    sys::fonts(home, data)
}

/// Whether a font with this extension can be installed: the desktop takes these as they are.
pub fn can_install(extension: &str) -> bool {
    ["ttf", "otf", "ttc", "otc"]
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
}

/// What a font says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    /// The family, such as "Inter".
    pub family: String,
    /// The style, such as "Bold Italic".
    pub style: String,
    /// The version, a number most of the time.
    pub version: String,
    /// How many glyphs it has.
    pub glyphs: u16,
}

impl Names {
    fn of(font: &FontRef<'_>) -> Self {
        let table = font.name().ok();
        let name = |ids: [u16; 2]| {
            let mut names = ids.into_iter().filter_map(|id| table.as_ref()?.get(id));
            names
                .find(|name| !name.trim().is_empty())
                .map(|name| name.trim().to_owned())
                .unwrap_or_default()
        };
        // The typographic names say it best. The older ones know four styles of a family.
        let version = name([name_id::VERSION, name_id::VERSION]);
        Self {
            family: name([name_id::TYPO_FAMILY, name_id::FAMILY]),
            style: name([name_id::TYPO_SUBFAMILY, name_id::SUBFAMILY]),
            // What follows are notes of the program that made it.
            version: version
                .trim_start_matches("Version ")
                .split(';')
                .next()
                .unwrap_or_default()
                .to_owned(),
            glyphs: font.maxp().map_or(0, |maxp| maxp.num_glyphs),
        }
    }
}

const PANGRAM: &str = "The quick brown fox jumps over the lazy dog";

/// The size of the name in points.
const TITLE: f32 = 32.0;

/// The sample lines and their sizes in points.
const SAMPLES: [(&str, f32); 8] = [
    ("ABCDEFGHIJKLMNOPQRSTUVWXYZ", 18.0),
    ("abcdefghijklmnopqrstuvwxyz", 18.0),
    ("0123456789 &@?!%(.,;:)", 18.0),
    (PANGRAM, 12.0),
    (PANGRAM, 16.0),
    (PANGRAM, 24.0),
    (PANGRAM, 36.0),
    (PANGRAM, 54.0),
];

/// A font as its preview shows it.
#[derive(Clone, Debug)]
pub struct Sheet {
    /// What it says about itself.
    pub names: Names,
    /// The family written in itself, unless it has no letters for that.
    pub title: Option<Line>,
    /// Sample lines with their sizes in points. Those that the font cannot write are left out.
    pub lines: Vec<(f32, Line)>,
    /// Whether this very font is installed for the person.
    pub installed: bool,
}

/// Reads the font at `path` and draws its samples with `scale` pixels to a point. `fonts` is
/// the person's folder of fonts, when there is one.
pub fn read(path: &Path, scale: f32, fonts: Option<&Path>) -> Result<Sheet, String> {
    let (bytes, length) = whole(path)?;
    let plain = unpack::plain(&bytes)?;
    let font = FontRef::from_index(&plain, 0).map_err(|_| "This font is damaged")?;
    let mut pen = draw::Pen::new(&font).ok_or("This font is damaged")?;
    let mut names = Names::of(&font);
    if names.family.is_empty() {
        names.family = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    let title = pen.line(&names.family, TITLE * scale);
    let lines = SAMPLES
        .iter()
        .filter_map(|&(text, size)| Some((size, pen.line(text, size * scale)?)))
        .collect();
    let name = path.file_name().unwrap_or_default();
    let installed = fonts.is_some_and(|fonts| {
        path.starts_with(fonts)
            || fs::metadata(fonts.join(name)).is_ok_and(|about| about.len() == length)
    });
    Ok(Sheet {
        names,
        title,
        lines,
        installed,
    })
}

/// The signs in the fonts that the programs of the system have on their buttons: for each of
/// `codes` its outline as the `d` of a path in a square of [`SIGN`] units, `None` for those that
/// no such font has. Nothing at all when none is installed. Blocks.
pub fn system_signs(codes: &[char]) -> Vec<Option<String>> {
    let mut all: Vec<Option<String>> = vec![];
    for path in sys::sign_fonts() {
        let Some(signs) = signs(&path, codes) else {
            continue;
        };
        if all.is_empty() {
            all = signs;
            continue;
        }
        for (known, other) in all.iter_mut().zip(signs) {
            *known = known.take().or(other);
        }
    }
    all
}

/// The signs that the system draws itself for the buttons of its programs: for each of `names`, with
/// how bold it is, its outline as [`system_signs`] has them, `None` for those that this system does
/// not have. Blocks.
pub fn system_symbols(names: &[(&str, u16)]) -> Vec<Option<String>> {
    let outline = |mask: Option<trace::Mask>| trace::outline(&mask?, SIGN);
    sys::symbols(names).into_iter().map(outline).collect()
}

/// The square that [`system_signs`] and [`system_symbols`] are in.
pub const SIGN: f32 = 1000.0;

fn signs(path: &Path, codes: &[char]) -> Option<Vec<Option<String>>> {
    let (bytes, _) = whole(path).ok()?;
    let plain = unpack::plain(&bytes).ok()?;
    let font = FontRef::from_index(&plain, 0).ok()?;
    let mut pen = draw::Pen::new(&font)?;
    Some(codes.iter().map(|code| pen.outline(*code, SIGN)).collect())
}

/// A font file and its length.
fn whole(path: &Path) -> Result<(Vec<u8>, u64), String> {
    let file = files::open_plain(path).ok_or("It cannot be read")?;
    let length = file.metadata().map_err(|error| error.to_string())?.len();
    if length > LARGEST {
        return Err("Too big to show".to_owned());
    }
    let bytes = files::read_start(path, LARGEST).ok_or("It cannot be read")?;
    Ok((bytes, length))
}

/// Copies the font at `path` into the folder `fonts`, made when it is missing, and tells the
/// desktop's list of fonts about it. The copy has the same name, or a free one when another font
/// has that. None when this very font is there already. Blocks.
pub fn install(path: &Path, fonts: &Path, tools: &Tools) -> Result<Option<PathBuf>, String> {
    let said = |error: io::Error| error.to_string();
    let name = path.file_name().ok_or("It has no name")?;
    let source = files::open_plain(path).ok_or("It cannot be read")?;
    fs::create_dir_all(fonts).map_err(said)?;
    if same(&source, &fonts.join(name)) {
        return Ok(None);
    }
    let copy = copy(path, fonts).map_err(said)?;
    if let Ok(tool) = tools.tool("fc-cache") {
        // The font is in its place either way: this only has other programs see it sooner.
        let _ = tool.arg(fonts).timeout(Duration::from_secs(60)).run();
    }
    Ok(Some(copy))
}

/// Whether the file at `other` holds the same as `source`.
fn same(source: &File, other: &Path) -> bool {
    let length = |file: &File| file.metadata().ok().map(|about| about.len());
    let Some(other) = files::open_plain(other) else {
        return false;
    };
    if length(source) != length(&other) || length(source).is_none_or(|length| length > LARGEST) {
        return false;
    }
    let all = |file: &File| {
        let mut bytes = vec![];
        io::Read::read_to_end(&mut io::Read::take(file, LARGEST), &mut bytes).map(|_| bytes)
    };
    matches!((all(source), all(&other)), (Ok(one), Ok(two)) if one == two)
}

/// Copies under a hidden name first, so that nobody lists half a font.
fn copy(path: &Path, fonts: &Path) -> io::Result<PathBuf> {
    let part = fonts.join(format!(".maia-font-{}.part", std::process::id()));
    let copied = (|| {
        let mut source = File::open(path)?;
        let mut target = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)?;
        io::copy(&mut source, &mut target)?;
        target.sync_all()?;
        // Another program may take the free name meanwhile. Then the next one is tried.
        for _ in 0..100 {
            let place = files::free_name(fonts, path.file_name().unwrap_or_default());
            match files::rename_new(&part, &place) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
                Ok(()) => return Ok(place),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    })();
    if copied.is_err() {
        let _ = fs::remove_file(&part);
    }
    copied
}

/// The font as tables that can be looked up, taken out of a web font when it is one.
type Plain<'a> = Cow<'a, [u8]>;
