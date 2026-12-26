//! Documents in Markdown, laid out.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use maia_base::say;
use maia_base::work::lock;
use maia_media::thumbnail::Wanted;
use maia_text::markdown::{self, Destination};
use maia_ui::{icons, line, notice, style, words};
use rune::image::Image;
use rune::{Cursor, El, Key, KeyEvent, ScrollPos, ScrollSpec, Tx};
use rune_kit::Markdown;

use super::kit;
use super::paper::Letters;
use super::show::{Place, Show};
use crate::app::App;
use crate::panels::Id;
use crate::popup::Lines;

/// Points at the sides of a document, and above and below it.
const PAD: [f32; 2] = [18.0, 14.0];
/// Lines longer than this are hard to read.
const WIDEST: f32 = 760.0;
/// The largest side of a picture in a document, in pixels.
const PICTURE: f32 = 760.0;

/// A document that can be drawn.
pub struct Document {
    page: Arc<markdown::Page>,
    file: PathBuf,
    /// When each of its pictures was changed.
    times: HashMap<PathBuf, Option<SystemTime>>,
    pictures: Mutex<Pictures>,
}

/// The pictures of a document as the framework wants them, by the number of their thumbnail.
#[derive(Default)]
struct Pictures {
    made: HashMap<u64, Image>,
    /// How many of them could be drawn when that was last looked at.
    drawn: usize,
}

impl Document {
    /// Of a page of the file at `path`. Blocks: it looks at the pictures.
    pub fn new(page: markdown::Page, path: &Path) -> Self {
        let time = |path: &Path| path.metadata().ok()?.modified().ok();
        let times = page
            .pictures
            .values()
            .map(|picture| (picture.path.clone(), time(&picture.path)));
        Self {
            times: times.collect(),
            page: Arc::new(page),
            file: path.to_owned(),
            pictures: Mutex::default(),
        }
    }

    /// Whether the end of the file is missing.
    pub fn is_cut(&self) -> bool {
        self.page.is_cut
    }

    /// Asks for its pictures for the view with the number `view`.
    pub fn want_pictures(&self, app: &App, view: u64) {
        let pictures = &app.engines.pictures;
        let side = pictures.side(PICTURE);
        let wanted = self.times.iter().map(|(path, modified)| Wanted {
            path: Arc::from(path.as_path()),
            modified: *modified,
            side,
        });
        pictures.thumbnails.show(view, wanted.collect());
    }

    /// Whether another of its pictures can be drawn now.
    pub fn poll(&self) -> bool {
        let mut pictures = lock(&self.pictures);
        let drawn = pictures.made.values().filter(|image| image.is_ready());
        let drawn = drawn.count();
        drawn != std::mem::replace(&mut pictures.drawn, drawn)
    }

    /// What is drawn in a column `wide` points wide, with text `size` points high.
    pub fn el(self: &Arc<Self>, app: &App, key: &str, size: f32, wide: f32) -> El {
        let letters = Letters::of(app);
        let style = kit::page(&app.look, &letters, size, wide);
        let mut found: HashMap<String, (Image, f32)> = HashMap::new();
        let mut held = lock(&self.pictures);
        let mut kept = HashMap::new();
        for (address, picture) in &self.page.pictures {
            let modified = self.times.get(&picture.path).copied().flatten();
            let Some(small) = app
                .engines
                .pictures
                .thumbnail(&picture.path, modified, PICTURE)
            else {
                continue;
            };
            let image = held.made.remove(&small.id).unwrap_or_else(|| {
                let of = &small.pixels;
                app.inspect
                    .images
                    .rgba(of.width(), of.height(), Arc::clone(of.rgba()))
            });
            kept.insert(small.id, image.clone());
            found.insert(address.clone(), (image, small.size[0] as f32));
        }
        held.made = kept;
        drop(held);
        let widths: HashMap<String, f32> = found
            .iter()
            .map(|(address, (_, wide))| (address.clone(), *wide))
            .collect();
        let links: HashMap<String, String> = self
            .page
            .pictures
            .iter()
            .filter_map(|(address, picture)| Some((address.clone(), picture.link.clone()?)))
            .collect();
        let (document, for_pictures) = (Arc::clone(self), Arc::clone(self));
        let scope = key.to_owned();
        let on_picture = scope.clone();
        let places = self.page.places().map(|at| (at, format!("at{at}")));
        Markdown::new(self.page.text.clone())
            .key(key)
            .block_keys(places)
            .images(move |address| found.get(address).map(|(image, _)| image.clone()))
            .image_frame(move |el, frame| {
                let el = match widths.get(frame.src) {
                    Some(wide) => el.max_w(*wide),
                    None => el,
                };
                let Some(link) = links.get(frame.src).cloned() else {
                    return el.cursor(Cursor::Default);
                };
                let (document, scope) = (Arc::clone(&for_pictures), on_picture.clone());
                el.cursor(Cursor::Pointer)
                    .on_press(move |app: &mut App, tx: &mut Tx| {
                        app.follow_address(&document, &scope, &link, tx);
                    })
            })
            .on_link_tx(move |app: &mut App, link: &str, tx: &mut Tx| {
                app.follow_address(&document, &scope, link, tx);
            })
            .render(&style)
            .w(wide)
    }
}

/// The first page of a book.
pub struct Front {
    /// Its title, or nothing.
    pub title: String,
    /// Who wrote it, or nothing.
    pub author: String,
    /// Its cover, and the number that is known by.
    pub cover: Option<(u64, maia_media::Pixels)>,
}

/// The preview of a document.
pub struct Page {
    /// What stands before its text.
    front: Option<Front>,
    document: Arc<Document>,
    words: usize,
    at: Cell<ScrollPos>,
    has_asked: Cell<bool>,
}

impl Page {
    /// Of a page of the file at `path`. Blocks.
    pub fn new(page: markdown::Page, path: &Path) -> Self {
        Self {
            front: None,
            words: page.text.split_whitespace().count(),
            document: Arc::new(Document::new(page, path)),
            at: Cell::default(),
            has_asked: Cell::new(false),
        }
    }
}

impl Page {
    /// Of a book, with its first page.
    pub fn of_book(front: Front, page: markdown::Page, path: &Path) -> Self {
        Self {
            front: Some(front),
            ..Self::new(page, path)
        }
    }
}

impl Front {
    fn el(&self, app: &App, wide: f32) -> El {
        let look = &app.look;
        let c = &look.colors;
        let cover = self.cover.as_ref().map(|(id, cover)| {
            let shape = cover.height() as f32 / cover.width().max(1) as f32;
            let across = (wide * 0.55).min(220.0).min(280.0 / shape.max(0.1));
            rune::el()
                .size(across, across * shape)
                .radius(look.corner(4.0))
                .shadow(2.0, 10.0, c.shadow)
                .pixels(&app.engines.pictures.textures.of(*id, cover))
                .role("img")
                .label("Cover")
        });
        let said = |text: &str, font: rune::TextStyle, ink| {
            let text = (!text.is_empty()).then(|| text.to_owned());
            text.map(|text| words(text, font, ink).align(rune::Align::Center))
        };
        rune::col()
            .w(wide)
            .py(12.0)
            .gap(8.0)
            .items_center()
            .children(cover)
            .children(said(&self.title, style::TITLE, c.ink).map(|title| title.mt(8.0)))
            .children(said(&self.author, style::TEXT, c.quiet))
    }
}

impl Show for Page {
    fn view(&self, app: &App, at: Place) -> El {
        let look = &app.look;
        let [wide, high] = at.size;
        let size = 14.0 + app.inspect.options.step() as f32;
        let column = (wide - 2.0 * PAD[0]).clamp(40.0, WIDEST);
        let page = self
            .document
            .el(app, &at.key("page"), size.clamp(7.0, 48.0), column);
        let id = at.panel;
        let rest = self.document.is_cut().then(|| {
            let what = "The rest of this document is shown in Source.";
            notice(look, &icons::INFO, look.colors.quiet, what)
        });
        rune::col()
            .key(at.key("scroll"))
            .size(wide, high)
            .scroll(ScrollSpec::default())
            .role("document")
            .label("Document")
            .selection_group(true)
            .px(PAD[0])
            .py(PAD[1])
            .gap(12.0)
            .on_scroll_offset_state(move |app: &mut App, pos, tx| {
                if let Some(page) = app.inspect.show_as::<Self>(id) {
                    page.at.set(pos);
                }
                tx.live_only();
            })
            .children(self.front.as_ref().map(|front| front.el(app, column)))
            .child(page)
            .children(rest)
    }

    fn bar(&self, app: &App, _: Place) -> Vec<El> {
        let count = say::count(self.words, "word", "words");
        let words = line(count, style::META, app.look.colors.quiet);
        vec![words.grow(1.0).min_w(0.0).shrink()]
    }

    fn has_letters(&self) -> bool {
        true
    }

    fn menu(&self, app: &App, _: Id, lines: &mut Lines) {
        super::text::text_sizes(app, lines);
    }

    fn key(&mut self, app: &mut App, at: Id, event: &KeyEvent, tx: &mut Tx) -> bool {
        let key = app.key_in_show(at, "scroll");
        scroll_key(event, &key, self.at.get(), 40.0, tx) || {
            let selects = event.mods.ctrl && matches!(&event.key, Key::Text(a) if a == "a");
            if selects {
                tx.select_all_text(app.key_in_show(at, "page"));
            }
            selects
        }
    }

    fn poll(&mut self, app: &mut App, at: Id) -> bool {
        if let Some(serial) = app.inspect.now(at).map(|now| now.serial)
            && !self.has_asked.replace(true)
        {
            self.document.want_pictures(app, serial);
        }
        self.document.poll()
    }

    #[cfg(any(test, feature = "pictures"))]
    fn is_busy(&mut self) -> bool {
        !self.has_asked.get()
    }
}

/// The keys that move what scrolls under `key`, `line` points at a time.
pub(super) fn scroll_key(
    event: &KeyEvent,
    key: &str,
    at: ScrollPos,
    line: f32,
    tx: &mut Tx,
) -> bool {
    if event.mods.ctrl || event.mods.alt {
        return false;
    }
    match &event.key {
        Key::Up => tx.scroll_to_y(key, at.offset[1] - line),
        Key::Down => tx.scroll_to_y(key, at.offset[1] + line),
        Key::Left => tx.scroll_to_x(key, at.offset[0] - line * 2.0),
        Key::Right => tx.scroll_to_x(key, at.offset[0] + line * 2.0),
        Key::PageUp => tx.scroll_page(key, -1),
        Key::PageDown => tx.scroll_page(key, 1),
        Key::Home => tx.scroll_to_instant(key, 0.0, 0.0),
        Key::End => tx.scroll_to_bottom_instant(key),
        _ => return false,
    }
    true
}

impl App {
    /// The key of the part `name` of what is shown in the panel `id`.
    pub(super) fn key_in_show(&self, id: Id, name: &str) -> String {
        let serial = self.inspect.now(id).map_or(0, |now| now.serial);
        Place {
            panel: id,
            serial,
            size: [0.0; 2],
        }
        .key(name)
    }

    /// Goes where a link of a document leads. `scope` is the key that the document is drawn
    /// under.
    fn follow_address(&mut self, document: &Document, scope: &str, link: &str, tx: &mut Tx) {
        if let Some(name) = link.strip_prefix('#') {
            if let Some(at) = document.page.place_of(name) {
                let (scope, key) = (scope.to_owned(), format!("at{at}"));
                tx.scroll_into_view_in(scope, key);
            }
            return;
        }
        let (link, file) = (link.to_owned(), document.file.clone());
        // Links begin at the folder of the file.
        let look = move || Destination::of(&link, file.parent().unwrap_or(&file));
        let answer = self.engines.errand(look);
        self.inspect.leads.push((self.panels.active(), answer));
    }

    /// Opens what links lead to, once that is known.
    pub(super) fn poll_links(&mut self) {
        let leads = std::mem::take(&mut self.inspect.leads);
        for (id, answer) in leads {
            match answer.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => self.inspect.leads.push((id, answer)),
                Ok(Some(Destination::Web(address))) => self.open_web(&address),
                Ok(Some(Destination::Path { path, is_folder })) => {
                    self.open_place(id, path, is_folder);
                }
                Ok(Some(Destination::Anchor(_))) => {}
                Ok(None) | Err(_) => self.notices.say("There is nothing behind this link"),
            }
        }
    }
}
