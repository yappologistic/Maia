//! The ticks under the row: one for each item, or for as many as there is room for, swelling round
//! a pin at the one that is out.

use maia_ui::{line, style, words};
use rune::{Color, Cursor, Drag, El, Phase, Shape, SurfaceFit, Tx};

use super::runs;
use crate::app::App;
use crate::inspect::{sign_of, thumbnail};
use crate::list;
use crate::panels::Id;
use crate::tab::Tab;

/// From one tick to the next: wider when there are few, so that they can be hit.
const PITCH: [f32; 2] = [5.0, 12.0];
/// How long they like to be together.
const LONG: f32 = 260.0;
/// The longest that they get.
const LONGEST: f32 = 760.0;
/// How high a tick is, and one at the pin.
const HIGH: [f32; 2] = [5.0, 18.0];
/// Where they stand, from the top of their room.
const FLOOR: f32 = 30.0;
/// Room at both ends, which the pointer has as well.
const END: f32 = 12.0;

/// Ticks for `count` items in the room there is.
#[derive(Clone, Copy)]
struct Scale {
    ticks: usize,
    pitch: f32,
}

impl Scale {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "as many ticks as fit on a screen"
    )]
    fn new(count: usize, wide: f32) -> Self {
        let pitch = (LONG / count.max(1) as f32).clamp(PITCH[0], PITCH[1]);
        let room = (wide - END * 2.0).clamp(PITCH[1], LONGEST);
        let ticks = count.min((room / pitch) as usize + 1);
        Self { ticks, pitch }
    }

    #[expect(clippy::cast_precision_loss, reason = "as many ticks as fit")]
    fn long(self) -> f32 {
        self.ticks.saturating_sub(1) as f32 * self.pitch
    }
}

/// The ticks of `tab` in `room`, with a word where each run of the order begins.
#[expect(clippy::cast_precision_loss, reason = "a share of a line")]
pub fn ticks(app: &App, panel: Id, tab: &Tab, at: usize, room: [f32; 2]) -> El {
    let c = &app.look.colors;
    let count = tab.view.items.len();
    let scale = Scale::new(count, room[0]);
    let long = scale.long();
    let share = |place: usize| place as f32 / count.saturating_sub(1).max(1) as f32;
    let share_of = move |x: f32| (x - END) / long.max(1.0);
    let peek = app.views.stacks.peek.filter(|(of, _)| *of == tab.id);
    let peek = peek.map(|(_, place)| place);
    let runs = app.views.stacks.runs.of(app, tab);
    let wide = |word: &str| rune::text::measure(word, &[], style::SMALL, None).0;
    let said = runs::fitting(&runs, count, long, wide);
    let start = ((room[0] - long) * 0.5).round();
    let body = rune::el().key("ticks").size(room[0], room[1]);
    if count < 2 {
        return body;
    }
    let marks = said.into_iter().map(|(x, word)| {
        line(word.to_owned(), style::SMALL, c.quiet)
            .key(format!("run/{x}"))
            .pin(Some(END + x - 1.0), Some(FLOOR + 4.0), None, None)
    });
    let grip = rune::el()
        .key("grip")
        .pin(Some(start - END), Some(0.0), None, None)
        .size(long + END * 2.0, room[1])
        .role("slider")
        .label("Place in the list")
        .a11y_value(format!("{} of {count}", (at + 1).min(count)))
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .cursor(Cursor::Pointer)
        .on_pointer_move_local(move |app: &mut App, at: rune::PointerEvent, tx: &mut Tx| {
            app.ticks_pointed(panel, Some(share_of(at.x)), tx);
        })
        .on_hover_change(move |app: &mut App, on, tx: &mut Tx| {
            if !on {
                app.ticks_pointed(panel, None, tx);
            }
        })
        .on_drag(move |app: &mut App, drag: &mut Drag, _: &mut Tx| {
            if drag.phase != Phase::Up {
                app.pin_taken(panel, share_of(drag.x));
            }
        })
        .child(lines(scale, share(at), peek.map(share), [c.ink, c.quiet]))
        .children(marks);
    let peek = peek.and_then(|place| peek_card(app, tab, place, start + share(place) * long, room));
    body.child(grip).children(peek)
}

/// The ticks themselves, with the pin `at` a share of the way and one that is pointed at.
#[expect(clippy::cast_precision_loss, reason = "as many ticks as fit")]
fn lines(scale: Scale, at: f32, pointed: Option<f32>, [ink, quiet]: [Color; 2]) -> El {
    let last = scale.ticks.saturating_sub(1).max(1) as f32;
    let pointed = pointed.map(|share| (share * last).round());
    let pin = at * last;
    let tick = |x: f32, high: f32, wide: f32| {
        let left = END + x * scale.pitch - wide * 0.5;
        [left, FLOOR - high, wide, high]
    };
    let ticks = (0..scale.ticks).fold(Shape::new(), |shape, n| {
        let x = n as f32;
        // Some three ticks on either side rise with it.
        let near = (-((x - pin) / 3.5).powi(2)).exp();
        let high = HIGH[0] + (HIGH[1] - HIGH[0]) * near;
        let color = if pointed == Some(x) {
            ink
        } else {
            quiet.alpha(quiet.a * (0.4 + 0.6 * near))
        };
        shape.rect(tick(x, high, 1.0), color)
    });
    let [left, top, wide, _] = tick(pin, HIGH[1] + 8.0, 5.0);
    let head = [left, top - 1.0, wide, wide];
    rune::el()
        .key("lines")
        .size(scale.long() + END * 2.0, FLOOR)
        .shape(
            ticks
                .rect(tick(pin, HIGH[1] + 6.0, 1.5), ink)
                .rounded_rect(head, wide * 0.5, ink),
        )
        .inert()
}

/// The item at `place`, shown above its tick before it is gone to.
fn peek_card(app: &App, tab: &Tab, place: usize, x: f32, room: [f32; 2]) -> Option<El> {
    const PICTURE: f32 = 36.0;
    const NAME: f32 = 260.0;
    const PAD: f32 = 6.0;
    let (look, c) = (&app.look, &app.look.colors);
    let id = *tab.view.items.get(place)?;
    let item = tab.item(id)?;
    let name = list::name_of(&item, app.settings.show_ext);
    let long = rune::text::measure(&name, &[], style::TEXT, None).0.ceil();
    let wide = PICTURE + long.min(NAME) + PAD * 5.0;
    let sign = match thumbnail(app, tab, id, &item, PICTURE) {
        Some(picture) => {
            let textures = &app.engines.pictures.textures;
            let pixels = textures.of(picture.id, &picture.pixels);
            rune::el()
                .size(PICTURE, PICTURE)
                .radius(look.corner(style::TINY))
                .pixels_fit(&pixels, SurfaceFit::Fill)
        }
        None => sign_of(app, tab, id, &item, PICTURE),
    };
    let card = rune::row()
        .key("peek")
        .pin(
            Some((x - wide * 0.5).clamp(0.0, (room[0] - wide).max(0.0))),
            Some(-(PICTURE + PAD * 2.0) - 2.0),
            None,
            None,
        )
        .size(wide, PICTURE + PAD * 2.0)
        .padding(PAD)
        .gap(PAD * 1.5)
        .items_center()
        .inert()
        .child(sign)
        .child(
            words(name, style::TEXT, c.ink)
                .nowrap()
                .truncate_middle()
                .shrink()
                .min_w(0.0),
        );
    Some(look.float(card, style::CONTROL))
}
