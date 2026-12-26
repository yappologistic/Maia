//! ImageMagick, for turning, resizing and converting pictures.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use maia_base::Sockets;
use maia_base::files::{open_plain, read_exact_at};
use maia_base::tool::{Tool, Tools};

use crate::job::program::{Program, Said};
use crate::job::state::State;

/// How much of a picture tells what it is.
const START: u64 = 64;
/// What is kept of what it prints: two numbers and a word.
const MOST_PRINTED: usize = 4 << 10;

/// Its command: `magick` since version 7, `convert` before.
pub(crate) fn command(tools: &Tools) -> Option<&'static str> {
    ["magick", "convert"]
        .into_iter()
        .find(|name| tools.have(name))
}

/// A picture, open, and what it is by its first bytes.
#[derive(Debug)]
pub(crate) struct Picture {
    file: File,
    format: &'static str,
}

impl Picture {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        let file = open_plain(path).ok_or_else(|| io::Error::other("it can't be read"))?;
        let mut start = Vec::new();
        (&file).take(START).read_to_end(&mut start)?;
        let format = format(&start).ok_or_else(|| {
            io::Error::other("it is not a picture, or not of a kind that can be read")
        })?;
        Ok(Self { file, format })
    }

    /// Its file, to be read from the start.
    fn input(mut self) -> io::Result<File> {
        self.file.seek(SeekFrom::Start(0))?;
        Ok(self.file)
    }

    /// Whether a file of its kind can hold several pictures: pages, or the steps of one that
    /// moves.
    pub(crate) fn may_be_several(&self) -> bool {
        matches!(self.format, "GIF" | "TIFF" | "TIFF64" | "WEBP")
    }

    /// Whether it is a PNG that moves. ImageMagick reads the first of its pictures and drops the
    /// others without a word.
    pub(crate) fn is_moving_png(&self) -> io::Result<bool> {
        /// More parts than any real one has before its first picture.
        const MOST: usize = 10_000;
        if self.format != "PNG" {
            return Ok(false);
        }
        // Each part is its length, a name of four letters, that many bytes and a checksum.
        let mut at = 8_u64;
        for _ in 0..MOST {
            let (mut length, mut name) = ([0; 4], [0; 4]);
            read_exact_at(&self.file, &mut length, at)?;
            read_exact_at(&self.file, &mut name, at + 4)?;
            match &name {
                b"acTL" => return Ok(true),
                b"IDAT" => return Ok(false),
                _ => at += 12 + u64::from(u32::from_be_bytes(length)),
            }
        }
        Err(io::Error::other("it is not a picture"))
    }

    /// Whether it is of the kind that `libheif` knows better.
    pub(crate) fn is_heif(&self) -> bool {
        matches!(self.format, "HEIC" | "AVIF")
    }
}

/// What ImageMagick calls the kind of picture that starts so. It is told, and never left to
/// guess: among what it knows by itself are scripts that read other files.
fn format(start: &[u8]) -> Option<&'static str> {
    let is = |magic: &[u8]| start.starts_with(magic);
    if is(b"\xff\xd8\xff") {
        Some("JPEG")
    } else if is(b"\x89PNG\r\n\x1a\n") {
        Some("PNG")
    } else if is(b"GIF8") {
        Some("GIF")
    } else if is(b"BM") {
        Some("BMP")
    } else if is(b"II*\0") || is(b"MM\0*") {
        Some("TIFF")
    } else if is(b"II+\0") || is(b"MM\0+") {
        Some("TIFF64")
    } else if is(b"RIFF") && start.get(8..12) == Some(b"WEBP") {
        Some("WEBP")
    } else if start.get(4..8) == Some(b"ftyp") {
        let mut brands = start.get(8..).unwrap_or_default().chunks(4);
        let still = |brand: &[u8]| {
            matches!(
                brand,
                b"mif1" | b"msf1" | b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx"
            )
        };
        if brands
            .clone()
            .any(|brand| matches!(brand, b"avif" | b"avis"))
        {
            Some("AVIF")
        } else {
            brands.any(still).then_some("HEIC")
        }
    } else {
        None
    }
}

/// How `picture` is read: from its open file, so that no name can be taken for something else.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Reading {
    /// It is known to be made smaller than this on both sides, so a JPEG need not be read whole.
    pub(crate) within: Option<[u32; 2]>,
    /// Every picture in the file is wanted: what comes out takes its place.
    pub(crate) whole: bool,
    /// Others are read at the same time, so it keeps to one processor.
    pub(crate) beside_others: bool,
}

/// Runs ImageMagick on `picture` with `args`, and writes what comes out as a `format` to `to`.
pub(crate) fn write(
    tools: &Tools,
    state: &State,
    picture: Picture,
    reading: Reading,
    args: &[&str],
    (format, to): (&str, File),
) -> io::Result<()> {
    // Of several pictures in one file, such as the steps of a moving one, a copy has them all
    // only in the one kind that everything shows moving.
    let all = reading.whole || picture.format == "GIF" && format == "GIF";
    let of = if all { "-" } else { "-[0]" };
    let tool = tool(tools, reading)?;
    let tool = match reading.within {
        // Twice as large as needed leaves enough to make it smaller well.
        Some([width, height]) if picture.format == "JPEG" => {
            let hint = format!(
                "jpeg:size={}x{}",
                width.saturating_mul(2),
                height.saturating_mul(2)
            );
            tool.args(["-define", &hint])
        }
        _ => tool,
    };
    let tool = tool.arg(format!("{}:{of}", picture.format)).args(args);
    let tool = tool.arg(format!("{format}:-"));
    let written = to.try_clone()?;
    let program = Program::new(state, tool).input(picture.input()?).output(to);
    let ended = program.run(|_| false)?;
    if !ended.ok {
        return Err(complaint(&ended.complaint));
    }
    if written.metadata()?.len() == 0 {
        return Err(io::Error::other("nothing came out"));
    }
    Ok(())
}

/// How many pictures are in the file of `picture`, without reading all of them.
pub(crate) fn count(tools: &Tools, state: &State, picture: Picture) -> io::Result<usize> {
    let tool = tool(tools, Reading::default())?.arg("-ping");
    let tool = tool.arg(format!("{}:-", picture.format));
    let tool = tool.args(["-format", "%s\n", "info:"]);
    let mut count = 0;
    let ended = Program::new(state, tool)
        .input(picture.input()?)
        .run(|line| {
            count += usize::from(matches!(line, Said::Out(line) if !line.is_empty()));
            false
        })?;
    if count == 0 {
        return Err(complaint(&ended.complaint));
    }
    Ok(count)
}

/// Width and height of `picture` the right way up, without reading all of it.
pub(crate) fn size(tools: &Tools, state: &State, picture: Picture) -> io::Result<[u32; 2]> {
    let tool = tool(tools, Reading::default())?.arg("-ping");
    let tool = tool.arg(format!("{}:-[0]", picture.format));
    let tool = tool.args(["-format", "%w %h %[orientation]\n", "info:"]);
    let mut said = Vec::new();
    let ended = Program::new(state, tool)
        .input(picture.input()?)
        .run(|line| {
            if let Said::Out(line) = line
                && said.len() + line.len() < MOST_PRINTED
            {
                said.extend_from_slice(line);
                said.push(b'\n');
            }
            false
        })?;
    let said = String::from_utf8_lossy(&said);
    let mut words = said.split_whitespace();
    let mut side = || words.next()?.parse::<u32>().ok().filter(|&side| side > 0);
    let (width, height) = (side(), side());
    let (Some(width), Some(height)) = (width, height) else {
        return Err(complaint(&ended.complaint));
    };
    // Those that lie on their side.
    let on_side = ["LeftTop", "RightTop", "RightBottom", "LeftBottom"];
    let lies = words.next().is_some_and(|word| on_side.contains(&word));
    Ok(if lies {
        [height, width]
    } else {
        [width, height]
    })
}

fn tool(tools: &Tools, reading: Reading) -> io::Result<Tool> {
    let command =
        command(tools).ok_or_else(|| io::Error::other("changing pictures needs ImageMagick"))?;
    // What does not fit in memory it puts into the folder for temporary files.
    let tool = tools.tool(command)?;
    let tool = tool.confined([std::env::temp_dir()], Sockets::None);
    Ok(if reading.beside_others {
        tool.env("MAGICK_THREAD_LIMIT", "1")
    } else {
        tool
    })
}

/// The first thing it complains about, without its own name and without the place in its source
/// (" @ error/constitute.c/…") that is there for programmers.
fn complaint(said: &str) -> io::Error {
    let first = said.lines().map(str::trim).find(|line| !line.is_empty());
    let first = first.unwrap_or("ImageMagick gave no reason");
    let first = first.split(" @ ").next().unwrap_or(first);
    let first = match first.split_once(": ") {
        Some((program, reason)) if !program.contains(' ') => reason,
        _ => first,
    };
    io::Error::other(first.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_what_its_first_bytes_say() {
        for (start, expected) in [
            (&b"\xff\xd8\xff\xe0"[..], Some("JPEG")),
            (b"RIFF\0\0\0\0WEBPVP8 ", Some("WEBP")),
            (b"RIFF\0\0\0\0WAVE", None),
            (b"\0\0\0\x18ftypmif1\0\0\0\0mif1heic", Some("HEIC")),
            (b"\0\0\0\x18ftypmif1\0\0\0\0mif1avif", Some("AVIF")),
            (b"\0\0\0\x18ftypisom\0\0\0\0isom", None),
            (b"push graphic-context", None),
            (b"<svg xmlns", None),
            (b"%!PS", None),
            (b"", None),
        ] {
            assert_eq!(format(start), expected, "{}", start.escape_ascii());
        }
    }

    #[test]
    fn a_complaint_is_what_a_person_can_read() {
        let said = "convert-im6.q16: improper image header `' @ error/png.c/ReadPNGImage/4099.\nx";
        assert_eq!(complaint(said).to_string(), "improper image header `'");
        assert_eq!(complaint("").to_string(), "ImageMagick gave no reason");
    }
}
