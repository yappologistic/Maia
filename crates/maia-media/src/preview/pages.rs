//! Documents and comics, page by page.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use maia_base::Wake;
use maia_base::tool::Tools;
use maia_base::work::{Cancel, CancelOnDrop, Pool, lock};

use crate::books::{self, Archive};
use crate::media::Pdf;
use crate::office;
use crate::pixels::{self, Pixels};

/// Pages are drawn in steps of so many pixels, not anew for every pixel a window grows.
const STEP: u32 = 128;
/// The sides they are drawn in, in pixels.
const SMALLEST: u32 = 256;
const LARGEST: u32 = 2560;
/// Pages kept: the one that is shown, the next, and those just before.
const MOST_KEPT: usize = 4;

/// What has pages.
#[derive(Clone, Debug)]
pub enum Document {
    /// A PDF file.
    Pdf(PathBuf),
    /// An office document, and the folder that converted ones are kept in.
    Office(PathBuf, PathBuf),
    /// An archive of pictures, and how it is read.
    Comic(PathBuf, Arc<dyn Archive>),
}

/// A page that was drawn.
#[derive(Clone, Debug)]
pub struct Page {
    /// Another number for every one that was drawn.
    pub id: u64,
    /// Which it is. The first is 1.
    pub number: u32,
    /// How it looks.
    pub pixels: Pixels,
}

/// What there is to show.
#[derive(Clone, Debug)]
pub enum Shown {
    /// It is being opened, or its first page drawn.
    Loading,
    /// The page, or the one before it while that is drawn.
    Page(Page),
    /// Why there is nothing.
    Failed(String),
}

/// The pages of one document. Dropping it ends what is still being drawn.
#[derive(Debug)]
pub struct Pages {
    shared: Arc<Shared>,
    pool: Pool,
    _cancel: CancelOnDrop,
    page: u32,
    /// What was shown last. It stays until the next is there.
    last: Option<Page>,
}

#[derive(Debug)]
struct Shared {
    document: Document,
    tools: Tools,
    wake: Wake,
    cancel: Cancel,
    /// The open document. It is opened once and not for every page.
    opened: OnceLock<Result<(Opened, u32), String>>,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    count: Option<Result<u32, String>>,
    /// The page to be shown and the one after it, with the side to draw them in.
    wanted: Vec<(u32, u32)>,
    /// None for a page that cannot be drawn. The one drawn last is at the end.
    drawn: Vec<(u32, u32, Option<Page>)>,
    drawing: Option<((u32, u32), Cancel)>,
    working: bool,
}

/// What a page is drawn from, once the document is open.
#[derive(Debug)]
enum Opened {
    Pdf(Pdf),
    Comic(Vec<PathBuf>),
}

/// The larger side in pixels that a page is drawn with for a place of this size.
pub fn page_side(place: [f32; 2], pixel_ratio: f32) -> u32 {
    // Most pages have the shape of a sheet of paper, upright or not.
    const SHEET: f32 = 1.414;
    let [width, height] = place;
    let upright = height.min(width * SHEET);
    let lying = width.min(height * SHEET);
    let pixels = (upright.max(lying) * pixel_ratio).ceil().max(0.0) as u32;
    pixels.clamp(SMALLEST, LARGEST).next_multiple_of(STEP)
}

impl Pages {
    /// Begins to open a document at its first page.
    pub fn new(document: Document, tools: &Tools, wake: Wake) -> Self {
        let cancel = Cancel::new();
        let shared = Arc::new(Shared {
            document,
            tools: tools.clone(),
            wake,
            cancel: cancel.clone(),
            opened: OnceLock::new(),
            state: Mutex::new(State {
                working: true,
                ..State::default()
            }),
        });
        let pool = Pool::new("pages", 1);
        let opening = Arc::clone(&shared);
        pool.run(move || opening.work());
        Self {
            shared,
            pool,
            _cancel: CancelOnDrop(cancel),
            page: 1,
            last: None,
        }
    }

    /// How many pages there are, once that is known.
    pub fn count(&self) -> Option<u32> {
        lock(&self.shared.state).count.clone()?.ok()
    }

    /// The page that is to be shown. The first is 1.
    pub fn page(&self) -> u32 {
        self.page
    }

    /// Goes to a page, or as near to it as there are pages.
    pub fn go_to(&mut self, page: u32) {
        self.page = page.clamp(1, self.count().unwrap_or(1).max(1));
    }

    /// Goes so many pages on, or back.
    pub fn turn(&mut self, by: i32) {
        self.go_to(self.page.saturating_add_signed(by));
    }

    /// What to show in a place that wants pages of this larger side, see [`page_side`]. To be
    /// called for every frame; it never blocks.
    pub fn show(&mut self, side: u32) -> Shown {
        let mut state = lock(&self.shared.state);
        let count = match &state.count {
            None => return Shown::Loading,
            Some(Err(why)) => return Shown::Failed(why.clone()),
            Some(Ok(count)) => *count,
        };
        let next = Some(self.page + 1).filter(|next| *next <= count);
        let wanted = [Some(self.page), next].into_iter().flatten();
        state.wanted = wanted.map(|page| (page, side)).collect();
        if let Some((drawing, cancel)) = &state.drawing
            && !state.wanted.contains(drawing)
        {
            cancel.cancel();
        }
        if !state.working && state.next().is_some() {
            state.working = true;
            let shared = Arc::clone(&self.shared);
            self.pool.run(move || shared.work());
        }
        let drawn = |sharp: bool| {
            let mut pages = state.drawn.iter().rev();
            pages.find(|(page, at, _)| *page == self.page && (!sharp || *at == side))
        };
        // The page in another size will do until it is there in this one.
        match drawn(true).or_else(|| drawn(false)) {
            Some((_, _, Some(page))) => self.last = Some(page.clone()),
            Some((_, _, None)) => {
                self.last = None;
                return Shown::Failed("This page can't be shown".to_owned());
            }
            None => {}
        }
        self.last.clone().map_or(Shown::Loading, Shown::Page)
    }
}

impl State {
    fn next(&self) -> Option<(u32, u32)> {
        let drawn = |page: &(u32, u32)| {
            let mut pages = self.drawn.iter();
            pages.any(|(number, side, _)| (*number, *side) == *page)
        };
        self.wanted.iter().copied().find(|page| !drawn(page))
    }
}

impl Shared {
    /// Opens the document and draws pages until all that are wanted are there.
    fn work(&self) {
        let open = || self.document.open(&self.tools, &self.cancel);
        let opened = self.opened.get_or_init(open);
        let mut state = lock(&self.state);
        if state.count.is_none() {
            state.count = Some(
                opened
                    .as_ref()
                    .map(|(_, count)| *count)
                    .map_err(Clone::clone),
            );
            self.wake.wake();
        }
        let Ok((source, _)) = opened else {
            state.working = false;
            return;
        };
        drop(state);
        loop {
            let mut state = lock(&self.state);
            let Some(wanted) = state.next().filter(|_| !self.cancel.is_cancelled()) else {
                state.working = false;
                return;
            };
            let cancel = Cancel::new();
            state.drawing = Some((wanted, cancel.clone()));
            drop(state);
            let pixels = self.draw(source, wanted, &cancel);
            let mut state = lock(&self.state);
            state.drawing = None;
            if pixels.is_none() && cancel.is_cancelled() {
                continue;
            }
            let (number, side) = wanted;
            let page = pixels.map(|pixels| Page {
                id: pixels::number(),
                number,
                pixels,
            });
            state.drawn.push((number, side, page));
            if state.drawn.len() > MOST_KEPT {
                state.drawn.remove(0);
            }
            drop(state);
            self.wake.wake();
        }
    }

    fn draw(&self, source: &Opened, (page, side): (u32, u32), cancel: &Cancel) -> Option<Pixels> {
        let picture = match (source, &self.document) {
            (Opened::Pdf(pdf), _) => pdf.draw(page, side, &self.tools, cancel),
            (Opened::Comic(pages), Document::Comic(path, archive)) => {
                let member = pages.get(page as usize - 1)?;
                books::comic_page(
                    &|member, most| archive.read(path, member, most),
                    member,
                    side,
                )
            }
            _ => None,
        };
        Some(picture?.pixels)
    }
}

impl Document {
    /// What its pages are drawn from and how many there are, or why it cannot be shown.
    fn open(&self, tools: &Tools, cancel: &Cancel) -> Result<(Opened, u32), String> {
        let pdf = |path: &Path| {
            let pdf = Pdf::open(path, tools, cancel).filter(|pdf| pdf.pages() > 0);
            let pdf = pdf.ok_or("Can't render this PDF")?;
            let count = pdf.pages();
            Ok((Opened::Pdf(pdf), count))
        };
        match self {
            Self::Pdf(path) => pdf(path),
            Self::Office(path, cache) => pdf(&office::to_pdf(path, cache, tools, cancel)?),
            Self::Comic(path, archive) => {
                let pages = books::comic_pages(archive.files(path)?);
                if pages.is_empty() {
                    return Err("Can't show this comic".to_owned());
                }
                let count = u32::try_from(pages.len()).unwrap_or(u32::MAX);
                Ok((Opened::Comic(pages), count))
            }
        }
    }
}
