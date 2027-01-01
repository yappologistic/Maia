//! The first pictures of a folder, which come out above it like a hand of cards while the pointer
//! rests on it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_media::calendar::Shot;
use maia_media::peek::Peek;
use maia_media::thumbnail::Wanted;
use maia_ui::{Look, style};
use rune::{Color, El, Pixels, PointerEvent, SurfaceFit, Tx, WakeKey};

use crate::app::App;
use crate::list;
use crate::panels::Id;

/// Wakes the window when the pointer has rested, and while the cards move.
const MOVES: WakeKey = WakeKey::new(42);
/// The shortest wait between two rounds while they move.
const LEAST: Duration = Duration::from_millis(4);
/// What their pictures are asked for by. Nothing else has so high a number.
const VIEW: u64 = u64::MAX;
/// The longer side of a card for each point of the folder's sign, and its least and most.
const SIDE: f32 = 0.78;
const SIDES: [f32; 2] = [36.0, 150.0];
/// How far the outer cards lean, in radians.
const LEANS: f32 = 0.26;
/// How far cards are from each other, how high the middle one of them comes, and how much lower
/// the next ones are: all for each point of a card's side.
const SPREAD: f32 = 0.5;
const COMES: f32 = 0.62;
const SINKS: f32 = 0.08;
/// The white around a picture.
const EDGE: f32 = 2.0;
/// Cards keep that far from the edges of the list.
const AIR: f32 = 4.0;

/// What the pointer rests on, and what is out of it.
pub struct Hands {
    peek: Peek,
    rests: Option<PathBuf>,
    /// The folder that they come out of.
    from: Option<Folder>,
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

    /// The pointer is at `folder`, which is at `path`.
    fn rest(&mut self, path: PathBuf, folder: Folder) {
        if self.rests.as_ref() != Some(&path) {
            // What is in it may be different since the last time.
            self.peek.forget(&path);
            self.rests = Some(path);
        }
        self.from = Some(folder);
    }
}

/// A folder in a list with large signs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Folder {
    /// The panel its list is in.
    pub panel: Id,
    /// Its number there.
    pub id: u32,
}

/// `el`, the element of `folder`, has cards come out while the pointer rests on it.
pub fn comes_out_of(el: El, folder: Folder) -> El {
    el.on_pointer_move_local(move |app: &mut App, at: PointerEvent, _: &mut Tx| {
        let tab = app.tab_of(folder.panel);
        if at.pressing {
            app.inspect.hands.leave();
        } else if let Some(path) = tab.and_then(|tab| tab.path_of(folder.id)) {
            app.inspect.hands.rest(path, folder);
        }
    })
    .on_hover_change(move |app: &mut App, is_there: bool, _: &mut Tx| {
        // The next one may have the pointer already.
        if !is_there && app.inspect.hands.from == Some(folder) {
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

    /// The cards that are out over the list of `panel`, which has `room`.
    pub(crate) fn hand(&self, panel: Id, room: [f32; 2]) -> Option<El> {
        let hands = &self.inspect.hands;
        let (path, shots, open) = hands.out.as_ref()?;
        let folder = hands.from.filter(|from| from.panel == panel)?;
        let panel = self.panels.get(panel)?;
        let tab = panel.tab();
        // The list may show something else by now.
        let item = tab.item(folder.id)?;
        if tab.path_of(folder.id).as_deref() != Some(&**path) {
            return None;
        }
        let ([left, top], size) = list::tiles::sign_at(tab, &self.look, folder.id, room)?;
        let sign = [left, top + panel.under(&self.look)];
        let pictures = &self.engines.pictures;
        let small = shots
            .iter()
            .map(|shot| pictures.thumbnail(&shot.path, shot.modified, SIDES[1]));
        let small: Vec<_> = small.flatten().collect();
        let shapes: Vec<_> = small.iter().map(|small| small.size).collect();
        // Fast at first, then slower.
        let open = 1.0 - (1.0 - open).powi(3);
        let fan = Fan::new(&shapes, sign, size, room, open);
        let cards = small.iter().zip(&fan.cards).enumerate();
        let cards = cards.map(|(at, (small, card))| {
            let pixels = pictures.textures.of(small.id, &small.pixels);
            card_of(&self.look, card, &pixels)
                .key(format!("hand/{at}"))
                .opacity((open * 2.0).min(1.0))
        });
        // They come from behind the folder where there is room for them above it.
        let front = (!fan.is_before).then(|| {
            rune::el()
                .pin(Some(sign[0]), Some(sign[1]), None, None)
                .child(crate::git::at_corner(
                    &self.look,
                    tab,
                    folder.id,
                    size,
                    super::sign_of(self, tab, folder.id, &item, size),
                ))
        });
        Some(
            rune::el()
                .key("hand")
                .pin(Some(0.0), Some(0.0), None, None)
                .size(room[0], room[1])
                .children(cards)
                .children(front)
                .inert(),
        )
    }
}

/// `pixels` as a card with a white edge.
fn card_of(look: &Look, card: &Card, pixels: &Pixels) -> El {
    let [left, top] = card.at;
    let [wide, high] = card.size;
    let corner = look.corner(style::TINY);
    rune::el()
        .pin(Some(left - EDGE), Some(top - EDGE), None, None)
        .size(wide + EDGE * 2.0, high + EDGE * 2.0)
        .px(EDGE)
        .pt(EDGE)
        .radius(corner + EDGE)
        .fill(Color::WHITE)
        .shadow(2.0, 8.0, look.colors.shadow)
        .rotate(card.leans)
        .child(
            rune::el()
                .size(wide, high)
                .radius(corner)
                .pixels_fit(pixels, SurfaceFit::Fill),
        )
        .a11y_hidden()
}

/// One card of a hand: where it is in the list, how large, and how far it leans.
#[derive(Debug)]
struct Card {
    at: [f32; 2],
    size: [f32; 2],
    leans: f32,
}

/// Where the cards of a hand are.
#[derive(Debug)]
struct Fan {
    cards: Vec<Card>,
    /// Whether they lie before the folder and not behind it.
    is_before: bool,
}

impl Fan {
    /// Cards for pictures of the `shapes` which are `open` from 0 to 1, out of a sign of `size` at
    /// `sign` in a list with `room`. They stay inside of that.
    fn new(shapes: &[[u32; 2]], sign: [f32; 2], size: f32, room: [f32; 2], open: f32) -> Self {
        let side = (size * SIDE).clamp(SIDES[0], SIDES[1]);
        let middle = (shapes.len() as f32 - 1.0) / 2.0;
        let mut cards: Vec<Card> = shapes
            .iter()
            .enumerate()
            .map(|(at, shape)| {
                let [wide, high] = shape.map(|side| side.max(1) as f32);
                let scale = side / wide.max(high);
                let from_middle = at as f32 - middle;
                let across = size * 0.5 + from_middle * side * SPREAD * open;
                let down = size * 0.45 - side * (COMES - from_middle.abs() * SINKS) * open;
                let [wide, high] = [wide * scale, high * scale];
                Card {
                    at: [sign[0] + across - wide / 2.0, sign[1] + down - high / 2.0],
                    size: [wide, high],
                    leans: from_middle * LEANS * open,
                }
            })
            .collect();
        let (columns, rows): (Vec<_>, Vec<_>) = cards.iter().map(Card::reach).unzip();
        let (across, down) = (into(&columns, room[0]), into(&rows, room[1]));
        for card in &mut cards {
            card.at = [card.at[0] + across, card.at[1] + down];
        }
        Self {
            cards,
            // The same on all of their way.
            is_before: if open < 1.0 {
                Self::new(shapes, sign, size, room, 1.0).is_before
            } else {
                down > 0.0
            },
        }
    }
}

impl Card {
    /// From where to where it goes as it leans: across, and down.
    fn reach(&self) -> ([f32; 2], [f32; 2]) {
        let (sin, cos) = self.leans.abs().sin_cos();
        let [wide, high] = self.size.map(|side| side + EDGE * 2.0);
        let span = |at: f32, size: f32, long: f32| {
            let middle = at + size / 2.0;
            [middle - long / 2.0, middle + long / 2.0]
        };
        (
            span(self.at[0], self.size[0], wide * cos + high * sin),
            span(self.at[1], self.size[1], wide * sin + high * cos),
        )
    }
}

/// How far everything that goes from one end to another in `spans` has to move to be in `room`.
/// Its beginning is in when there is not enough for all of it.
fn into(spans: &[[f32; 2]], room: f32) -> f32 {
    let first = spans.iter().map(|span| span[0]).fold(f32::MAX, f32::min);
    let last = spans.iter().map(|span| span[1]).fold(f32::MIN, f32::max);
    let over = (last - (room - AIR)).max(0.0);
    (AIR - first).max(-over)
}

#[cfg(any(test, feature = "pictures"))]
impl App {
    /// Has the cards of a folder in the list out, for pictures.
    pub(crate) fn show_hand(&mut self, name: &str) {
        let path = self.tab().path.join(name);
        let ids = 0..self.tab().listing.end();
        let is_it = |id: &u32| self.tab().path_of(*id).as_deref() == Some(&*path);
        let Some(id) = ids.into_iter().find(is_it) else {
            return;
        };
        let folder = Folder {
            panel: self.panels.active(),
            id,
        };
        self.inspect.hands.rest(path, folder);
        for _ in 0..80 {
            self.poll_hands(&mut Tx::default());
            std::thread::sleep(Duration::from_millis(10));
        }
        self.settle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: [f32; 2] = [600.0, 400.0];

    fn fan(shapes: &[[u32; 2]], sign: [f32; 2], open: f32) -> Fan {
        let fan = Fan::new(shapes, sign, 96.0, ROOM, open);
        for card in &fan.cards {
            let (across, down) = card.reach();
            assert!(across[0] >= 0.0 && across[1] <= ROOM[0], "{card:?}");
            assert!(down[0] >= 0.0 && down[1] <= ROOM[1], "{card:?}");
        }
        fan
    }

    #[test]
    fn cards_have_the_shape_of_their_pictures_and_stay_in_the_list() {
        let shapes = [[300, 200], [200, 300], [40, 40]];
        let free = fan(&shapes, [200.0, 200.0], 1.0);
        assert!(!free.is_before);
        let ratios = free.cards.iter().map(|card| card.size[0] / card.size[1]);
        for (is, [wide, high]) in ratios.zip([[3.0, 2.0], [2.0, 3.0], [1.0, 1.0]]) {
            assert!((is - wide / high).abs() < 0.001, "{is}");
        }
        // Most of each is above the folder, which begins at 200.
        let above = |card: &Card| card.at[1] + card.size[1] / 2.0 < 210.0;
        assert!(free.cards.iter().all(above), "{free:?}");
        assert!(free.cards[0].leans < 0.0 && free.cards[2].leans > 0.0);
        // In the first row they lie before their folder, and at the sides they move in.
        for left in [0.0, 252.0, 504.0] {
            assert!(fan(&shapes, [left, 8.0], 1.0).is_before);
        }
        for left in [0.0, 504.0] {
            assert!(!fan(&shapes, [left, 200.0], 1.0).is_before);
        }
    }

    #[test]
    fn cards_begin_behind_their_folder() {
        let fan = fan(&[[300, 200], [200, 300]], [200.0, 8.0], 0.0);
        assert!(fan.is_before, "as they will be");
        for card in &fan.cards {
            assert!(card.at[1] > 8.0 && card.at[1] + card.size[1] < 104.0);
        }
    }
}
