//! Small pictures by Quick Look, which the Finder has its own from.

use std::fs;
use std::path::Path;
use std::time::Duration;

use maia_base::Sockets;
use maia_base::files;

use crate::picture::{self, Picture};
use crate::thumbnail::Surroundings;

/// One that takes longer is given up on.
const PATIENCE: Duration = Duration::from_secs(20);
/// The largest picture taken from it.
const LARGEST: u64 = 64 << 20;

/// Whether files with this ending can have one.
pub(crate) fn can(end: &str) -> bool {
    is_photo(end)
        || matches!(
            end,
            "mp4" | "m4v" | "mov" | "3gp" | "mpg" | "mpeg" | "avi" | "mp3" | "m4a" | "aac"
        )
        || matches!(
            end,
            "pdf" | "doc" | "docx" | "rtf" | "odt" | "xls" | "xlsx" | "ppt" | "pptx"
        )
        || matches!(end, "pages" | "numbers" | "key")
}

fn is_photo(end: &str) -> bool {
    matches!(
        end,
        "heic"
            | "heif"
            | "avif"
            | "tif"
            | "tiff"
            | "jxl"
            | "cr2"
            | "cr3"
            | "nef"
            | "arw"
            | "dng"
            | "orf"
            | "rw2"
    )
}

/// The picture of the file at `path`, no larger than `side`.
pub(crate) fn make(path: &Path, side: u32, with: &Surroundings<'_>) -> Option<Picture> {
    if files::is_elsewhere(&fs::metadata(path).ok()?) {
        return None;
    }
    let out = with.scratch.file("pictures")?;
    fs::create_dir(&*out).ok()?;
    let answer = with.tools.tool("qlmanage").ok()?;
    let answer = answer
        .args(["-t", "-s", &side.to_string(), "-o"])
        .arg(&*out)
        .arg(path)
        // What it works with lies among the temporary files.
        .confined([&*out, &std::env::temp_dir()], Sockets::Own)
        .timeout(PATIENCE)
        .most_output(1 << 20)
        .cancel(with.cancel)
        .run();
    answer.ok()?;
    // It says that all went well when nothing was made too.
    let made = fs::read_dir(&*out).ok()?.flatten().next()?;
    let made = picture::decode(&files::read_start(&made.path(), LARGEST)?, side)?;
    let end = path.extension()?.to_string_lossy().to_lowercase();
    let whole = is_photo(&end).then(|| size(path, with)).flatten();
    Some(Picture {
        size: whole.map_or(made.size, |size| like(size, made.size)),
        pixels: made.pixels,
    })
}

/// How large a photo is, as it was stored.
fn size(path: &Path, with: &Surroundings<'_>) -> Option<[u32; 2]> {
    let tool = with.tools.tool("sips").ok()?;
    let answer = tool
        .args(["-g", "pixelWidth", "-g", "pixelHeight"])
        .arg(path)
        .confined(maia_base::tool::NOWHERE, Sockets::None)
        .timeout(PATIENCE)
        .most_output(64 << 10)
        .cancel(with.cancel)
        .run();
    let said = answer.ok()?.text();
    let number = |name: &str| {
        let line = said.lines().find_map(|line| line.trim().strip_prefix(name));
        line?.trim_start_matches(':').trim().parse().ok()
    };
    Some([number("pixelWidth")?, number("pixelHeight")?])
}

/// `size` the way up that `shown` is: a camera held upright stores its photos lying down.
fn like([width, height]: [u32; 2], shown: [u32; 2]) -> [u32; 2] {
    let is_turned = (width > height) != (shown[0] > shown[1]) && width != height;
    if is_turned && shown[0] != shown[1] {
        [height, width]
    } else {
        [width, height]
    }
}

#[cfg(test)]
mod tests {
    use maia_base::tool::Tools;
    use maia_base::work::Cancel;

    use super::*;
    use crate::testing::{Folder, sample};
    use crate::thumbnail::Scratch;

    #[test]
    fn quick_look_makes_a_picture_and_leaves_nothing() {
        let folder = Folder::new();
        let with = Surroundings {
            tools: &Tools::system(),
            scratch: &Scratch::new(folder.join("scratch")),
            cancel: &Cancel::new(),
        };
        let photo = folder.file("a photo.jpg", sample("full-colour.jpg"));
        let tiff = folder.join("a.tiff");
        let sips = Tools::system().tool("sips").unwrap();
        let sips = sips.args(["-s", "format", "tiff"]).arg(&photo);
        assert!(sips.arg("--out").arg(&tiff).run().unwrap().ok());
        let whole = picture::load(&photo, 1000).unwrap().size;
        let Some(made) = make(&tiff, 64, &with) else {
            let out = folder.join("out");
            fs::create_dir(&out).unwrap();
            let ask = |file: &Path| {
                let tool = Tools::system().tool("qlmanage").unwrap();
                tool.args(["-t", "-s", "64", "-o"]).arg(&out).arg(file)
            };
            let free = ask(&tiff).run();
            let temp = std::env::temp_dir();
            let shut = ask(&photo).confined([&out, &temp], Sockets::Own).run();
            let made: Vec<_> = fs::read_dir(&out).unwrap().flatten().collect();
            panic!("free: {free:#?}\nshut in: {shut:#?}\nmade: {made:?}");
        };
        assert_eq!(made.size, whole);
        let [width, height] = made.pixels.size();
        assert!((32..=64).contains(&width.max(height)));
        assert_eq!(make(&folder.file("a.mp4", "no film"), 64, &with), None);
        assert_eq!(fs::read_dir(folder.join("scratch")).unwrap().count(), 0);
    }

    #[test]
    fn a_photo_is_as_large_as_it_is_shown() {
        assert_eq!(like([400, 300], [30, 40]), [300, 400]);
        assert_eq!(like([400, 300], [40, 30]), [400, 300]);
        assert_eq!(like([400, 300], [40, 40]), [400, 300]);
    }
}
