//! The preview of what has pages: PDF files, office documents and comics.

use std::cell::{Cell, RefCell};
use std::path::Path;

use maia_media::camera::{Camera, Fit, Original, Place as Frame, wheel_factor};
use maia_media::office;
use maia_media::preview::{Page, Pages, Shown, page_side};
use maia_media::viewer::Seen;
use maia_ui::{IconButton, Item, icons, line, style, words};
use rune::{Align, Cursor, Drag, El, Key, KeyEvent, Phase, Tx, WheelEvent};

use super::canvas;
use super::facts::Fact;
use super::picture::ZOOM;
use super::show::{Place, Show};
use super::wait::Wait;
use crate::app::App;
use crate::keys;
use crate::panels::Id;
use crate::popup::Lines;

/// Around a page.
const AIR: f32 = 16.0;
/// Points the wheel moves until the page is turned.
const TURN: f32 = 60.0;
/// The most a page is zoomed. It is drawn anew for that, up to a limit.
const MOST: f32 = 8.0;

/// A document that is shown page by page.
pub struct Leaves {
    pages: RefCell<Pages>,
    wait: Wait,
    /// What is said while it is opened, when that takes long for a reason.
    waits_for: &'static str,
    camera: Camera,
    drawn: Cell<Option<(Frame, Original)>>,
    /// The page and the number of its picture that were drawn last.
    seen: Cell<(u32, u64)>,
    /// The size pages are asked for in, 0 before anything was drawn.
    side: Cell<u32>,
    /// The page to go to once it is known how many there are.
    wanted: Option<u32>,
    /// How far the wheel moved since a page was turned.
    wheeled: f32,
}

fn has_moved(from: [f32; 2], to: [f32; 2]) -> bool {
    from.iter()
        .zip(to)
        .any(|(from, to)| (from - to).abs() > 0.01)
}

impl Leaves {
    /// Of the file at `path`, whose pages are being read.
    pub fn new(pages: Pages, path: &Path) -> Self {
        let end = path.extension().and_then(|end| end.to_str());
        let is_office = end.is_some_and(office::is_office);
        Self {
            pages: RefCell::new(pages),
            wait: Wait::new(),
            waits_for: if is_office {
                "Preparing preview…"
            } else {
                ""
            },
            camera: Camera::default(),
            drawn: Cell::default(),
            seen: Cell::default(),
            side: Cell::default(),
            wanted: None,
            wheeled: 0.0,
        }
    }

    fn turn(&mut self, by: i32) {
        self.pages.get_mut().turn(by);
        // The next page is read from its top.
        let up = if by > 0 { f32::MAX } else { f32::MIN };
        self.camera.offset[1] = up / 4.0;
        self.stay();
    }

    fn go_to(&mut self, page: u32) {
        self.pages.get_mut().go_to(page);
        self.camera.offset = [0.0; 2];
    }

    fn zoom(&mut self, factor: f32, point: [f32; 2]) {
        self.camera.zoom_around(factor, point, [1.0, MOST]);
        self.stay();
    }

    fn fit(&mut self) {
        self.camera = Camera::default();
    }

    /// Moves the page back into its place.
    fn stay(&mut self) {
        if let Some((frame, of)) = self.drawn.get() {
            let scale = frame.scale(of, Fit::Inside) * self.camera.zoom;
            let shown = of.size.map(|side| side as f32 * scale);
            self.camera.stay_inside(&frame, shown);
        }
    }

    /// The wheel moves a page that is larger than its place, and turns to the next at its end.
    fn wheel(&mut self, wheel: &WheelEvent, middle: [f32; 2]) {
        if wheel.mods.cmd {
            let point = [wheel.x - middle[0], wheel.y - middle[1]];
            self.zoom(wheel_factor(wheel.dy), point);
            return;
        }
        let before = self.camera.offset;
        self.camera.drag([wheel.dx, wheel.dy]);
        self.stay();
        if has_moved(before, self.camera.offset) {
            self.wheeled = 0.0;
            return;
        }
        if self.wheeled * wheel.dy < 0.0 {
            self.wheeled = 0.0;
        }
        self.wheeled += wheel.dy;
        if self.wheeled.abs() >= TURN {
            self.turn(if self.wheeled < 0.0 { 1 } else { -1 });
            self.wheeled = 0.0;
        }
    }

    fn page(&self, app: &App, at: Place, page: &Page) -> El {
        let look = &app.look;
        let c = &look.colors;
        let room = at.size.map(|side| (side - 2.0 * AIR).max(1.0));
        let frame = Frame {
            size: room,
            pixel_ratio: app.engines.pictures.density(),
        };
        let of = Original {
            size: page.pixels.size(),
            is_drawing: false,
        };
        self.drawn.set(Some((frame, of)));
        self.seen.set((page.number, page.id));
        let seen = Seen {
            id: page.id,
            pixels: page.pixels.clone(),
            of,
            colours: None,
        };
        let [x, y, wide, high] = canvas::rect(&frame, &self.camera, of);
        let textures = &app.engines.pictures.textures;
        let pixels = textures.of(seen.id, &seen.pixels);
        rune::el()
            .key("page")
            .pin(Some(x + AIR), Some(y + AIR), None, None)
            .size(wide, high)
            .fill(rune::Color::WHITE)
            .shadow(1.0, 6.0, c.shadow)
            .pixels_fit(&pixels, rune::SurfaceFit::Fill)
            .role("img")
            .label(format!("Page {}", page.number))
    }
}

impl Show for Leaves {
    fn view(&self, app: &App, at: Place) -> El {
        let c = &app.look.colors;
        let density = app.engines.pictures.density();
        let room = at
            .size
            .map(|side| (side - 2.0 * AIR).max(1.0) * self.camera.zoom);
        self.side.set(page_side(room, density));
        let shown = self.pages.borrow_mut().show(self.side.get());
        let id = at.panel;
        let middle = at.size.map(|side| side / 2.0);
        let body = rune::el()
            .key(at.key("pages"))
            .size(at.size[0], at.size[1])
            .clip_soft(0.0)
            .fill(c.desk);
        match shown {
            Shown::Loading => body.child(self.wait.el(app, at.size, self.waits_for)),
            Shown::Failed(why) => body.child(
                rune::col()
                    .size(at.size[0], at.size[1])
                    .center()
                    .px(24.0)
                    .child(words(why, style::TEXT, c.quiet).align(Align::Center)),
            ),
            Shown::Page(page) => body
                .child(self.page(app, at, &page))
                .cursor(if self.camera.zoom > 1.0 {
                    Cursor::Grab
                } else {
                    Cursor::Default
                })
                .on_wheel(move |app: &mut App, wheel: WheelEvent, tx: &mut Tx| {
                    let wheel = app.wheel_way(wheel);
                    if let Some(leaves) = app.inspect.show_as::<Self>(id) {
                        leaves.wheel(&wheel, middle);
                        tx.instant();
                    }
                    true
                })
                .on_drag(move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
                    let Some(leaves) = app.inspect.show_as::<Self>(id) else {
                        return;
                    };
                    if drag.phase == Phase::Down {
                        drag.data_xy = leaves.camera.offset;
                    } else {
                        let [x, y] = drag.data_xy;
                        leaves.camera.offset = [x + drag.dx, y + drag.dy];
                        leaves.stay();
                        tx.instant();
                    }
                }),
        }
    }

    fn bar(&self, app: &App, at: Place) -> Vec<El> {
        let look = &app.look;
        let id = at.panel;
        let pages = self.pages.borrow();
        let (page, count) = (pages.page(), pages.count());
        let button = |icon, label: &str, keys: &str, off: bool, deed: fn(&mut Self)| {
            IconButton::new(look, at.key(label), icon, label)
                .keys(vec![keys.to_owned()])
                .size(24.0)
                .off(off)
                .on_press(move |app: &mut App, _: &mut Tx| {
                    if let Some(leaves) = app.inspect.show_as::<Self>(id) {
                        deed(leaves);
                    }
                })
                .el()
        };
        let Some(count) = count else {
            return Vec::new();
        };
        let words = line(format!("{page} of {count}"), style::META, look.colors.quiet)
            .role("status")
            .px(4.0);
        vec![
            button(
                &icons::CHEVRON_LEFT,
                "Previous page",
                "Page Up",
                page <= 1,
                |it| {
                    it.turn(-1);
                },
            ),
            words,
            button(
                &icons::CHEVRON_RIGHT,
                "Next page",
                "Page Down",
                page >= count,
                |it| {
                    it.turn(1);
                },
            ),
            rune::el().grow(1.0),
            button(
                &icons::ZOOM_OUT,
                "Zoom out",
                "−",
                self.camera.zoom <= 1.0,
                |it| {
                    it.zoom(1.0 / ZOOM, [0.0; 2]);
                },
            ),
            button(
                &icons::ZOOM_IN,
                "Zoom in",
                "+",
                self.camera.zoom >= MOST,
                |it| {
                    it.zoom(ZOOM, [0.0; 2]);
                },
            ),
        ]
    }

    fn facts(&self, _: &App) -> Vec<Fact> {
        let count = self.pages.borrow().count();
        count
            .map(|count| Fact::new("Pages", count.to_string()))
            .into_iter()
            .collect()
    }

    fn menu(&self, _: &App, id: Id, lines: &mut Lines) {
        let mut line = |label: &str, keys: &str, deed: fn(&mut Self)| {
            let item = Item::act(label).keyed(vec![keys.to_owned()]);
            lines.line(item, move |app: &mut App, _| {
                if let Some(leaves) = app.inspect.show_as::<Self>(id) {
                    deed(leaves);
                }
            });
        };
        line("Next Page", "Page Down", |it| it.turn(1));
        line("Previous Page", "Page Up", |it| it.turn(-1));
        line("First Page", "Home", |it| it.go_to(1));
        line("Last Page", "End", |it| it.go_to(u32::MAX));
        line("Zoom to Fit", "0", Self::fit);
    }

    fn key(&mut self, app: &mut App, _: Id, event: &KeyEvent, tx: &mut Tx) -> bool {
        if !keys::plain(event.mods) {
            return false;
        }
        let step = self
            .drawn
            .get()
            .map_or(60.0, |(frame, _)| frame.size[1] * 0.2);
        let before = self.camera.offset;
        match &event.key {
            Key::PageDown | Key::Right => self.turn(1),
            Key::PageUp | Key::Left => self.turn(-1),
            Key::Home => self.go_to(1),
            Key::End => self.go_to(u32::MAX),
            Key::Down | Key::Up => {
                let down = event.key == Key::Down;
                self.camera.drag([0.0, if down { -step } else { step }]);
                self.stay();
                if !has_moved(before, self.camera.offset) {
                    self.turn(if down { 1 } else { -1 });
                }
            }
            Key::Escape => app.inspect.focus = None,
            Key::Text(typed) => match typed.as_str() {
                " " => self.turn(1),
                "+" | "=" => self.zoom(ZOOM, [0.0; 2]),
                "-" => self.zoom(1.0 / ZOOM, [0.0; 2]),
                "0" => self.fit(),
                _ => return false,
            },
            _ => return false,
        }
        tx.instant();
        true
    }

    fn poll(&mut self, app: &mut App, at: Id) -> bool {
        let Some(count) = self.pages.get_mut().count() else {
            return self.wait.poll(app, at);
        };
        if let Some(page) = self.wanted.take() {
            self.go_to(page.min(count));
        }
        match self.pages.get_mut().show(self.side.get().max(1)) {
            Shown::Page(page) => (page.number, page.id) != self.seen.get(),
            Shown::Loading => self.wait.poll(app, at),
            Shown::Failed(_) => true,
        }
    }

    fn follow(&mut self, mut old: Box<dyn Show>) {
        if let Some(old) = old.as_a_mut::<Self>() {
            self.camera = old.camera;
            self.wanted = Some(old.pages.get_mut().page());
        }
    }

    #[cfg(any(test, feature = "pictures"))]
    fn is_busy(&mut self) -> bool {
        let side = self.side.get();
        let page = self.pages.get_mut().page();
        side == 0
            || match self.pages.get_mut().show(side) {
                Shown::Loading => true,
                Shown::Page(drawn) => drawn.number != page || self.seen.get().1 != drawn.id,
                Shown::Failed(_) => false,
            }
    }
}
