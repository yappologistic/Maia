//! The first pictures of a folder, which come out above it like a hand of cards while the pointer
//! rests on it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_media::calendar::Shot;
use maia_media::peek::Peek;
use maia_media::thumbnail::Wanted;
use maia_ui::style;
use rune::{El, PointerEvent, SurfaceFit, Tx, WakeKey};

use crate::app::App;
use crate::panels::Id;

/// Wakes the window when the pointer has rested, and while the cards move.
const MOVES: WakeKey = WakeKey::new(42);
/// The shortest wait between two rounds while they move.
const LEAST: Duration = Duration::from_millis(4);
/// What their pictures are asked for by. Nothing else has so high a number.
const VIEW: u64 = u64::MAX;
/// The side of a card for each point of the folder's sign, and its least and most.
const SIDE: f32 = 0.78;
const SIDES: [f32; 2] = [36.0, 150.0];
/// How far the outer cards lean, in radians, and how far they are from the middle one.
const LEANS: f32 = 0.26;
const SPREAD: f32 = 0.44;

/// What the pointer rests on, and what is out of it.
pub struct Hands {
    peek: Peek,
    rests: Option<PathBuf>,
    /// The folder that they come out of, and where its sign is in the window.
    from: Option<(Folder, [f32; 2])>,
    out: Option<(Arc<Path>, Arc<[Shot]>, f32)>,
}

impl Hands {
    pub fn new(wake: Wake) -> Self {
        Self {
            peek: Peek::new(wake),
            rests: None,
            from: None,
            out: None,
        }
    }

    /// Something is done with what is under the pointer: the cards go.
    pub fn leave(&mut self) {
        self.rests = None;
    }

    /// The pointer is at `folder`, whose sign is at `at` in the window.
    fn rest(&mut self, path: PathBuf, folder: Folder, at: [f32; 2]) {
        if self.rests.as_ref() != Some(&path) {
            // What is in it may be different since the last time.
            self.peek.forget(&path);
            self.rests = Some(path);
        }
        self.from = Some((folder, at));
    }
}

/// A folder in a list with large signs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Folder {
    /// The panel its list is in.
    pub panel: Id,
    /// Its number there.
    pub id: u32,
    /// Where its sign is in its element.
    pub sign: [f32; 2],
    /// How large that is.
    pub size: f32,
}

/// `el`, the element of `folder`, has cards come out while the pointer rests on it.
pub fn comes_out_of(el: El, folder: Folder) -> El {
    el.on_pointer_move_local(move |app: &mut App, at: PointerEvent, _: &mut Tx| {
        let tab = app.tab_of(folder.panel);
        if at.pressing {
            app.inspect.hands.leave();
        } else if let Some(path) = tab.and_then(|tab| tab.path_of(folder.id)) {
            let [x, y] = folder.sign;
            let sign = [at.window_x - at.x + x, at.window_y - at.y + y];
            app.inspect.hands.rest(path, folder, sign);
        }
    })
    .on_hover_change(move |app: &mut App, is_there: bool, _: &mut Tx| {
        // The next one may have the pointer already.
        let from = app.inspect.hands.from.map(|(from, _)| from);
        if !is_there && from == Some(folder) {
            app.inspect.hands.leave();
        }
    })
}

impl App {
    /// Moves the cards. True when they are to be drawn anew.
    pub(crate) fn poll_hands(&mut self, tx: &mut Tx) -> bool {
        let is_free = self.over.popup.is_none() && self.over.dialog.is_none() && !self.is_viewing();
        let now = Instant::now();
        let hands = &mut self.inspect.hands;
        let rests = hands.rests.clone().filter(|_| is_free);
        let out = hands
            .peek
            .frame(rests.as_deref(), now, !self.look.still)
            .map(|(hand, open)| (Arc::clone(&hand.folder), Arc::clone(&hand.pictures), open));
        if let Some(due) = hands.peek.next_in(now) {
            tx.wake_after_key(MOVES, due.max(LEAST));
        }
        let folder = |out: &Option<(Arc<Path>, _, f32)>| out.as_ref().map(|it| Arc::clone(&it.0));
        let is_other = folder(&out) != folder(&hands.out);
        let changed = is_other || out.as_ref().map(|it| it.2) != hands.out.as_ref().map(|it| it.2);
        hands.out = out;
        if is_other {
            let pictures = &self.engines.pictures;
            let side = pictures.side(SIDES[1]);
            let shots = self.inspect.hands.out.iter().flat_map(|it| it.1.iter());
            let wanted = shots.map(|shot| Wanted {
                path: Arc::clone(&shot.path),
                modified: shot.modified,
                side,
            });
            pictures.thumbnails.show(VIEW, wanted.collect());
        }
        changed
    }

    /// The cards that are out, with the sign of their folder before them.
    pub(crate) fn hand(&self) -> Option<El> {
        let hands = &self.inspect.hands;
        let (path, shots, open) = hands.out.as_ref()?;
        let (folder, [left, top]) = hands.from?;
        let tab = self.tab_of(folder.panel)?;
        // The list may show something else by now.
        let item = tab.item(folder.id)?;
        if tab.path_of(folder.id).as_deref() != Some(&**path) {
            return None;
        }
        let size = folder.size;
        let look = &self.look;
        let pictures = &self.engines.pictures;
        let side = (size * SIDE).clamp(SIDES[0], SIDES[1]);
        // Fast at first, then slower.
        let open = 1.0 - (1.0 - open).powi(3);
        let middle = (shots.len() as f32 - 1.0) / 2.0;
        let cards = shots.iter().enumerate().filter_map(|(at, shot)| {
            let small = pictures.thumbnail(&shot.path, shot.modified, SIDES[1])?;
            let pixels = pictures.textures.of(small.id, &small.pixels);
            let from_middle = at as f32 - middle;
            let x = (size - side) / 2.0 + from_middle * side * SPREAD * open;
            let up = size * 0.2 - (side * 0.72 - from_middle.abs() * side * 0.08) * open;
            Some(
                rune::el()
                    .key(format!("hand/{at}"))
                    .pin(Some(x), Some(up), None, None)
                    .size(side, side)
                    .radius(look.corner(style::TINY))
                    .clip_rounded(look.corner(style::TINY))
                    .border(2.0, rune::Color::WHITE)
                    .fill(look.colors.field)
                    .pixels_fit(&pixels, SurfaceFit::Fill)
                    .rotate(from_middle * LEANS * open)
                    .opacity((open * 2.0).min(1.0))
                    .a11y_hidden(),
            )
        });
        let sign = super::sign_of(self, tab, folder.id, &item, size);
        Some(
            rune::el()
                .key("hand")
                .pin(Some(left), Some(top), None, None)
                .size(size, size)
                .children(cards)
                .child(rune::el().pin(Some(0.0), Some(0.0), None, None).child(sign)),
        )
    }
}

#[cfg(any(test, feature = "pictures"))]
impl App {
    /// Has the cards of a folder in the list out, for pictures.
    pub(crate) fn show_hand(&mut self, name: &str, at: [f32; 2], size: f32) {
        let path = self.tab().path.join(name);
        let ids = 0..self.tab().listing.end();
        let is_it = |id: &u32| self.tab().path_of(*id).as_deref() == Some(&*path);
        let Some(id) = ids.into_iter().find(is_it) else {
            return;
        };
        let folder = Folder {
            panel: self.panels.active(),
            id,
            sign: [0.0; 2],
            size,
        };
        self.inspect.hands.rest(path, folder, at);
        for _ in 0..80 {
            self.poll_hands(&mut Tx::default());
            std::thread::sleep(Duration::from_millis(10));
        }
        self.settle();
    }
}
