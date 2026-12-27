//! All names typed into at once: each has its own caret, and every key goes to all of them.

use maia_base::names::shown;
use maia_ops::rename::{Case, Edit, Field, Insert};
use maia_ui::{Button, Item, Look, icons, style, words};
use rune::{ClipboardContent, El, Key, KeyEvent, Tx};

use super::{KEY, Naming};
use crate::app::App;
use crate::dialog::News;
use crate::popup::{Hook, Lines};

/// Letters before the caret that are shown of a long name.
const BEFORE: usize = 36;

const INSERTS: [(&str, Insert); 7] = [
    ("Number", Insert::Number),
    ("Today's Date", Insert::Today),
    ("Date It Was Made", Insert::Created),
    ("Date It Was Changed", Insert::Modified),
    ("Name of Its Folder", Insert::Folder),
    ("Random Letters", Insert::Unique),
    ("Name It Had", Insert::Original),
];

const CASES: [(&str, Case); 4] = [
    ("lower case", Case::Lower),
    ("UPPER CASE", Case::Upper),
    ("Title Case", Case::Title),
    ("Sentence case", Case::Sentence),
];

/// The buttons above the names.
pub fn tools(look: &Look) -> El {
    let insert = Button::new(look, "naming/insert", "Insert")
        .icon(&icons::PLUS)
        .on_press(|app: &mut App, tx: &mut Tx| {
            let mut lines = Lines::new();
            for (name, what) in INSERTS {
                lines.known(name, Item::act(name), move |app, _| {
                    change(app, |it| it.fields.insert_each(what));
                });
            }
            app.open_menu(lines, Some(Hook::Under("naming/insert".into())), tx);
        })
        .el();
    let case = Button::new(look, "naming/letters", "Letters")
        .icon(&icons::CASE_SENSITIVE)
        .on_press(|app: &mut App, tx: &mut Tx| {
            let mut lines = Lines::new();
            for (name, case) in CASES {
                lines.known(name, Item::act(name), move |app, _| {
                    change(app, |it| it.fields.change_case(case));
                });
            }
            app.open_menu(lines, Some(Hook::Under("naming/letters".into())), tx);
        })
        .el();
    let help = "What you type goes into every name. F2 selects the next part of them.";
    rune::row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(insert)
        .child(case)
        .child(
            words(help, style::META, look.colors.quiet)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
}

fn change(app: &mut App, with: impl FnOnce(&mut Naming)) {
    app.in_dialog(|it: &mut Naming, _| {
        with(it);
        it.settle();
        News::Some
    });
}

/// A name with its caret and what is selected.
pub fn typed(look: &Look, field: &Field) -> El {
    let c = &look.colors;
    let text: Vec<char> = field.text().chars().collect();
    let selection = field.selection();
    let caret = field.caret();
    // A long name is shown from a little before the caret.
    let from = if text.len() > 2 * BEFORE {
        caret.saturating_sub(BEFORE)
    } else {
        0
    };
    let part = |range: std::ops::Range<usize>| -> String {
        let range = range.start.max(from).min(range.end)..range.end;
        text.get(range).unwrap_or_default().iter().collect()
    };
    let plain = |words: String| {
        (!words.is_empty()).then(|| {
            rune::text(shown(words))
                .font(style::TEXT)
                .color(c.ink)
                .nowrap()
        })
    };
    let mark = || rune::el().w(1.5).h(16.0).fill(c.accent);
    let chosen = part(selection.clone());
    let chosen = (!chosen.is_empty()).then(|| {
        rune::row()
            .h(20.0)
            .items_center()
            .radius(3.0)
            .fill(c.accent.alpha(0.28))
            .children(plain(chosen))
    });
    let is_before = caret == selection.start;
    rune::row()
        .items_center()
        .children((from > 0).then(|| rune::text("…").font(style::TEXT).color(c.quiet)))
        .children(plain(part(from..selection.start)))
        .children(is_before.then(mark))
        .children(chosen)
        .children((!is_before).then(mark))
        .children(plain(part(selection.end..text.len())))
}

/// Whether what is typed goes into the names.
pub fn has_keys(tx: &Tx) -> bool {
    tx.focused().is_some_and(|key| key == format!("{KEY}/list"))
}

impl Naming {
    /// Does what `event` does, in every name.
    pub(super) fn typed_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> News {
        let (word, select) = (event.mods.cmd, event.mods.shift);
        let edit = match &event.key {
            Key::Text(text) if !event.mods.alt => {
                self.fields.insert(text);
                self.settle();
                return News::Some;
            }
            Key::Backspace => Edit::Backspace { word },
            Key::Delete => Edit::Delete { word },
            Key::Left => Edit::Left { word, select },
            Key::Right => Edit::Right { word, select },
            Key::Home => Edit::Home { select },
            Key::End => Edit::End { select },
            Key::Function(2) => Edit::NextPart,
            Key::Command('a') => Edit::SelectAll,
            Key::Command('c') => {
                tx.copy(self.fields.copy());
                return News::Some;
            }
            Key::Command('x') => {
                tx.copy(self.fields.cut());
                self.settle();
                return News::Some;
            }
            Key::Command('v') => {
                tx.read_clipboard(|app: &mut App, held: &ClipboardContent, _| {
                    let text = held.text().to_owned();
                    app.paste_into_names(&text);
                });
                return News::Some;
            }
            _ => return News::None,
        };
        self.fields.edit(edit);
        self.settle();
        News::Some
    }
}

impl App {
    fn paste_into_names(&mut self, text: &str) {
        let mut pasted = Ok(());
        change(self, |it| pasted = it.fields.paste(text));
        if let Err(why) = pasted {
            self.notices.say(why);
        }
    }
}
