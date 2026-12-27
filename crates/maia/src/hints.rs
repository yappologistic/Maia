//! Click By Letters: everything that can be pressed gets a tag, and typing a tag presses it.
//!
//! What is tagged is read from the window as it was drawn, so every button, row and menu is
//! reached without knowing of this. How one is pressed is only known to its element, which is
//! made anew at each drawing: the one that is wanted is picked out then, and pressed after.

use std::cell::RefCell;
use std::time::Duration;

use maia_ui::style;
use rune::{El, ElementInfo, Key, KeyEvent, PointerHandler, Tx, TxHandler, WakeKey};

use crate::app::App;
use crate::frame::Rect;

/// Letters in the order they are easiest to type.
const LETTERS: &str = "asdfjklghqweruiotyzxcvbnmp";
/// What an element is that can be pressed, besides boxes to tick and to type in.
const PRESSED: [&str; 11] = [
    "button",
    "link",
    "tab",
    "option",
    "row",
    "treeitem",
    "switch",
    "radio",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
];
/// What is there to be read, and what alone can be pressed in it: a table has rows, and a page can
/// have boxes to tick, which are only shown.
const READ: [&str; 2] = ["document", "table"];
const PRESSED_THERE: [&str; 2] = ["button", "link"];
/// What is smaller cannot be seen, and what is a larger part of the window holds other things.
const LEAST: f32 = 4.0;
const MOST: f32 = 0.2;
/// The size of a tag, with the room for a letter.
const HIGH: f32 = 17.0;
const LETTER: f32 = 8.5;
const AROUND: f32 = 8.0;
/// Rows whose tops are as near as this read as one line.
const LINE: f32 = 6.0;
/// How often a window is drawn in the search for what is to be pressed.
const TRIES: u8 = 4;
const AGAIN: WakeKey = WakeKey::new(33);

/// Something that can be pressed.
#[derive(Clone, Debug, PartialEq)]
struct Target {
    key: String,
    /// The key of what it is in. Every row has a box of the same key.
    within: Option<String>,
    role: &'static str,
    rect: Rect,
}

/// A target with its letters.
#[derive(Clone, Debug)]
struct Tag {
    name: String,
    target: Target,
    /// Where the tag is drawn.
    at: (f32, f32),
}

/// The tags that are shown.
#[derive(Debug, Default)]
pub struct Hints {
    tags: Vec<Tag>,
    typed: String,
}

/// What is to be pressed.
struct Wanted {
    target: Target,
    /// With the other button.
    other: bool,
    tries: u8,
}

/// How that is done.
#[derive(Clone)]
enum Press {
    One(TxHandler),
    Other(PointerHandler),
}

/// What is pressed once the window is drawn.
#[derive(Default)]
pub struct Presses {
    wanted: Option<Wanted>,
    found: RefCell<Option<Press>>,
    /// Counts what was wanted. Lists draw their rows anew when it changes.
    pub asked: u64,
}

/// `count` names, none of them the beginning of another.
fn names(count: usize) -> Vec<String> {
    if count <= LETTERS.len() {
        return LETTERS.chars().take(count).map(String::from).collect();
    }
    let pairs = LETTERS
        .chars()
        .flat_map(|one| LETTERS.chars().map(move |other| format!("{one}{other}")));
    pairs.take(count).collect()
}

/// What can be pressed of what is drawn, in reading order.
fn targets(elements: &[ElementInfo]) -> Vec<Target> {
    let window = elements.first().map_or([0.0; 4], |window| window.rect);
    let whole = window[2] * window[3];
    let is_target = |el: &&ElementInfo| {
        let role = PRESSED.contains(&el.role) || el.role.ends_with("box");
        let [_, _, w, h] = el.visible;
        // The words of a row do what the row does.
        let role = role && el.key.as_deref() != Some("name");
        let seen = w >= LEAST && h >= LEAST && w * h <= whole * MOST && el.opacity > 0.0;
        role && seen && !el.inert && !el.disabled && !el.exiting
    };
    let above = |el: &ElementInfo| el.parent.and_then(|at| elements.get(at));
    let mut all: Vec<Target> = elements
        .iter()
        .filter(is_target)
        .filter_map(|el| {
            let [x, y, w, h] = el.visible;
            let mut around = std::iter::successors(above(el), |outer| above(outer));
            let is_shown = around.clone().any(|outer| READ.contains(&outer.role));
            if is_shown && !PRESSED_THERE.contains(&el.role) {
                return None;
            }
            Some(Target {
                key: el.key.clone()?,
                within: around.find_map(|outer| outer.key.clone()),
                role: el.role,
                rect: Rect { x, y, w, h },
            })
        })
        .collect();
    // Two that lie on each other are one to press.
    all.dedup_by(|one, other| {
        let near = |one: f32, other: f32| (one - other).abs() < 1.0;
        let (a, b) = (&one.rect, &other.rect);
        near(a.x, b.x) && near(a.y, b.y) && near(a.w, b.w) && near(a.h, b.h)
    });
    #[expect(clippy::cast_possible_truncation, reason = "points of a window")]
    all.sort_by_key(|it| ((it.rect.y / LINE).round() as i32, it.rect.x as i32));
    all
}

/// The targets with a tag each, at their left. A tag that would lie on another moves on.
fn tagged(targets: Vec<Target>, window: (f32, f32)) -> Vec<Tag> {
    let mut placed: Vec<Rect> = Vec::with_capacity(targets.len());
    let names = names(targets.len());
    let tags = targets.into_iter().zip(names).map(|(target, name)| {
        #[expect(clippy::cast_precision_loss, reason = "a tag has two letters at most")]
        let wide = AROUND + LETTER * name.len() as f32;
        let Rect { x, y, h, .. } = target.rect;
        let mut tag = Rect {
            x: (x + 1.0).clamp(0.0, (window.0 - wide).max(0.0)),
            y: (y + (h - HIGH) * 0.5).clamp(0.0, (window.1 - HIGH).max(0.0)),
            w: wide,
            h: HIGH,
        };
        let covers = |one: &Rect, tag: &Rect| {
            one.x < tag.x + tag.w
                && tag.x < one.x + one.w
                && one.y < tag.y + tag.h
                && tag.y < one.y + one.h
        };
        while let Some(other) = placed.iter().find(|other| covers(other, &tag)) {
            tag.x = other.x + other.w + 1.0;
        }
        let at = (tag.x, tag.y);
        placed.push(tag);
        Tag { name, target, at }
    });
    tags.collect()
}

impl App {
    /// Shows the tags.
    pub fn show_hints(tx: &mut Tx) {
        tx.read_elements(move |app: &mut App, elements, _| {
            let targets = targets(elements);
            if targets.is_empty() {
                app.notices.say("There is nothing to press here");
                return;
            }
            let window = elements.first().map_or([0.0; 4], |window| window.rect);
            app.input.hints = Some(Hints {
                tags: tagged(targets, (window[2], window[3])),
                typed: String::new(),
            });
        });
    }

    /// A key while tags are shown. All of them are for the tags.
    pub fn hint_key(&mut self, event: &KeyEvent, tx: &mut Tx) {
        let Some(hints) = self.input.hints.as_mut() else {
            return;
        };
        match &event.key {
            Key::Backspace => {
                hints.typed.pop();
            }
            Key::Text(typed) => {
                for letter in typed.chars() {
                    hints.typed.push(letter.to_ascii_lowercase());
                    let typed = &hints.typed;
                    let mut left = hints.tags.iter().filter(|tag| tag.name.starts_with(typed));
                    match left.next() {
                        Some(tag) if tag.name == *typed => {
                            let target = tag.target.clone();
                            return self.want_label(
                                target,
                                letter.is_uppercase() || event.mods.shift,
                                tx,
                            );
                        }
                        Some(_) => {}
                        None => {
                            self.input.hints = None;
                            return;
                        }
                    }
                }
            }
            Key::Modifier { .. } => {}
            _ => self.input.hints = None,
        }
    }

    fn want_label(&mut self, target: Target, other: bool, tx: &mut Tx) {
        self.input.hints = None;
        if !other && matches!(target.role, "textbox" | "searchbox") {
            tx.focus(target.key, true);
            return;
        }
        self.input.presses.asked += 1;
        self.input.presses.wanted = Some(Wanted {
            target,
            other,
            tries: 0,
        });
        tx.wake_after_key(AGAIN, Duration::ZERO);
    }

    /// Looks for what is to be pressed in what is about to be drawn.
    pub fn seek(&self, el: El) -> El {
        if let Some(wanted) = &self.input.presses.wanted
            && self.input.presses.found.borrow().is_none()
            && let Some(found) = find(&el, None, wanted)
        {
            *self.input.presses.found.borrow_mut() = Some(found);
        }
        el
    }

    /// Presses what was found.
    pub(crate) fn poll_hints(&mut self, tx: &mut Tx) -> bool {
        let Some(wanted) = &mut self.input.presses.wanted else {
            return false;
        };
        let Some(press) = self.input.presses.found.take() else {
            wanted.tries += 1;
            if wanted.tries > TRIES {
                self.input.presses.wanted = None;
            }
            tx.wake_after_key(AGAIN, Duration::from_millis(10));
            return true;
        };
        let rect = wanted.target.rect;
        self.input.presses.wanted = None;
        let (x, y) = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
        tx.read_elements_erased(move |state, _, tx| match press {
            Press::One(press) => press.call(state, tx),
            Press::Other(press) => {
                let mut at = rune::PointerEvent::default();
                (at.window_x, at.window_y) = (x, y);
                press.call(state, at, tx);
            }
        });
        true
    }

    /// The tags over everything else.
    pub fn hint_layer(&self) -> Option<El> {
        let hints = self.input.hints.as_ref()?;
        let c = &self.look.colors;
        let left = hints.tags.iter();
        let left = left.filter(|tag| tag.name.starts_with(&hints.typed));
        let tags = left.map(|tag| {
            let letters = tag.name.chars().enumerate().map(|(at, letter)| {
                let typed = at < hints.typed.len();
                maia_ui::line(
                    letter.to_ascii_uppercase().to_string(),
                    style::HEAD,
                    c.on_accent,
                )
                .w(LETTER)
                .align(rune::Align::Center)
                .opacity(if typed { 0.5 } else { 1.0 })
            });
            rune::row()
                .key(format!("hint/{}", tag.name))
                .pin(Some(tag.at.0), Some(tag.at.1), None, None)
                .h(HIGH)
                .px(AROUND * 0.5)
                .items_center()
                .radius(self.look.corner(4.0))
                .fill(c.accent)
                .border(1.0, c.sheet)
                .children(letters)
                .a11y_hidden()
        });
        let over = self.over.popup.as_ref().map(crate::popup::Popup::uppermost);
        let over = over.unwrap_or_else(|| "window".to_owned());
        let layer = rune::el()
            .key("hints")
            // Menus are drawn over everything that is only pinned, and these go over menus.
            .anchored_backdrop(over)
            .w_full()
            .h_full()
            .role("dialog")
            .label("Type the letters of what you want to press")
            .children(tags)
            .modal_tx(true, |app: &mut App, _: &mut Tx| app.input.hints = None);
        Some(layer)
    }
}

#[cfg(test)]
impl Hints {
    /// The letters of the elements with the key `key`.
    pub fn all_of(&self, key: &str) -> Vec<String> {
        let tags = self.tags.iter().filter(|tag| tag.target.key == key);
        tags.map(|tag| tag.name.clone()).collect()
    }

    /// What can be pressed, each by its key.
    pub fn keys(&self) -> Vec<&str> {
        self.tags
            .iter()
            .map(|tag| tag.target.key.as_str())
            .collect()
    }

    /// The letters of the first of them.
    pub fn tag_of(&self, key: &str) -> Option<String> {
        self.all_of(key).into_iter().next()
    }
}

/// How `wanted` is pressed, when it is `el` or in it. `within` is the key of what `el` is in, as
/// far as that is known.
fn find(el: &El, within: Option<&str>, wanted: &Wanted) -> Option<Press> {
    let (key, target) = (el.key.as_deref(), &wanted.target);
    let there = within.is_none_or(|within| target.within.as_deref() == Some(within));
    if there && key == Some(target.key.as_str()) {
        let press = if wanted.other {
            let press = el.handlers.on_secondary_press.clone();
            press.map(|press| Press::Other(PointerHandler(press)))
        } else {
            let press = el.handlers.on_press.clone();
            press.map(|press| Press::One(TxHandler(press)))
        };
        if press.is_some() {
            return press;
        }
    }
    let within = key.or(within);
    let mut inner = el.children.iter();
    inner.find_map(|child| find(child, within, wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_name_begins_another() {
        assert_eq!(names(3), ["a", "s", "d"]);
        let many = names(60);
        assert_eq!(many.len(), 60);
        assert!(many.iter().all(|name| name.len() == 2));
        assert_eq!(names(10_000).len(), 26 * 26, "more than anyone could read");
    }

    #[test]
    fn tags_do_not_cover_each_other() {
        let target = |x: f32| Target {
            key: x.to_string(),
            within: None,
            role: "button",
            rect: Rect {
                x,
                y: 10.0,
                w: 12.0,
                h: 20.0,
            },
        };
        let tags = tagged(
            vec![target(0.0), target(12.0), target(24.0)],
            (400.0, 300.0),
        );
        let xs: Vec<f32> = tags.iter().map(|tag| tag.at.0).collect();
        assert!(xs.windows(2).all(|two| two[1] - two[0] >= AROUND + LETTER));
    }
}
