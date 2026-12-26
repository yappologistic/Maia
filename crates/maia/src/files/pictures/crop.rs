//! The part of a picture that a copy is made of, drawn over it.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use maia_media::picture;
use maia_ops::Task;
use maia_ops::picture::{Area, Crop, Edit, Grip};
use maia_ui::{Button, Kind, Look, hairline, icons, spinner, style, words};
use rune::{Cursor, Drag, El, Icon, Key, KeyEvent, Phase, Pixels, PointerEvent, Tx};

use crate::app::App;
use crate::dialog::News;
use crate::files::common::name;
use crate::page::{Page, head};
use crate::panel::Panel;
use crate::panels::Id;

/// The most pixels of its longer side that are drawn: enough for a sharp picture in the page.
const MOST: u32 = 1600;
/// Around the picture.
const AIR: f32 = 16.0;
/// The key of the picture.
const PICTURE: &str = "crop/picture";
/// How far an arrow key moves the part, of the whole picture.
const STEP: f32 = 0.01;

struct Shown {
    pixels: Pixels,
    /// Of the picture as it is, turned upright.
    size: [u32; 2],
}

/// It cannot be drawn.
#[derive(Clone, Copy, Debug)]
struct Unreadable;

/// The page.
pub struct Cropping {
    path: PathBuf,
    /// Nothing until it was read, and then why it cannot be shown if that is so.
    picture: Option<Result<Shown, Unreadable>>,
    reading: Receiver<Result<Shown, Unreadable>>,
    crop: Crop,
    /// What a drag from where the pointer is would take hold of.
    over: Grip,
}

pub fn open(app: &mut App, path: PathBuf) {
    let read = path.clone();
    let reading = app.engines.errand(move || {
        let picture = picture::load(&read, MOST).ok_or(Unreadable)?;
        let [width, height] = picture.pixels.size();
        Ok(Shown {
            pixels: Pixels::from_rgba(width, height, picture.pixels.rgba().to_vec()),
            size: picture.size,
        })
    });
    app.open_page(Cropping {
        path,
        picture: None,
        reading,
        crop: Crop::default(),
        over: Grip::New,
    });
}

/// The size at which a picture of the size `size` is drawn in `room`.
fn fit(size: [u32; 2], room: [f32; 2]) -> [f32; 2] {
    let [wide, high] = size.map(|side| f64::from(side.max(1)) as f32);
    let by = (room[0] / wide).min(room[1] / high);
    [(wide * by).round().max(1.0), (high * by).round().max(1.0)]
}

impl Cropping {
    /// Takes the picture in once it is read. True when that is now.
    fn take(&mut self) -> bool {
        if self.picture.is_some() {
            return false;
        }
        self.picture = self.reading.try_recv().ok();
        self.picture.is_some()
    }

    fn canvas(&self, look: &Look, id: Id, shown: &Shown, room: [f32; 2]) -> El {
        let [wide, high] = fit(shown.size, room);
        let part = self.crop.area().map(|area| veil(look, area, [wide, high]));
        rune::el()
            .key(PICTURE)
            .size(wide, high)
            .role("img")
            .label(self.said(shown))
            .focusable(true)
            .focus_ring(2.0, 2.0, look.colors.accent)
            .cursor(cursor(self.over))
            .child(rune::el().size(wide, high).pixels(&shown.pixels))
            .children(part)
            .on_pointer_move_local(move |app: &mut App, at: PointerEvent, _: &mut Tx| {
                let (at, size) = ([at.x, at.y], [at.w, at.h]);
                change(app, id, |it| it.over = it.crop.grip(within(at, size), size));
            })
            .on_drag(move |app: &mut App, drag: &mut Drag, _: &mut Tx| {
                let size = [drag.w, drag.h];
                let at = within([drag.x, drag.y], size);
                change(app, id, |it| match drag.phase {
                    Phase::Down => it.crop.begin(at, size),
                    Phase::Move => it.crop.drag(at),
                    Phase::Up => it.crop.end(size),
                });
            })
    }

    /// What is chosen, for somebody who does not see it.
    fn said(&self, shown: &Shown) -> String {
        match self.crop.area().and_then(|area| area.pixels(shown.size)) {
            Some([left, top, width, height]) => {
                format!(
                    "The part {width} by {height} pixels, {left} from the left, {top} from the top"
                )
            }
            None => "The picture. Arrow keys choose a part of it".into(),
        }
    }

    /// Moves the part as an arrow key says, or its lower right corner.
    fn nudge(&mut self, by: [f32; 2], corner: bool) {
        // Large enough that nothing is taken for a slip of the hand.
        const WHOLE: [f32; 2] = [10_000.0; 2];
        let Some(area) = self.crop.area() else {
            self.crop.begin([0.1, 0.1], WHOLE);
            self.crop.drag([0.9, 0.9]);
            return self.crop.end(WHOLE);
        };
        let from = if corner {
            [area.right, area.bottom]
        } else {
            [
                f32::midpoint(area.left, area.right),
                f32::midpoint(area.top, area.bottom),
            ]
        };
        self.crop.begin(from, WHOLE);
        self.crop.drag([from[0] + by[0], from[1] + by[1]]);
        self.crop.end(WHOLE);
    }

    fn make(&self, app: &mut App) -> News {
        let Some(area) = self.crop.area() else {
            return News::Some;
        };
        let picture = self.path.clone();
        app.start(Task::Picture(Edit::Crop { picture, area }), None);
        News::Close
    }
}

/// A point of an element of the size `size`, in shares of it.
fn within(at: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    [at[0] / size[0].max(1.0), at[1] / size[1].max(1.0)]
}

fn cursor(grip: Grip) -> Cursor {
    match grip {
        Grip::New => Cursor::Default,
        Grip::Move => Cursor::Move,
        Grip::Edges(_, 0) => Cursor::ResizeEw,
        Grip::Edges(0, _) => Cursor::ResizeNs,
        Grip::Edges(across, down) if across == down => Cursor::ResizeNwse,
        Grip::Edges(..) => Cursor::ResizeNesw,
    }
}

/// Darkens what is left out, and draws the edges of what is kept with a grip at each corner.
fn veil(look: &Look, area: Area, [wide, high]: [f32; 2]) -> El {
    let (left, right) = (area.left * wide, area.right * wide);
    let (top, bottom) = (area.top * high, area.bottom * high);
    let shade = |x: f32, y: f32, w: f32, h: f32| {
        rune::el()
            .pin(Some(x), Some(y), None, None)
            .size(w.max(0.0), h.max(0.0))
            .fill(look.colors.shade)
    };
    let white = rune::Color::WHITE;
    let grip = |x: f32, y: f32| {
        rune::el()
            .pin(Some(x - 4.0), Some(y - 4.0), None, None)
            .size(8.0, 8.0)
            .radius(4.0)
            .fill(white)
            .shadow(0.0, 2.0, look.colors.shadow)
    };
    let edge = rune::el()
        .pin(Some(left), Some(top), None, None)
        .size((right - left).max(1.0), (bottom - top).max(1.0))
        .border(1.5, white);
    rune::el()
        .pin(Some(0.0), Some(0.0), None, None)
        .size(wide, high)
        .a11y_hidden()
        .child(shade(0.0, 0.0, wide, top))
        .child(shade(0.0, bottom, wide, high - bottom))
        .child(shade(0.0, top, left, bottom - top))
        .child(shade(right, top, wide - right, bottom - top))
        .child(edge)
        .child(grip(left, top))
        .child(grip(right, top))
        .child(grip(left, bottom))
        .child(grip(right, bottom))
}

fn change(app: &mut App, id: Id, with: impl FnOnce(&mut Cropping)) {
    app.in_page(id, |it: &mut Cropping, _| {
        with(it);
        News::Some
    });
}

impl Page for Cropping {
    fn title(&self) -> String {
        format!("Crop a copy of {}", name(&self.path))
    }

    fn icon(&self) -> &'static Icon {
        &icons::CROP
    }

    fn stands_aside(&self) -> bool {
        true
    }

    fn view(&self, app: &App, panel: &Panel, size: [f32; 2]) -> El {
        let look = &app.look;
        let c = &look.colors;
        let id = panel.id;
        let room = [size[0], (size[1] - 2.0 * style::TOOLS - 2.0).max(0.0)];
        let (body, hint) = match &self.picture {
            None => (spinner(look, 20.0, c.faint), String::new()),
            Some(Err(Unreadable)) => {
                let why = "This picture cannot be shown. It is damaged, or of a kind Maia does \
                           not draw.";
                let why = words(why, style::TEXT, c.quiet).px(24.0);
                (why, String::new())
            }
            Some(Ok(shown)) => {
                let part = self.crop.area().and_then(|it| it.pixels(shown.size));
                let hint = match part {
                    Some([_, _, width, height]) => format!("{width} × {height} pixels"),
                    None => "Drag over the part to keep".into(),
                };
                let room = room.map(|side| (side - 2.0 * AIR).max(1.0));
                (self.canvas(look, id, shown, room), hint)
            }
        };
        let foot = [
            Button::new(look, "crop/no", "Cancel")
                .on_press(|app: &mut App, _: &mut Tx| {
                    app.close_page();
                })
                .el(),
            Button::new(look, "crop/yes", "Make Copy")
                .kind(Kind::Main)
                .off(self.crop.area().is_none())
                .on_press(move |app: &mut App, _: &mut Tx| {
                    app.in_page(id, |it: &mut Self, app| it.make(app));
                })
                .el(),
        ];
        let what = (self.icon(), self.title(), hint);
        rune::col()
            .size(size[0], size[1])
            .fill(c.sheet)
            .child(head(app, id, size[0], what, []))
            .child(hairline(look))
            .child(
                rune::col()
                    .size(room[0], room[1])
                    .center()
                    .fill(c.desk)
                    .child(body),
            )
            .child(hairline(look))
            .child(
                rune::row()
                    .size(size[0], style::TOOLS)
                    .px(12.0)
                    .gap(8.0)
                    .items_center()
                    .justify_end()
                    .children(foot),
            )
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if tx
            .focused()
            .is_some_and(|key| key.starts_with("crop/") && key != PICTURE)
        {
            return News::None;
        }
        let by = if event.mods.ctrl { 10.0 * STEP } else { STEP };
        let by = match event.key {
            Key::Left => [-by, 0.0],
            Key::Right => [by, 0.0],
            Key::Up => [0.0, -by],
            Key::Down => [0.0, by],
            Key::Enter => return self.make(app),
            _ => return News::None,
        };
        self.nudge(by, event.mods.shift);
        News::Some
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        if !self.take() {
            return News::None;
        }
        tx.focus_when_shown(PICTURE, false);
        News::Some
    }

    #[cfg(any(test, feature = "pictures"))]
    fn rests(&mut self, _: &mut App) -> bool {
        self.take();
        self.picture.is_some()
    }
}

/// Chooses a part of the picture as soon as it is there, for pictures.
#[cfg(any(test, feature = "pictures"))]
pub fn cut(app: &mut App) {
    let Some(it) = app.page_as::<Cropping>() else {
        return;
    };
    if it.picture.is_none() {
        it.picture = it.reading.recv().ok();
    }
    it.nudge([1.0, 0.0], false);
    it.nudge([-0.24, 0.0], true);
}
