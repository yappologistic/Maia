//! A field to type in.

use std::collections::BTreeSet;
use std::rc::Rc;

use rune::{El, Icon, SecretInput, Span, TextEdit, Tx};

use crate::icons;
use crate::look::Look;
use crate::show::line;
use crate::style;

/// Whether `letter` is not seen in a field although it is there: it does something to the text
/// around it, such as turning its direction, or it is no letter at all.
fn unseen(letter: char) -> bool {
    let turns = matches!(
        letter,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    );
    turns || letter.is_control()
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

    /// Little room is left beside the text, so that what comes after it is only signs.
    #[must_use]
    pub fn narrow(mut self, narrow: bool) -> Self {
        self.narrow = narrow;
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
            (false, true) => style::TYPED,
            (false, false) => style::TEXT,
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
        let input = rune::text_input(self.edit, font.lh(20.0))
            .single_line()
            .key(self.key.clone())
            .label(self.label)
            .invalid(self.wrong)
            .placeholder(self.hint, c.quiet)
            .color(c.ink)
            .caret_color(c.accent)
            .selection_color(c.selected)
            .active_descendant(self.follows)
            .no_focus_ring()
            // All of the field can be pressed, not only the line in it.
            .py((style::HIGH - 20.0) / 2.0)
            .min_w(0.0)
            .grow(1.0)
            .on_edit(move |state: &mut S| edit(state))
            .on_input_change(move |state: &mut S, tx: &mut Tx| changed(state, tx))
            .on_submit(done);
        let input = if self.first { input.autofocus() } else { input };
        let input = if self.spans.is_empty() {
            input
        } else {
            input.spans(self.spans)
        };
        let size = if self.large { 18.0 } else { 15.0 };
        let sign = self.icon.map(|icon| rune::icon(icon, size).color(c.quiet));
        let field = rune::row()
            .key(format!("{}/field", self.key))
            .h(style::HIGH)
            .min_w(0.0)
            .gap(if self.large { 12.0 } else { 7.0 })
            .items_center()
            .children(sign)
            .child(input)
            .children(unseen)
            .children(self.end);
        if self.bare {
            field
        } else {
            framed(look, field, self.wrong)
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
    let c = &look.colors;
    let input = rune::text_input(text, style::TEXT.lh(20.0))
        .key(key.to_owned())
        .label(label)
        .placeholder(label, c.quiet)
        .color(c.ink)
        .caret_color(c.accent)
        .selection_color(c.selected)
        .no_focus_ring()
        .return_inserts_newline(true)
        .py((style::HIGH - 20.0) / 2.0)
        .min_h(high)
        .max_h(most)
        .min_w(0.0)
        .grow(1.0)
        .on_edit(edit)
        .on_input_change(changed);
    let field = rune::row()
        .key(format!("{key}/field"))
        .min_w(0.0)
        .child(input);
    framed(look, field, false)
}

/// A field for a password. What is typed shows as dots and is wiped from memory afterwards.
pub fn secret_field<S: 'static>(
    look: &Look,
    key: &str,
    secret: &SecretInput,
    label: &str,
    edit: impl for<'e> Fn(&'e mut S) -> &'e mut SecretInput + 'static,
    done: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let c = &look.colors;
    let input = rune::secret_input(secret, style::TEXT.lh(20.0))
        .key(key.to_owned())
        .label(label)
        .placeholder(label, c.quiet)
        .color(c.ink)
        .caret_color(c.accent)
        .no_focus_ring()
        .py((style::HIGH - 20.0) / 2.0)
        .min_w(0.0)
        .grow(1.0)
        .on_secret_edit(edit)
        .on_submit(done);
    let field = rune::row()
        .key(format!("{key}/field"))
        .h(style::HIGH)
        .min_w(0.0)
        .items_center()
        .child(input);
    framed(look, field, false)
}

fn framed(look: &Look, field: El, wrong: bool) -> El {
    let c = &look.colors;
    field
        .pl(9.0)
        .pr(5.0)
        .radius(look.corner(style::CONTROL))
        .fill(c.field)
        .border(1.0, if wrong { c.danger } else { c.line })
        .focus_within_ring(2.0, -1.0, if wrong { c.danger } else { c.accent })
}
