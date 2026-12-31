//! The bar along the foot of the window that asks for a file.

use maia_desktop::picker::Picker;
use maia_desktop::portal::{Choice, Mode};
use maia_ui::{Button, IconButton, Item, Kind, Look, TextField, check, icons, line, style};
use rune::{El, Tx};

use super::Picking;
use crate::app::App;
use crate::popup::{Hook, Lines};

/// How high the bar is.
pub const HIGH: f32 = 50.0;
/// The key of the field for the name.
pub const NAME: &str = "pick/name";

/// The least room for the name to save under, or for what is said about the choice.
const NAMED: f32 = 150.0;
const SAID: f32 = 90.0;
const PAD: f32 = 12.0;
/// The width of a window from which on the bar of a dialog to save says what is saved.
const TITLED: f32 = 720.0;
/// The button that has what does not fit.
const MORE: f32 = 30.0;

/// About how wide `text` is in the type of buttons. What is laid out by it is cut off in the
/// worst case, not placed wrong.
fn width(text: &str) -> f32 {
    text.chars().count() as f32 * 7.2
}

/// What a part that asks something opens: a list, above it.
#[derive(Clone, Copy)]
enum Opens {
    Filters,
    Question(usize),
    All,
}

/// The room of the bar that is not given away yet. It is taken from the right.
struct Room {
    right: f32,
    /// What the name, or the words in its place, keep.
    keep: f32,
}

impl Room {
    /// Takes `wide` points and says where they begin, when they are there.
    fn take(&mut self, wide: f32) -> Option<f32> {
        let left = self.right - wide;
        (left >= self.keep).then(|| {
            self.right = left - 8.0;
            left
        })
    }
}

/// The bar of a window that is `size` large.
pub fn bar(app: &App, picking: &Picking, size: (f32, f32)) -> El {
    let look = &app.look;
    let picker = &picking.picker;
    let (said, can) = picking.summary(app.tab());
    let label = picker.accept_label().to_owned();
    let answer = (width(&label) + 28.0).clamp(80.0, 180.0);
    let top = size.1 - HIGH;
    let is_saving = picker.pick().mode == Mode::Save;
    let room = Room {
        right: size.0 - PAD - answer - 8.0 - 80.0 - PAD,
        keep: PAD + if is_saving { NAMED } else { SAID } + 8.0,
    };
    let (parts, left_out) = choices(look, picker, room, top);
    let more = left_out.then(|| {
        IconButton::new(look, "pick/more", &icons::ELLIPSIS, "More Choices")
            .size(MORE)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.pick_choices(Opens::All, [PAD, top], tx);
            })
            .el()
    });
    let left = if is_saving {
        name_field(look, picking, size.0 > TITLED)
    } else {
        let said =
            (!said.is_empty()).then(|| line(said, style::META, look.colors.quiet).truncate());
        rune::col()
            .justify_center()
            .child(title(look, picker))
            .children(said)
    };
    let no = Button::new(look, "pick/cancel", "Cancel")
        .on_press(|app: &mut App, tx: &mut Tx| app.pick_nothing(tx))
        .el()
        .w(80.0);
    let go = Button::new(look, "pick/go", label)
        .kind(Kind::Main)
        .off(!can)
        .on_press(|app: &mut App, tx: &mut Tx| app.pick_go(tx))
        .el()
        .w(answer);
    // What goes on is first in the manner of Windows, and the way out last.
    let answers = if look.is_windows() {
        [go, no]
    } else {
        [no, go]
    };
    rune::row()
        .key("pick")
        .role("group")
        .label(picker.title())
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(HIGH)
        .px(PAD)
        .gap(8.0)
        .items_center()
        .child(left.grow(1.0).shrink().min_w(0.0))
        .children(more)
        .children(parts)
        .children(answers)
}

/// What can be chosen besides files, as much of it as there is `room` for: the filter, then
/// questions. And whether something is left out.
fn choices(look: &Look, picker: &Picker, mut room: Room, top: f32) -> (Vec<El>, bool) {
    let pick = picker.pick();
    let mut parts = Vec::new();
    if let Some(filter) = picker.filter().and_then(|at| pick.filters.get(at)) {
        let wide = (width(&filter.name) + 34.0).clamp(80.0, 220.0);
        if let Some(left) = room.take(wide) {
            let (label, at) = (format!("Filter: {}", filter.name), [left, top]);
            let opens = Opens::Filters;
            parts.push(chooser(
                look,
                "filter",
                &label,
                &filter.name,
                wide,
                at,
                opens,
            ));
        }
    }
    let mut left_out = parts.is_empty() && !pick.filters.is_empty();
    for (at, question) in pick.choices.iter().enumerate().rev() {
        let on = picker.chosen().get(at).map_or("", String::as_str);
        let words = answer_of(question, on);
        let wide = if question.options.is_empty() {
            (width(&question.label) + 44.0).min(240.0)
        } else {
            (width(&question.label) + width(&words) + 44.0).clamp(80.0, 260.0)
        };
        // When others come after it, there has to be room for the button that has them.
        let spare = if at == 0 { 0.0 } else { MORE + 8.0 };
        let fits = room.take(wide + spare).map(|left| left + spare);
        let Some(left) = fits.filter(|_| !left_out) else {
            left_out = true;
            break;
        };
        parts.push(if question.options.is_empty() {
            tick(look, at, &question.label, on == "true", wide)
        } else {
            let words = format!("{}: {words}", question.label);
            let key = format!("question/{at}");
            let opens = Opens::Question(at);
            chooser(look, &key, &words, &words, wide, [left, top], opens)
        });
    }
    parts.reverse();
    (parts, left_out)
}

fn title(look: &Look, picker: &Picker) -> El {
    line(picker.title(), style::LABEL, look.colors.ink)
        .role("heading")
        .truncate()
}

/// The field for the name to save under, after the title where there is room for it.
fn name_field(look: &Look, picking: &Picking, is_titled: bool) -> El {
    let field = TextField::new(look, NAME, &picking.name, "Name").el(
        |app: &mut App| match &mut app.picking {
            Some(picking) => &mut picking.name,
            None => &mut app.input.nowhere,
        },
        |_: &mut App, _: &mut Tx| {},
        |app: &mut App, tx: &mut Tx| app.pick_go(tx),
    );
    rune::row()
        .gap(12.0)
        .items_center()
        .children(is_titled.then(|| title(look, &picking.picker).max_w(240.0)))
        .child(field.grow(1.0).shrink().max_w(460.0))
}

/// The words of the option with the id `on`.
fn answer_of(question: &Choice, on: &str) -> String {
    let known = question.options.iter().find(|(id, _)| id == on);
    known.map_or(on, |(_, words)| words).to_owned()
}

/// Something that says what is chosen, and opens the list of what can be.
fn chooser(
    look: &Look,
    key: &str,
    label: &str,
    words: &str,
    wide: f32,
    at: [f32; 2],
    opens: Opens,
) -> El {
    let c = &look.colors;
    let row = rune::row()
        .key(format!("pick/{key}"))
        .size(wide, style::HIGH)
        .pl(10.0)
        .pr(8.0)
        .gap(6.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("combobox")
        .label(label)
        .child(
            line(words, style::TEXT, c.ink)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(rune::icon(&icons::CHEVRON_UP, 14.0).color(c.quiet));
    let ground = look.field_ground();
    look.answers(look.like_field(row, ground), Some(ground))
        .on_press(move |app: &mut App, tx: &mut Tx| app.pick_choices(opens, at, tx))
}

/// A question that is a yes or no.
fn tick(look: &Look, at: usize, label: &str, on: bool, wide: f32) -> El {
    let c = &look.colors;
    let row = rune::row()
        .key(format!("pick/question/{at}"))
        .size(wide, style::HIGH)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("checkbox")
        .label(label)
        .checked(on)
        .child(check(look, on, false))
        .child(
            line(label, style::TEXT, c.ink)
                .truncate()
                .shrink()
                .min_w(0.0),
        );
    look.answers(row, None)
        .on_press(move |app: &mut App, _: &mut Tx| app.pick_tick(at, !on))
}

impl App {
    fn pick_tick(&mut self, question: usize, yes: bool) {
        if let Some(picking) = &mut self.picking {
            picking.picker.answer_yes_or_no(question, yes);
        }
    }

    /// Opens the list of the program's filters, over the bar.
    pub fn pick_filters(tx: &mut Tx) {
        tx.read_layout("pick", |_: &mut Self, bar, tx| {
            let filter = move |app: &mut Self, at: Option<[f32; 4]>, tx: &mut Tx| {
                if let Some([x, y, ..]) = at.or(bar) {
                    app.pick_choices(Opens::Filters, [x, y], tx);
                }
            };
            tx.read_layout("pick/filter", filter);
        });
    }

    fn pick_choices(&mut self, opens: Opens, at: [f32; 2], tx: &mut Tx) {
        let Some(picking) = &self.picking else { return };
        let picker = &picking.picker;
        let mut lines = Lines::new();
        let all = matches!(opens, Opens::All);
        let filters = &picker.pick().filters;
        if !filters.is_empty() && !matches!(opens, Opens::Question(_)) {
            lines.head("Filter");
            for (at, filter) in filters.iter().enumerate() {
                let item = Item::act(&filter.name).turned(picker.filter() == Some(at));
                lines.line(item, move |app, _| app.pick_filter(at));
            }
        }
        for (question, asked) in picker.pick().choices.iter().enumerate() {
            if !all && !matches!(opens, Opens::Question(at) if at == question) {
                continue;
            }
            let on = picker.chosen().get(question).map_or("", String::as_str);
            if asked.options.is_empty() {
                let yes = on == "true";
                let item = Item::act(&asked.label).turned(yes);
                lines
                    .rule()
                    .line(item, move |app, _| app.pick_tick(question, !yes));
                continue;
            }
            lines.rule().head(&asked.label);
            for (option, (id, words)) in asked.options.iter().enumerate() {
                lines.line(Item::act(words).turned(id == on), move |app, _| {
                    if let Some(picking) = &mut app.picking {
                        picking.picker.choose(question, option);
                    }
                });
            }
        }
        self.open_menu(lines, Some(Hook::Point(at)), tx);
    }
}

/// What is typed as the name, for tests.
#[cfg(test)]
pub fn name(picking: &Picking) -> &rune::TextEdit {
    &picking.name
}
