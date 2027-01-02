//! Small pictures as the Explorer shows them.

use std::path::Path;
use std::time::Duration;

use maia_base::own::pictures;

use crate::picture::Picture;
use crate::pixels::Pixels;
use crate::thumbnail::Surroundings;

/// One that takes longer is given up on.
const PATIENCE: Duration = Duration::from_secs(20);

/// Whether files with this ending are text whose first page stands for them, which Explorer has
/// for none.
pub(crate) fn has_page(_: &str) -> bool {
    false
}

/// Whether files with this ending can have one, with a codec that the system has or that can be
/// had for it.
pub(crate) fn can(end: &str) -> bool {
    matches!(
        end,
        "heic"
            | "heif"
            | "avif"
            | "tif"
            | "tiff"
            | "jxl"
            | "jxr"
            | "cr2"
            | "cr3"
            | "nef"
            | "arw"
            | "dng"
            | "orf"
            | "rw2"
    ) || matches!(
        end,
        "mp4"
            | "m4v"
            | "mov"
            | "mkv"
            | "webm"
            | "avi"
            | "wmv"
            | "3gp"
            | "mpg"
            | "mpeg"
            | "m2ts"
            | "mp3"
            | "flac"
            | "m4a"
            | "wma"
    ) || matches!(
        end,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
    )
}

/// The picture of the file at `path`, no larger than `side`.
pub(crate) fn make(path: &Path, side: u32, with: &Surroundings<'_>) -> Option<Picture> {
    let made = pictures::of(path, side, PATIENCE, with.cancel)?;
    let [width, height] = made.size;
    let pixels = Pixels::new(width, height, made.rgba)?;
    let said = pictures::said(path, PATIENCE, with.cancel);
    Some(Picture {
        size: said.and_then(|said| said.size).unwrap_or(made.size),
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use maia_base::tool::Tools;
    use maia_base::work::Cancel;

    use super::*;
    use crate::testing::{Folder, sample};
    use crate::thumbnail::Scratch;

    #[test]
    fn the_system_makes_a_picture_of_a_photo() {
        // Where Windows is only played it makes none.
        if maia_testkit::is_played() {
            return;
        }
        let folder = Folder::new();
        let with = Surroundings {
            tools: &Tools::stand_ins(&folder),
            scratch: &Scratch::new(folder.join("scratch")),
            cancel: &Cancel::new(),
        };
        let path = folder.file("a photo.jpg", sample("full-colour.jpg"));
        let ours = crate::picture::load(&path, 64).unwrap();
        let theirs = make(&path, 64, &with).unwrap();
        assert_eq!(theirs.size, ours.size);
        let [width, height] = theirs.pixels.size();
        assert!((32..=64).contains(&width.max(height)));
        let middle = |pixels: &Pixels| pixels.at(pixels.width() / 2, pixels.height() / 2);
        let (ours, theirs) = (middle(&ours.pixels), middle(&theirs.pixels));
        let is_near = ours.iter().zip(theirs).all(|(a, b)| a.abs_diff(b) < 40);
        assert!(is_near, "{ours:?} {theirs:?}");
    }
}
