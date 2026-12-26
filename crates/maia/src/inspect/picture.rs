//! The preview of a picture: it can be zoomed and moved, and may move by itself.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_config::Command;
use maia_media::calendar::Shot;
use maia_media::camera::{Fit, Place as Frame, wheel_factor};
use maia_media::colours::{Colours, hex};
use maia_media::facts::dimensions;
use maia_media::thumbnail::side_for;
use maia_media::viewer::{Seen, Sight, Viewer};
use maia_ui::{IconButton, Item, empty, icons, line, spinner, style};
use rune::{Color, Cursor, Drag, El, Key, KeyEvent, Phase, Tx, WheelEvent};

use super::canvas;
use super::facts::Fact;
use super::show::{Place, Show};
use crate::app::App;
use crate::panels::Id;
use crate::popup::Lines;

/// Around a picture that fits.
const AIR: f32 = 16.0;
/// How much a key or a button zooms.
pub(super) const ZOOM: f32 = 1.25;

/// From which width on its colours are told in the line below it, and how many of them.
const COLOURED: f32 = 340.0;
/// From which width on there are buttons for zooming. Keys, the wheel and the menu do it too.
const ROOMY: f32 = 240.0;
const MOST_COLOURS: usize = 5;

/// One picture.
pub struct Picture {
    viewer: RefCell<Viewer>,
    /// The place it was drawn in, and the size of the picture, as it was drawn last.
    drawn: RefCell<Option<(Frame, Seen)>>,
    /// The size in pixels it was asked for last.
    side: Cell<u32>,
    /// Whether the pictures beside it in the list are read ahead.
    knows_neighbours: bool,
}

impl Picture {
    /// The picture at `path`. `budget` is what the frames of one that moves may take, in bytes.
    pub fn new(path: &Path, budget: usize, wake: &Wake) -> Option<Self> {
        let modified = path.metadata().ok()?.modified().ok();
        let shot = Shot {
            path: Arc::from(path),
            modified,
        };
        let now = Instant::now();
        // Its name stands above it, so nobody has to be told it now.
        let long_ago = now.checked_sub(Duration::from_secs(60)).unwrap_or(now);
        let viewer = Viewer::new(vec![shot], 0, long_ago, budget, wake.clone())?;
        Some(Self {
            viewer: RefCell::new(viewer),
            drawn: RefCell::default(),
            side: Cell::new(0),
            knows_neighbours: false,
        })
    }

    fn zoom(&mut self, factor: f32, point: [f32; 2]) {
        if let Some((frame, seen)) = &*self.drawn.borrow() {
            self.viewer
                .borrow_mut()
                .zoom(factor, point, frame, seen.size);
        }
    }

    /// Shows it as it fits, filling its place, or a pixel for a pixel.
    fn fit(&mut self, fit: Fit) {
        if let Some((frame, seen)) = &*self.drawn.borrow() {
            let zoom = frame.scale(seen.size, fit) / frame.scale(seen.size, Fit::Inside);
            let camera = &mut self.viewer.borrow_mut().camera;
            camera.offset = [0.0; 2];
            camera.zoom = zoom;
        }
    }

    fn moves(&self) -> bool {
        self.viewer.borrow().current().is_some_and(|shot| {
            let end = shot.path.extension().and_then(|end| end.to_str());
            end.is_some_and(maia_media::animation::may_move)
        })
    }
}

/// The colours a picture has most of. A press copies one.
fn swatches(app: &App, colours: Option<&Colours>, at: Place) -> El {
    let look = &app.look;
    let palette = colours.into_iter().flat_map(|colours| &colours.palette);
    let each = palette
        .take(MOST_COLOURS)
        .enumerate()
        .map(|(number, (colour, share))| {
            let [red, green, blue] = *colour;
            let code = hex(*colour);
            let percent = (share * 100.0).round().max(1.0);
            let told = format!("{code} · {percent}% of the picture");
            let spot = rune::el()
                .key(at.key(&format!("colour/{number}")))
                .size(14.0, 14.0)
                .radius(look.corner(7.0))
                .fill(Color::srgb_u8(red, green, blue))
                .border(1.0, look.colors.ink.alpha(0.16))
                .role("button")
                .label(format!("Copy {code}"))
                .cursor(Cursor::Pointer)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    tx.copy(code.clone());
                    app.notices.say(format!("Copied {code}"));
                });
            look.told(spot, &told, &[])
        });
    rune::row().ml(8.0).gap(5.0).items_center().children(each)
}

impl Show for Picture {
    fn view(&self, app: &App, at: Place) -> El {
        let look = &app.look;
        let c = &look.colors;
        let pictures = &app.engines.pictures;
        // A picture lies on its ground as a card does, with a little of that around it.
        let air = if at.size[0].min(at.size[1]) > 160.0 {
            AIR
        } else {
            0.0
        };
        let room = at.size.map(|side| side - 2.0 * air);
        let frame = Frame {
            size: room,
            pixel_ratio: pictures.density(),
        };
        let mut viewer = self.viewer.borrow_mut();
        let scene = viewer.scene(
            &frame,
            Instant::now(),
            !look.still,
            &pictures.thumbnails,
            at.serial,
        );
        let camera = viewer.camera;
        self.side.set(side_for(frame.pixels(camera.zoom)));
        let panel = at.panel;
        let body = rune::el()
            .key(at.key("picture"))
            .size(at.size[0], at.size[1])
            .clip_soft(0.0)
            .fill(c.desk);
        let seen = match scene.current {
            Sight::Ready(seen) => seen,
            Sight::Loading => {
                let ring = spinner(look, 20.0, c.faint);
                return body.child(
                    rune::col()
                        .size(at.size[0], at.size[1])
                        .center()
                        .child(ring),
                );
            }
            Sight::Failed => {
                let why = "It is damaged, or of a kind Maia does not know.";
                return body.child(empty(
                    look,
                    &icons::IMAGE,
                    "This picture cannot be shown",
                    why,
                    None,
                ));
            }
        };
        let glow = seen
            .colours
            .as_ref()
            .and_then(|colours| canvas::glow(&pictures.textures, &seen, colours, at.size));
        let map = app.inspect.options.minimap.then(|| {
            canvas::map(look, &pictures.textures, &seen, &frame, &camera).map(|(map, _)| map)
        });
        let picture = canvas::picture(look, &pictures.textures, &seen, &frame, &camera);
        let is_whole = {
            let [_, _, wide, high] = canvas::rect(&frame, &camera, seen.size);
            wide <= room[0] + 0.5 && high <= room[1] + 0.5
        };
        let corner = look.corner(style::TINY);
        let picture = if is_whole && air > 0.0 {
            picture
                .radius(corner)
                .clip_rounded(corner)
                .shadow(3.0, 14.0, c.shadow)
        } else {
            picture
        };
        *self.drawn.borrow_mut() = Some((frame, seen));
        let middle = at.size.map(|side| side / 2.0);
        body.role("img")
            .label("Picture")
            .children(glow)
            .child(
                rune::el()
                    .pin(Some(air), Some(air), None, None)
                    .size(room[0], room[1])
                    .child(picture)
                    .children(map.flatten()),
            )
            .cursor(if is_whole {
                Cursor::Default
            } else {
                Cursor::Grab
            })
            .on_wheel(move |app: &mut App, wheel: WheelEvent, tx: &mut Tx| {
                let wheel = app.wheel_way(wheel);
                let Some(picture) = app.inspect.show_as::<Self>(panel) else {
                    return false;
                };
                let point = [wheel.x - middle[0], wheel.y - middle[1]];
                picture.zoom(wheel_factor(wheel.dy), point);
                tx.instant();
                true
            })
            .on_double_press(move |app: &mut App, _: &mut Tx| {
                if let Some(picture) = app.inspect.show_as::<Self>(panel) {
                    let is_fit = (picture.viewer.borrow().camera.zoom - 1.0).abs() < 1e-3;
                    picture.fit(if is_fit { Fit::Actual } else { Fit::Inside });
                }
            })
            .on_drag(move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
                let Some(picture) = app.inspect.show_as::<Self>(panel) else {
                    return;
                };
                let camera = &mut picture.viewer.borrow_mut().camera;
                if drag.phase == Phase::Down {
                    drag.data_xy = camera.offset;
                } else {
                    let [x, y] = drag.data_xy;
                    camera.offset = [x + drag.dx, y + drag.dy];
                    tx.instant();
                }
            })
    }

    fn bar(&self, app: &App, at: Place) -> Vec<El> {
        let look = &app.look;
        let panel = at.panel;
        let words = self.drawn.borrow().as_ref().map(|(frame, seen)| {
            let percent = canvas::percent(frame, &self.viewer.borrow().camera, seen.size);
            format!("{} · {percent:.0}%", dimensions(seen.size))
        });
        let button = |icon, label: &str, keys: &str, deed: fn(&mut Self)| {
            IconButton::new(look, at.key(label), icon, label)
                .keys(vec![keys.to_owned()])
                .size(24.0)
                .on_press(move |app: &mut App, _: &mut Tx| {
                    if let Some(picture) = app.inspect.show_as::<Self>(panel) {
                        deed(picture);
                    }
                })
                .el()
        };
        let words = line(words.unwrap_or_default(), style::META, look.colors.quiet)
            .truncate()
            .min_w(0.0)
            .shrink();
        let drawn = self.drawn.borrow();
        let colours = drawn.as_ref().and_then(|(_, seen)| seen.colours.as_deref());
        let colours = colours.filter(|_| at.size[0] >= COLOURED);
        if at.size[0] < ROOMY {
            return vec![words];
        }
        vec![
            words,
            swatches(app, colours, at),
            rune::el().grow(1.0),
            button(&icons::ZOOM_OUT, "Zoom out", "−", |it| {
                it.zoom(1.0 / ZOOM, [0.0; 2]);
            }),
            button(&icons::ZOOM_IN, "Zoom in", "+", |it| {
                it.zoom(ZOOM, [0.0; 2]);
            }),
            button(&icons::MAXIMIZE, "Zoom to fit", "0", |it| {
                it.fit(Fit::Inside);
            }),
        ]
    }

    fn facts(&self, app: &App) -> Vec<Fact> {
        let viewer = self.viewer.borrow();
        let shot = viewer.current();
        let side = self.side.get();
        let thumbnails = &app.engines.pictures.thumbnails;
        let seen = shot.and_then(|shot| thumbnails.get(&shot.path, shot.modified, side));
        let Some(seen) = seen else {
            return Vec::new();
        };
        let [wide, high] = seen.size.map(f64::from);
        let millions = wide * high / 1e6;
        let mut facts = vec![Fact::new("Dimensions", dimensions(seen.size))];
        if millions >= 0.1 {
            facts.push(Fact::new("Megapixels", format!("{millions:.1}")));
        }
        facts
    }

    fn menu(&self, app: &App, panel: Id, lines: &mut Lines) {
        let mut line = |label: &str, icon, keys: &str, deed: fn(&mut Self)| {
            let item = Item::act(label)
                .signed(Some(icon))
                .keyed(vec![keys.to_owned()]);
            lines.line(item, move |app: &mut App, _| {
                if let Some(picture) = app.inspect.show_as::<Self>(panel) {
                    deed(picture);
                }
            });
        };
        line("Zoom to Fit", &icons::MAXIMIZE, "0", |it| {
            it.fit(Fit::Inside);
        });
        line("Actual Pixels", &icons::SCAN_SEARCH, "1", |it| {
            it.fit(Fit::Actual);
        });
        line("Fill the Preview", &icons::EXPAND, "2", |it| {
            it.fit(Fit::Fill);
        });
        if self.moves() {
            line("Play or Pause", &icons::PLAY, "K", |it| {
                it.viewer.borrow_mut().toggle_animation();
            });
        }
        lines.command(app, Command::InspectorMinimap, None);
    }

    fn can(&self, command: Command) -> bool {
        command == Command::InspectorMinimap
    }

    fn is_on(&self, app: &App, command: Command) -> Option<bool> {
        (command == Command::InspectorMinimap).then_some(app.inspect.options.minimap)
    }

    fn run(&mut self, app: &mut App, _: Id, command: Command, _: &mut Tx) {
        if command == Command::InspectorMinimap {
            app.inspect.options.minimap = !app.inspect.options.minimap;
        }
    }

    fn key(&mut self, _: &mut App, _: Id, event: &KeyEvent, _: &mut Tx) -> bool {
        let Key::Text(typed) = &event.key else {
            return false;
        };
        match typed.as_str() {
            "+" | "=" => self.zoom(ZOOM, [0.0; 2]),
            "-" => self.zoom(1.0 / ZOOM, [0.0; 2]),
            "0" => self.fit(Fit::Inside),
            "1" => self.fit(Fit::Actual),
            "2" => self.fit(Fit::Fill),
            "k" => self.viewer.borrow_mut().toggle_animation(),
            _ => return false,
        }
        true
    }

    fn poll(&mut self, app: &mut App, at: Id) -> bool {
        if !self.knows_neighbours {
            self.knows_neighbours = true;
            let [before, after] = app.pictures_beside(at);
            self.viewer.get_mut().read_ahead(before, after);
        }
        let Some(due) = self.viewer.borrow().next_in(Instant::now()) else {
            return false;
        };
        app.inspect.wake(at, due.max(Duration::from_millis(4)));
        due.is_zero()
    }

    fn follow(&mut self, old: Box<dyn Show>) {
        if let Some(old) = old.as_a::<Self>() {
            self.viewer.borrow_mut().camera = old.viewer.borrow().camera;
        }
    }
}
