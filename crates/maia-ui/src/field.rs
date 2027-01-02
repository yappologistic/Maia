//! A field to type in.

use std::collections::BTreeSet;
use std::rc::Rc;

use rune::{El, Icon, SecretInput, Span, TextEdit, Tx};

use crate::icons;
use crate::look::Look;
use crate::mac;
use crate::show::{line, turns};
use crate::style;

/// The height of a line of what is typed, whatever its size.
const LINE: f32 = 20.0;

/// How high a field in a row of Finder is, and how far it goes beyond the name at its sides, as
/// measured on macOS 26.
const IN_ROW: f32 = 16.0;
const BESIDE_NAME: f32 = 1.5;

/// Whether `letter` is not seen in a field although it is there: it does something to the text
/// around it, such as turning its direction, or it is no letter at all.
fn unseen(letter: char) -> bool {
    let is_mark = matches!(letter, '\u{61c}' | '\u{200e}' | '\u{200f}');
    is_mark || turns(letter) || letter.is_control()
}

/// `text` in a field with all of it chosen, so that typing replaces it.
pub fn to_be_replaced(text: impl Into<String>) -> TextEdit {
    let mut edit = TextEdit::new(text);
    (edit.anchor, edit.focus) = (0, edit.text.len());
    edit
}

/// A field with one line of text.
pub struct TextField<'a> {
    look: &'a Look,
    key: String,
    edit: &'a TextEdit,
    label: String,
    hint: String,
    icon: Option<&'static Icon>,
    end: Vec<El>,
    wrong: bool,
    mono: bool,
    bare: bool,
    follows: String,
    spans: Vec<Span>,
    first: bool,
    large: bool,
    narrow: bool,
    on_window: bool,
    in_row: bool,
}

impl<'a> TextField<'a> {
    /// A field for `edit`. `label` says to screen readers what belongs in it, and as long as
    /// nothing is in it to everyone.
    pub fn new(
        look: &'a Look,
        key: impl Into<String>,
        edit: &'a TextEdit,
        label: impl Into<String>,
    ) -> Self {
        let label = label.into();
        Self {
            look,
            key: key.into(),
            edit,
            hint: label.clone(),
            label,
            icon: None,
            end: Vec::new(),
            wrong: false,
            mono: false,
            bare: false,
            follows: String::new(),
            spans: Vec::new(),
            first: false,
            large: false,
            narrow: false,
            on_window: false,
            in_row: false,
        }
    }

    /// What stands in it while it is empty, instead of its label.
    #[must_use]
    pub fn hint(mut self, words: impl Into<String>) -> Self {
        self.hint = words.into();
        self
    }

    /// A sign before the text.
    #[must_use]
    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// What stands behind the text: a button, a number, the end of a name.
    #[must_use]
    pub fn end(mut self, end: impl IntoIterator<Item = El>) -> Self {
        self.end.extend(end);
        self
    }

    /// What is typed cannot be taken. Say why near it.
    #[must_use]
    pub fn wrong(mut self, wrong: bool) -> Self {
        self.wrong = wrong;
        self
    }

    /// In the font of code.
    #[must_use]
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    /// Without a ground of its own, for one that is all there is in its place.
    #[must_use]
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// It has the keyboard as soon as the dialog it is in opens.
    #[must_use]
    pub fn first(mut self) -> Self {
        self.first = true;
        self
    }

    /// In larger type, for one that a whole sheet is about.
    #[must_use]
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    /// It stands in the sidebar, where the window can let through what is behind it.
    #[must_use]
    pub fn on_window(mut self) -> Self {
        self.on_window = true;
        self
    }

    /// Little room is left beside the text, so that what comes after it is only signs.
    #[must_use]
    pub fn narrow(mut self, narrow: bool) -> Self {
        self.narrow = narrow;
        self
    }

    /// It takes the place of a name in a row of a list. In the style of macOS it lies close around
    /// the text then, which stays where the name was, as in Finder.
    #[must_use]
    pub fn in_row(mut self, in_row: bool) -> Self {
        self.in_row = in_row;
        self
    }

    /// What it types for: the key of the row of a list below it that Return would choose, for
    /// screen readers to read out while the keyboard stays in the field.
    #[must_use]
    pub fn follows(mut self, key: impl Into<String>) -> Self {
        self.follows = key.into();
        self
    }

    /// Colours of stretches of what is typed.
    #[must_use]
    pub fn spans(mut self, spans: Vec<Span>) -> Self {
        self.spans = spans;
        self
    }

    /// The element. `edit` finds its text in the state, `changed` runs after every change and
    /// `done` after Return.
    pub fn el<S: 'static>(
        self,
        edit: impl for<'e> Fn(&'e mut S) -> &'e mut TextEdit + 'static,
        changed: impl Fn(&mut S, &mut Tx) + 'static,
        done: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> El {
        let look = self.look;
        let c = &look.colors;
        let font = match (self.mono, self.large) {
            (true, _) => style::CODE,
            (false, true) if look.is_mac() => mac::SEARCH,
            (false, true) => style::TYPED,
            (false, false) => style::TEXT,
        };
        let searches = self.large && look.is_mac();
        let is_close = self.in_row && look.is_mac();
        let (line, high) = match (searches, is_close) {
            (true, _) => (mac::SEARCH.line_height, mac::SEARCH.line_height),
            (_, true) => (IN_ROW, IN_ROW),
            _ => (LINE, look.high()),
        };
        let (edit, changed) = (Rc::new(edit), Rc::new(changed));
        let unseen = {
            let (edit, changed) = (Rc::clone(&edit), Rc::clone(&changed));
            self.unseen_out(move |state: &mut S, tx: &mut Tx| {
                let edit = edit(state);
                *edit = TextEdit::new(edit.text.replace(unseen, ""));
                changed(state, tx);
            })
        };
        let input = rune::text_input(self.edit, font.lh(line))
            .single_line()
            .key(self.key.clone())
            .label(self.label)
            .invalid(self.wrong)
            .active_descendant(self.follows)
            .on_edit(move |state: &mut S| edit(state))
            .on_input_change(move |state: &mut S, tx: &mut Tx| changed(state, tx))
            .on_submit(done);
        let input = typed(look, input, self.hint).selection_color(c.marked);
        let input = if is_close { input.py(0.0) } else { input };
        let input = if self.first { input.autofocus() } else { input };
        let input = if self.spans.is_empty() {
            input
        } else {
            input.spans(self.spans)
        };
        let (size, gap) = match (searches, self.large) {
            (true, _) => (26.0, 17.0),
            (_, true) => (18.0, 12.0),
            _ => (15.0, 7.0),
        };
        let sign = self.icon.map(|icon| rune::icon(icon, size).color(c.quiet));
        let field = rune::row()
            .key(format!("{}/field", self.key))
            .h(high)
            .min_w(0.0)
            .gap(gap)
            .items_center()
            .children(sign)
            .child(input)
            .children(unseen)
            .children(self.end);
        if self.bare {
            field
        } else {
            let ground = if self.on_window {
                look.field_on_window()
            } else {
                look.field_ground()
            };
            let [before, after] = if is_close {
                [BESIDE_NAME; 2]
            } else {
                [look.beside_text(), 5.0]
            };
            let field = look.typing(field.pl(before).pr(after), &self.key, self.wrong, ground);
            if is_close {
                field.radius(0.0).ml(-BESIDE_NAME)
            } else if self.on_window && look.is_mac() {
                // In the sidebar it is larger and round at its ends, and its ground says that it is
                // one.
                field.h(mac::BIG).radius(look.within(mac::BIG / 2.0, 0.0))
            } else {
                field
            }
        }
    }

    /// The button that takes out what is not seen in the text, while something is: nobody would
    /// find it, and a name can read as another one by it.
    fn unseen_out<S: 'static>(&self, out: impl Fn(&mut S, &mut Tx) + 'static) -> Option<El> {
        let there: BTreeSet<char> = self.edit.text.chars().filter(|it| unseen(*it)).collect();
        if there.is_empty() {
            return None;
        }
        let named = there.iter().map(|it| format!("U+{:04X}", u32::from(*it)));
        let named = named.collect::<Vec<_>>().join(", ");
        let (look, warn) = (self.look, self.look.colors.warn);
        let key = self.key.clone();
        let label = format!("Take out {named}");
        let help = format!("{label}: it is not seen, and can have the text read otherwise");
        let button = rune::row()
            .key(format!("{key}/unseen"))
            .h(20.0)
            .px(5.0)
            .gap(4.0)
            .items_center()
            .radius(look.corner(style::TINY))
            .role("button")
            .child(rune::icon(&icons::ERASER, 12.0).color(warn))
            .children((!self.narrow).then(|| line(named, style::SMALL, warn)));
        let ground = look.colors.field.mix(warn, 0.16);
        let button = look.answers(look.helped(button, help).label(label), Some(ground));
        Some(button.on_press(move |state: &mut S, tx: &mut Tx| {
            out(state, tx);
            tx.focus(key.clone(), false);
        }))
    }
}

/// A field for text of several lines, `high` points high at least and `most` at most.
pub fn text_area<S: 'static>(
    look: &Look,
    key: &str,
    text: &TextEdit,
    label: &str,
    [high, most]: [f32; 2],
    edit: impl for<'e> Fn(&'e mut S) -> &'e mut TextEdit + 'static,
    changed: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let input = rune::text_input(text, style::TEXT.lh(LINE))
        .key(key.to_owned())
        .label(label)
        .return_inserts_newline(true)
        .min_h(high)
        .max_h(most)
        .on_edit(edit)
        .on_input_change(changed);
    let input = typed(look, input, label).selection_color(look.colors.marked);
    let field = rune::row()
        .key(format!("{key}/field"))
        .min_w(0.0)
        .child(input);
    framed(look, field, key, false)
}

/// A field for a password. What is typed shows as dots and is wiped from memory afterwards. It is
/// read out as `label`, says `hint` while it is empty, and is marked while it is `wrong`.
pub fn secret_field<S: 'static>(
    look: &Look,
    key: &str,
    secret: &SecretInput,
    [label, hint]: [&str; 2],
    wrong: bool,
    edit: impl for<'e> Fn(&'e mut S) -> &'e mut SecretInput + 'static,
    done: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let input = rune::secret_input(secret, style::TEXT.lh(LINE))
        .key(key.to_owned())
        .label(label)
        .on_secret_edit(edit)
        .on_submit(done);
    let field = rune::row()
        .key(format!("{key}/field"))
        .h(look.high())
        .min_w(0.0)
        .items_center()
        .child(typed(look, input, hint));
    framed(look, field, key, wrong)
}

impl Look {
    /// The room before the text in a field.
    fn beside_text(&self) -> f32 {
        if self.is_mac() { 6.0 } else { 9.0 }
    }
}

/// `input` as every field has it: `hint` while it is empty, and all the room there is.
fn typed(look: &Look, input: El, hint: impl Into<String>) -> El {
    let c = &look.colors;
    input
        .placeholder(hint, c.quiet)
        .color(c.ink)
        .caret_color(c.accent)
        .no_focus_ring()
        // All of the field can be pressed, not only the line in it.
        .py((look.high() - LINE) / 2.0)
        .min_w(0.0)
        .grow(1.0)
}

/// `field` around the element `input`, which is typed in.
fn framed(look: &Look, field: El, input: &str, wrong: bool) -> El {
    look.typing(
        field.pl(look.beside_text()).pr(5.0),
        input,
        wrong,
        look.field_ground(),
    )
}
