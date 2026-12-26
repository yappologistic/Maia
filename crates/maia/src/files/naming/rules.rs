//! The rules that names are made by, and the names they make.

use maia_ops::rename::{Case, TAG_WORDS};
use maia_ui::{IconButton, Look, Segments, Select, TextField, icons, line, style, words};
use rune::{El, Span, TextEdit, Tx};

use super::{Naming, Typed};
use crate::app::App;
use crate::dialog::{News, edit_in};

/// The key of the field with the pattern.
pub const NAME: &str = "naming/name";
/// The width of what the fields are called.
const SIDE: f32 = 72.0;

const CASES: [Option<Case>; 5] = [
    None,
    Some(Case::Lower),
    Some(Case::Upper),
    Some(Case::Title),
    Some(Case::Sentence),
];

impl Naming {
    /// The fields above the names.
    pub(super) fn rules_view(&self, app: &App, roomy: bool) -> El {
        let look = &app.look;
        let typed = &self.typed;
        let c = &look.colors;
        let name = field(look, NAME, &typed.name, "New name", "As it is", |it| {
            &mut it.name
        });
        let start = field(
            look,
            "naming/start",
            &typed.start,
            "First number",
            "1",
            |it| &mut it.start,
        );
        let [artist, title, track, album] = TAG_WORDS.map(|(word, _)| word);
        let help = format!(
            "# is a number, ### one with three digits, {{name}} the old name. Music files also have \
             {artist}, {title}, {track} and {album}. Endings such as .jpg stay."
        );
        let help = words(help, style::META, c.quiet).pl(SIDE + 8.0);
        rune::col()
            .w_full()
            .gap(8.0)
            .child(row(vec![
                label(look, "New name"),
                grow(name),
                small(look, "from"),
                rune::col().w(56.0).child(start),
            ]))
            .child(help)
            .children(self.replacing(look, roomy))
            .child(row(vec![label(look, "Letters"), self.letters(look, roomy)]))
    }

    /// What is looked for in the names, and what comes in its place.
    fn replacing(&self, look: &Look, roomy: bool) -> Vec<El> {
        let typed = &self.typed;
        let find = field(look, "naming/find", &typed.find, "Find", "", |it| {
            &mut it.find
        });
        let with = field(
            look,
            "naming/with",
            &typed.replace,
            "Replace with",
            "",
            |it| &mut it.replace,
        );
        let exact = IconButton::new(look, "naming/exact", &icons::CASE_SENSITIVE, "Match Case")
            .on(typed.rules.match_case)
            .on_press(|app: &mut App, _: &mut Tx| {
                change(app, |it| it.rules.match_case = !it.rules.match_case);
            })
            .el();
        let expression = IconButton::new(look, "naming/regex", &icons::REGEX, "Regular Expression")
            .on(typed.rules.expression)
            .on_press(|app: &mut App, _: &mut Tx| {
                change(app, |it| it.rules.expression = !it.rules.expression);
            })
            .el();
        if roomy {
            let with = [small(look, "replace with"), grow(with), exact, expression];
            let mut one = vec![label(look, "Find"), grow(find)];
            one.extend(with);
            vec![row(one)]
        } else {
            vec![
                row(vec![label(look, "Find"), grow(find), exact, expression]),
                row(vec![label(look, "Replace"), grow(with)]),
            ]
        }
    }

    fn letters(&self, look: &Look, roomy: bool) -> El {
        let typed = &self.typed;
        let case = CASES.iter().position(|case| *case == typed.rules.case);
        let set = |app: &mut App, at: usize| {
            change(app, |it| it.rules.case = CASES.get(at).copied().flatten());
        };
        let names = ["As They Are", "lower", "UPPER", "Title", "Sentence"];
        let at = case.unwrap_or(0);
        if roomy {
            Segments::new(look, "naming/case", "Letters", names, at)
                .el(move |app: &mut App, at, _: &mut Tx| set(app, at))
        } else {
            Select::new(look, "naming/case", "Letters", names, Some(at))
                .open(self.cases)
                .width(150.0)
                .el(
                    |app: &mut App, open| {
                        app.in_dialog(|it: &mut Self, _| {
                            it.cases = open;
                            News::Some
                        });
                    },
                    move |app: &mut App, at, _| set(app, at),
                )
        }
    }

    /// A name that the rules made. What tells it from the others is in the accent.
    pub(super) fn made(&self, look: &Look, at: usize) -> El {
        let c = &look.colors;
        let Some(row) = self.batch.rows().get(at) else {
            return rune::el();
        };
        let name = row.name.to_string_lossy().into_owned();
        if row.problem.is_some() {
            return line(name, style::TEXT, c.danger).truncate().shrink();
        }
        if !row.changes() {
            return line(name, style::TEXT, c.quiet).truncate().shrink();
        }
        let lit = self.batch.alike().and_then(|(start, end)| {
            let count = name.chars().count();
            let byte = |at: usize| name.char_indices().nth(at).map_or(name.len(), |it| it.0);
            let (from, to) = (byte(start), byte(count.saturating_sub(end)));
            (from < to).then(|| Span::new(from, to).color(c.accent_text))
        });
        let spans: Vec<Span> = lit.into_iter().collect();
        rune::rich(name, spans)
            .font(style::TEXT)
            .color(c.ink)
            .truncate()
            .shrink()
    }
}

/// A field of the rules. A change makes the names again.
fn field(
    look: &Look,
    key: &'static str,
    edit: &TextEdit,
    label: &'static str,
    hint: &'static str,
    of: fn(&mut Typed) -> &mut TextEdit,
) -> El {
    TextField::new(look, key, edit, label).hint(hint).el(
        move |app: &mut App| edit_in(app, |it: &mut Naming| of(&mut it.typed)),
        |app: &mut App, _: &mut Tx| change(app, |_| {}),
        |app: &mut App, _: &mut Tx| app.rename_all(),
    )
}

fn change(app: &mut App, with: impl FnOnce(&mut Typed)) {
    app.in_dialog(|it: &mut Naming, app| {
        with(&mut it.typed);
        it.make(app);
        News::Some
    });
}

fn grow(el: El) -> El {
    rune::col().grow(1.0).shrink().min_w(0.0).child(el)
}

fn small(look: &Look, text: &'static str) -> El {
    line(text, style::TEXT, look.colors.quiet)
}

fn label(look: &Look, text: &'static str) -> El {
    small(look, text).w(SIDE)
}

fn row(parts: Vec<El>) -> El {
    rune::row().w_full().gap(8.0).items_center().children(parts)
}
