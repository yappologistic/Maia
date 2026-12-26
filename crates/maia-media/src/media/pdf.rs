//! Pages of PDF files, drawn by Poppler.

use std::path::Path;
use std::time::Duration;

use maia_base::Sockets;
use maia_base::tool::{NOWHERE, Tools};
use maia_base::work::Cancel;

use crate::picture::{self, Picture};

/// How long a page may take: a map with a million lines does take a while.
const PATIENCE: Duration = Duration::from_secs(20);
/// The largest side of a page that is drawn, in pixels.
const LARGEST: u32 = 4096;
/// What a page may come to as plain pixels of three bytes, with its header.
const MOST: usize = (LARGEST * LARGEST * 3) as usize + 100;

/// How many pages a PDF has.
pub fn page_count(path: &Path, tools: &Tools, cancel: &Cancel) -> Option<u32> {
    let answer = tools
        .tool("pdfinfo")
        .ok()?
        .arg("--")
        .arg(path)
        .confined(NOWHERE, Sockets::None)
        .timeout(Duration::from_secs(10))
        .most_output(1 << 20)
        .cancel(cancel)
        .run()
        .ok()?;
    let said = String::from_utf8_lossy(&answer.or_complaint().ok()?).into_owned();
    let pages = said.lines().find_map(|line| line.strip_prefix("Pages:"))?;
    pages.trim().parse().ok()
}

/// Draws a page, the first being 1, with a larger side of `side` pixels.
pub fn render_page(
    path: &Path,
    page: u32,
    side: u32,
    tools: &Tools,
    cancel: &Cancel,
) -> Option<Picture> {
    let side = side.clamp(64, LARGEST);
    let page = page.to_string();
    // Without a name for its output it goes to the pipe, as plain pixels: making a PNG only to
    // read it again would take longer than the page.
    let answer = tools
        .tool("pdftoppm")
        .ok()?
        .args(["-f", &page, "-l", &page, "-singlefile", "-scale-to"])
        .args([&side.to_string(), "--"])
        .arg(path)
        .confined(NOWHERE, Sockets::None)
        .timeout(PATIENCE)
        .most_output(MOST)
        .cancel(cancel)
        .run()
        .ok()?;
    picture::decode(&answer.or_complaint().ok()?, side)
}
