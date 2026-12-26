//! Pictures that Maia does not read itself (HEIC, AVIF, TIFF, JPEG XL, camera raw), read by a
//! program that is installed: ImageMagick, or the one of the format's own library.
//!
//! Such files are hostile ground, and the programs that read them have a history. They run
//! apart from Maia, with an end to their time and to what they may give back.

use std::path::Path;
use std::time::Duration;

use maia_base::Sockets;
use maia_base::files;
use maia_base::tool::{NOWHERE, Tools};

use crate::picture::{self, Picture};
use crate::thumbnail::Surroundings;

/// A large raw file can take a while. What takes longer is given up on.
const PATIENCE: Duration = Duration::from_secs(60);
/// The most that comes back: a raw photo developed at half its size.
const MOST: usize = 256 << 20;

/// The kinds of photo that need a program.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Heif,
    Avif,
    Tiff,
    Jxl,
    Raw,
}

impl Kind {
    fn of(extension: &str) -> Option<Self> {
        Some(match extension.to_ascii_lowercase().as_str() {
            "heic" | "heif" => Self::Heif,
            "avif" => Self::Avif,
            "tif" | "tiff" => Self::Tiff,
            "jxl" => Self::Jxl,
            "cr2" | "cr3" | "nef" | "arw" | "dng" | "orf" | "rw2" => Self::Raw,
            _ => return None,
        })
    }

    /// The programs of its own library, tried after ImageMagick.
    fn own(self) -> &'static [&'static str] {
        match self {
            Self::Heif | Self::Avif => &["heif-dec", "heif-convert"],
            Self::Jxl => &["djxl"],
            Self::Raw => &["dcraw_emu", "dcraw"],
            Self::Tiff => &[],
        }
    }
}

/// ImageMagick's program, under its name of now or of before.
fn magick(tools: &Tools) -> Option<&'static str> {
    ["magick", "convert"]
        .into_iter()
        .find(|name| tools.have(name))
}

/// Whether a program is installed that reads such a photo.
pub fn can_read(tools: &Tools, extension: &str) -> bool {
    Kind::of(extension).is_some_and(|kind| {
        magick(tools).is_some() || kind.own().iter().any(|name| tools.have(name))
    })
}

/// What to say where such a photo cannot be shown.
pub fn missing(extension: &str) -> Option<&'static str> {
    Some(match Kind::of(extension)? {
        Kind::Heif => "Showing HEIC photos needs ImageMagick",
        Kind::Avif => "Showing AVIF pictures needs ImageMagick",
        Kind::Tiff => "Showing TIFF pictures needs ImageMagick",
        Kind::Jxl => "Showing JPEG XL pictures needs ImageMagick or libjxl",
        Kind::Raw => "Showing camera RAW photos needs ImageMagick",
    })
}

/// Reads the photo at `path`, upright, so that it fits a square of `most`.
pub(crate) fn load(path: &Path, most: u32, with: &Surroundings<'_>) -> Option<Picture> {
    let extension = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let kind = Kind::of(&extension)?;
    let by_magick = magick(with.tools)
        .and_then(|program| through_magick(program, path, &extension, most, with));
    by_magick.or_else(|| {
        let mut own = kind.own().iter();
        own.find_map(|program| through_own(program, path, most, with))
    })
}

/// ImageMagick reads the picture from its input as what the extension says, so that nothing in
/// a name is taken for one of its own words. It turns and shrinks it in one go, and says how
/// large it was: before the picture or behind it, depending on its version.
fn through_magick(
    program: &str,
    path: &Path,
    extension: &str,
    most: u32,
    with: &Surroundings<'_>,
) -> Option<Picture> {
    let format = match extension {
        "heif" => "heic",
        "tif" => "tiff",
        other => other,
    };
    let answer = with
        .tools
        .tool(program)
        .ok()?
        // A small file can say it is a very large picture. More than this goes to the disk,
        // and more than that is an error.
        .args(["-limit", "memory", "1GiB", "-limit", "map", "1GiB"])
        .args(["-limit", "disk", "2GiB"])
        .arg(format!("{format}:-[0]"))
        .args(["-auto-orient", "-print", "%w %h\n", "-thumbnail"])
        .arg(format!("{most}x{most}>"))
        .args(["-colorspace", "sRGB", "-depth", "8", "pam:-"])
        .input_file(files::open_plain(path)?)
        // What does not fit in memory it puts into the folder for temporary files.
        .confined([std::env::temp_dir()], Sockets::None)
        .timeout(PATIENCE)
        .most_output(MOST)
        .cancel(with.cancel)
        .run()
        .ok()?
        .or_complaint()
        .ok()?;
    let (before, picture) = if answer.starts_with(b"P7") {
        (&[][..], answer.as_slice())
    } else {
        let end = memchr::memchr(b'\n', &answer)? + 1;
        answer.split_at_checked(end)?
    };
    let (pixels, behind) = picture::decode_plain(picture, most)?;
    let said = |bytes: &[u8]| {
        let text = str::from_utf8(bytes).ok()?;
        let mut sides = text.split_whitespace().map(str::parse);
        Some([sides.next()?.ok()?, sides.next()?.ok()?])
    };
    let size = said(before).or_else(|| said(behind));
    Some(Picture {
        size: size.unwrap_or(pixels.size()),
        pixels,
    })
}

/// The format's own program: it writes a PNG, or for raw photos the plain pixels, at half the
/// size, which is quicker and still more than a screen shows.
fn through_own(program: &str, path: &Path, most: u32, with: &Surroundings<'_>) -> Option<Picture> {
    let tool = with
        .tools
        .tool(program)
        .ok()?
        .timeout(PATIENCE)
        .most_output(MOST)
        .cancel(with.cancel);
    let plain: &[&str] = match program {
        "dcraw" => &["-c", "-w", "-h"],
        "dcraw_emu" => &["-w", "-h", "-Z", "-"],
        _ => {
            let out = with.scratch.file("png")?;
            let tool = tool.confined([out.parent()?], Sockets::None);
            let answer = tool.arg(path).arg(&*out).run().ok()?;
            let png = answer
                .ok()
                .then(|| files::read_start(&out, MOST as u64))??;
            return picture::decode(&png, most);
        }
    };
    let tool = tool.confined(NOWHERE, Sockets::None);
    let answer = tool.args(plain).arg(path).run().ok()?;
    let bytes = answer.or_complaint().ok()?;
    picture::decode(&bytes, most)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::encode_png;
    use crate::testing::{Folder, plain};
    use crate::thumbnail::Scratch;
    use maia_base::work::Cancel;

    fn read(folder: &Folder, name: &str) -> Option<Picture> {
        let with = Surroundings {
            tools: &Tools::stand_ins(&folder.join("bin")),
            scratch: &Scratch::new(folder.join("scratch")),
            cancel: &Cancel::new(),
        };
        load(&folder.join(name), 100, &with)
    }

    #[test]
    fn imagemagick_says_the_size_before_or_behind_the_picture() {
        let folder = Folder::new();
        folder.file("[0] -x:y.tif", "what is in the file");
        let pam = "P7\\nWIDTH 2\\nHEIGHT 1\\nDEPTH 3\\nMAXVAL 255\\nENDHDR\\nabcdef";
        let checks = "[ \"$7 $8\" = '-limit disk' ] && [ \"${10}\" = 'tiff:-[0]' ] || exit 1
            [ \"$(cat)\" = 'what is in the file' ] || exit 1";
        for (before, behind) in [("40 20\\n", ""), ("", "40 20\\n")] {
            let script = format!("{checks}\nprintf '{before}{pam}{behind}'");
            folder.script("bin/magick", &script);
            let picture = read(&folder, "[0] -x:y.tif").unwrap();
            assert_eq!((picture.size, picture.pixels.size()), ([40, 20], [2, 1]));
            assert_eq!(picture.pixels.at(1, 0), [b'd', b'e', b'f', 255]);
        }
    }

    #[test]
    fn the_formats_own_program_is_asked_when_imagemagick_cannot() {
        let folder = Folder::new();
        folder.file("a.heic", "heic");
        folder.file("a.nef", "nef");
        let png = encode_png(&plain(200, 100, [5, 6, 7, 255]), &[]).unwrap();
        folder.file("made.png", png);
        folder.script("bin/magick", "exit 1");
        folder.script(
            "bin/heif-dec",
            &format!("cp {}/made.png \"$2\"", folder.display()),
        );
        folder.script(
            "bin/dcraw",
            "[ \"$1$2$3\" = -c-w-h ] && printf 'P6 1 1 255 abc'",
        );
        let heic = read(&folder, "a.heic").unwrap();
        assert_eq!((heic.size, heic.pixels.size()), ([200, 100], [100, 50]));
        assert_eq!(
            read(&folder, "a.nef").unwrap().pixels.at(0, 0),
            [b'a', b'b', b'c', 255]
        );
        let tools = Tools::stand_ins(&folder.join("bin"));
        assert!(can_read(&tools, "HEIC") && !can_read(&tools, "png"));
        std::fs::remove_file(folder.join("bin/magick")).unwrap();
        assert!(can_read(&tools, "avif") && !can_read(&tools, "tiff"));
        assert_eq!(
            missing("tif"),
            Some("Showing TIFF pictures needs ImageMagick")
        );
        assert_eq!(missing("png"), None);
    }
}
