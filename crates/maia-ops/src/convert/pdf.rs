//! A PDF of pictures, one on each page. Its pages are JPEGs as they are: ImageMagick's own way to
//! write PDFs is switched off on many systems.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

/// A4 in points.
const PAGE: [f64; 2] = [595.28, 841.89];
/// Left free around each picture.
const MARGIN: f64 = 28.0;
/// Where the size of a JPEG is found, at the latest. Those here are made by ImageMagick without
/// anything a camera adds.
const HEAD: u64 = 1 << 20;

/// Width, height and number of colours of a JPEG, from its start.
fn size_of(jpeg: &[u8]) -> Option<([u16; 2], u8)> {
    let mut rest = jpeg.strip_prefix(b"\xff\xd8")?;
    loop {
        let (&marker, after) = rest.strip_prefix(b"\xff")?.split_first()?;
        // One that only fills, and those without a length.
        if marker == 0xff {
            rest = rest.get(1..)?;
            continue;
        }
        if matches!(marker, 0x01 | 0xd0..=0xd7) {
            rest = after;
            continue;
        }
        let length = usize::from(u16::from_be_bytes(*after.first_chunk()?));
        // Where a frame begins, but not the tables that are numbered among them.
        if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            let [height, width, colours] = [after.get(3..5)?, after.get(5..7)?, after.get(7..8)?];
            let side = |bytes: &[u8]| Some(u16::from_be_bytes(*bytes.first_chunk()?));
            let (width, height) = (side(width)?, side(height)?);
            return (width > 0 && height > 0).then_some(([width, height], *colours.first()?));
        }
        rest = after.get(length.max(2)..)?;
    }
}

/// The page for a picture, on its side for a wide one, and where the picture is on it: left,
/// bottom, width, height.
fn page_for([width, height]: [u16; 2]) -> ([f64; 2], [f64; 4]) {
    let [short, long] = PAGE;
    let page = if width > height { [long, short] } else { PAGE };
    let (width, height) = (f64::from(width), f64::from(height));
    let room = page.map(|side| side - 2.0 * MARGIN);
    let by = (room[0] / width).min(room[1] / height);
    let (width, height) = (width * by, height * by);
    let place = [
        (page[0] - width) / 2.0,
        (page[1] - height) / 2.0,
        width,
        height,
    ];
    (page, place)
}

/// Counts what is written, as a PDF ends in a list of where its parts begin.
struct Parts<W> {
    out: W,
    written: u64,
    starts: Vec<u64>,
}

impl<W: Write> Parts<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.written += bytes.len() as u64;
        self.out.write_all(bytes)
    }

    fn part(&mut self, text: &str) -> io::Result<()> {
        self.starts.push(self.written);
        let number = self.starts.len();
        self.write(format!("{number} 0 obj\n{text}").as_bytes())
    }

    fn end(&mut self) -> io::Result<()> {
        self.write(b"\nendobj\n")
    }
}

/// Writes a PDF of the JPEGs at `pages` to `out`. They are read as they are written, so an album
/// takes no more memory than a page.
pub(super) fn write(pages: &[PathBuf], out: impl Write) -> io::Result<()> {
    let mut parts = Parts {
        out,
        written: 0,
        starts: Vec::new(),
    };
    parts.write(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")?;
    parts.part("<< /Type /Catalog /Pages 2 0 R >>")?;
    parts.end()?;
    // Three parts for each page, after these two.
    let pages_at: Vec<String> = (0..pages.len())
        .map(|page| format!("{} 0 R", 3 + 3 * page))
        .collect();
    let (all, count) = (pages_at.join(" "), pages.len());
    parts.part(&format!("<< /Type /Pages /Kids [{all}] /Count {count} >>"))?;
    parts.end()?;
    for (page, path) in pages.iter().enumerate() {
        let mut jpeg = File::open(path)?;
        let mut start = Vec::new();
        (&jpeg).take(HEAD).read_to_end(&mut start)?;
        jpeg.seek(SeekFrom::Start(0))?;
        let (size, colours) =
            size_of(&start).ok_or_else(|| io::Error::other("ImageMagick made no picture of it"))?;
        let space = match colours {
            1 => "/DeviceGray",
            4 => "/DeviceCMYK",
            _ => "/DeviceRGB",
        };
        let ([page_width, page_height], [left, bottom, width, height]) = page_for(size);
        let (drawing, picture) = (4 + 3 * page, 5 + 3 * page);
        parts.part(&format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_width:.2} {page_height:.2}] \
             /Resources << /XObject << /Im0 {picture} 0 R >> >> /Contents {drawing} 0 R >>"
        ))?;
        parts.end()?;
        let draw = format!("q {width:.2} 0 0 {height:.2} {left:.2} {bottom:.2} cm /Im0 Do Q");
        let length = draw.len();
        parts.part(&format!(
            "<< /Length {length} >>\nstream\n{draw}\nendstream"
        ))?;
        parts.end()?;
        let length = jpeg.metadata()?.len();
        let [width, height] = size;
        parts.part(&format!(
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace {space} \
             /BitsPerComponent 8 /Filter /DCTDecode /Length {length} >>\nstream\n"
        ))?;
        parts.written += io::copy(&mut jpeg.take(length), &mut parts.out)?;
        parts.write(b"\nendstream")?;
        parts.end()?;
    }
    let list = parts.written;
    let count = parts.starts.len() + 1;
    parts.write(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes())?;
    for start in std::mem::take(&mut parts.starts) {
        parts.write(format!("{start:010} 00000 n \n").as_bytes())?;
    }
    let end = format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{list}\n%%EOF\n");
    parts.write(end.as_bytes())?;
    parts.out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jpeg_says_its_size() {
        let jpeg =
            b"\xff\xd8\xff\xe0\0\x04ab\xff\xff\xc4\0\x02\xff\xc2\0\x11\x08\0\x3c\0\x5a\x03rest";
        assert_eq!(size_of(jpeg), Some(([90, 60], 3)));
        for cut in 0..jpeg.len() - 4 {
            assert_eq!(size_of(&jpeg[..cut]), None, "{cut}");
        }
        assert_eq!(size_of(b"\xff\xd8\xff\xe0\0\0\xff\xe0\0\0"), None);
    }

    #[test]
    fn a_picture_lies_in_the_middle_of_its_page() {
        let (page, [left, bottom, width, height]) = page_for([1000, 500]);
        assert_eq!(page, [841.89, 595.28]);
        assert!((width / height - 2.0).abs() < 1e-9 && (left - MARGIN).abs() < 1e-9);
        assert!((bottom * 2.0 + height - page[1]).abs() < 1e-9);
        let (page, [left, bottom, width, _]) = page_for([10, 4000]);
        assert_eq!(page, PAGE);
        assert!(left > MARGIN && width < 10.0 && (bottom - MARGIN).abs() < 1e-9);
    }
}
