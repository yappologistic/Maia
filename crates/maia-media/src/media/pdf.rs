//! Pages of PDF files, drawn by the system where it can, and by Poppler.

use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::Sockets;
use maia_base::tool::{NOWHERE, Tools};
use maia_base::work::Cancel;

use crate::picture::{self, Picture};
use crate::sys;

/// How long a page may take: a map with a million lines does take a while.
const PATIENCE: Duration = Duration::from_secs(20);
/// The largest side of a page that is drawn, in pixels.
const LARGEST: u32 = 4096;
/// What a page may come to as plain pixels of three bytes, with its header.
const MOST: usize = (LARGEST * LARGEST * 3) as usize + 100;

/// A PDF that could be opened.
#[derive(Debug)]
pub struct Pdf(Drawn);

/// Who draws its pages.
#[derive(Debug)]
enum Drawn {
    System(sys::pdf::Pdf),
    Poppler { path: PathBuf, pages: u32 },
}

impl Pdf {
    /// Whether there is something that draws pages.
    pub fn can(tools: &Tools) -> bool {
        sys::pdf::CAN || tools.have("pdftoppm")
    }

    /// Opens the one at `path`. Blocks.
    pub fn open(path: &Path, tools: &Tools, cancel: &Cancel) -> Option<Self> {
        if let Some(pdf) = sys::pdf::Pdf::open(path, tools, cancel) {
            return Some(Self(Drawn::System(pdf)));
        }
        let pages = count(path, tools, cancel)?;
        let path = path.to_owned();
        Some(Self(Drawn::Poppler { path, pages }))
    }

    /// How many pages it has.
    pub fn pages(&self) -> u32 {
        match &self.0 {
            Drawn::System(pdf) => pdf.pages(),
            Drawn::Poppler { pages, .. } => *pages,
        }
    }

    /// Draws a page, the first being 1, with a larger side of `side` pixels. Blocks.
    pub fn draw(&self, page: u32, side: u32, tools: &Tools, cancel: &Cancel) -> Option<Picture> {
        let side = side.clamp(64, LARGEST);
        match &self.0 {
            Drawn::System(pdf) => pdf.draw(page, side, tools, cancel),
            Drawn::Poppler { path, .. } => draw(path, page, side, tools, cancel),
        }
    }
}

fn count(path: &Path, tools: &Tools, cancel: &Cancel) -> Option<u32> {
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

fn draw(path: &Path, page: u32, side: u32, tools: &Tools, cancel: &Cancel) -> Option<Picture> {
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
