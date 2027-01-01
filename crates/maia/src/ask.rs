//! Short questions: whether to go on, and what something is to be called.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use maia_base::can;
use maia_ui::{Button, Dialog as Sheet, Kind, Look, TextField, hint, style, to_be_replaced, words};
use rune::{Cx, El, Icon, TextEdit, Tx};

use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::files::names;
use crate::files::to_be_typed;

/// The names that are listed. The rest are counted.
const SEEN: usize = 6;

type Deed = Rc<dyn Fn(&mut App, &mut Tx)>;

/// Asks whether to go on, in one way or in several.
pub struct Ask {
    /// No other question has it. The next one would keep the keyboard where it was in this one,
    /// which can be on what is not meant.
    number: u64,
    title: String,
    about: String,
    icon: &'static Icon,
    /// What it is about, listed when there are several.
    paths: Vec<PathBuf>,
    kind: Kind,
    width: f32,
    /// A job waits for the answer.
    holds_a_job: bool,
    /// What can be done, the last one the one meant. Each closes the question first.
    answers: Vec<(String, Deed)>,
}

impl Ask {
    /// Asks `title`; `about` says what will happen.
    pub fn new(icon: &'static Icon, title: impl Into<String>, about: impl Into<String>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            title: title.into(),
            about: about.into(),
            icon,
            paths: Vec::new(),
            kind: Kind::Main,
            width: 440.0,
            holds_a_job: false,
            answers: Vec::new(),
        }
    }

    /// Names what it is about.
    pub fn about(mut self, paths: Vec<PathBuf>) -> Self {
        self.paths = paths;
        self
    }

    /// Has room for many answers.
    pub fn wide(mut self) -> Self {
        self.width = 560.0;
        self
    }

    /// Something is lost by saying yes.
    pub fn danger(mut self) -> Self {
        self.kind = Kind::Danger;
        self
    }

    /// A job did nothing yet, and waits for the answer.
    pub fn of_a_job(mut self) -> Self {
        self.holds_a_job = true;
        self
    }

    /// Adds the button `label` that does `deed`.
    pub fn answer(
        mut self,
        label: impl Into<String>,
        deed: impl Fn(&mut App, &mut Tx) + 'static,
    ) -> Self {
        self.answers.push((label.into(), Rc::new(deed)));
        self
    }
}

/// `button`, which has the keyboard first when it `is` the one that is meant. Return does what is
/// meant, but never what cannot be made good again: there it is the way out. Without one, the
/// keyboard is at the button in the corner, and Return closes a question as if it were answered.
pub fn meant(button: El, is: bool) -> El {
    if is { button.autofocus() } else { button }
}

/// `sheet` with the buttons of a question that warns: `no` is the way out and has the keyboard
/// first. Which button has it is seen from the start, however the question came up: another one
/// stands out more, and who trusts in that wonders what Return did. When there is one other answer,
/// the keys that lead to it are named, where Tab leads to buttons.
pub fn warns<'a>(
    look: &'a Look,
    sheet: Sheet<'a>,
    no: El,
    answers: impl IntoIterator<Item = El>,
) -> Sheet<'a> {
    let answers: Vec<El> = answers.into_iter().collect();
    // An alert of macOS is glass, over a picture of the night too.
    let glass = look.on_glass();
    let look = &glass;
    let keys = match answers.as_slice() {
        [one] if can::TAB_TO_BUTTONS => one.label_ref().map(|label| keys_to(look, label)),
        _ => None,
    };
    let buttons = std::iter::once(no.autofocus()).chain(answers);
    sheet.hint(keys).foot(buttons.map(El::focus_ring_always))
}

/// How the keyboard gets from the way out to the button `label` beside it, and presses it.
fn keys_to(look: &Look, label: &str) -> El {
    // In the manner of Windows that one is before the way out.
    let there: &[&str] = if look.is_windows() {
        &["Shift", "Tab"]
    } else {
        &["Tab"]
    };
    rune::row()
        .gap(6.0)
        .a11y_hidden()
        .child(hint(look, there, "then"))
        .child(hint(look, &["Enter"], label).shrink().min_w(0.0))
}

impl Dialog for Ask {
    fn holds_a_job(&self) -> bool {
        self.holds_a_job
    }

    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let warns_of_loss = self.kind == Kind::Danger;
        let last = self.answers.len().saturating_sub(1);
        let answers = self.answers.iter().enumerate().map(|(at, (label, deed))| {
            let deed = Rc::clone(deed);
            let button = Button::new(look, format!("ask/{at}"), label.clone())
                .kind(if at == last { self.kind } else { Kind::Quiet })
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    if app.is_unread(tx) {
                        return;
                    }
                    app.close_dialog();
                    deed(app, tx);
                })
                .el();
            meant(button, at == last && !warns_of_loss)
        });
        let no = Button::new(look, "ask/no", "Cancel")
            .on_press(App::give_up_dialog)
            .el();
        let listed = (self.paths.len() > 1).then(|| names(look, &self.paths, SEEN));
        let sheet = Sheet::new(look, format!("ask#{}", self.number), self.title.clone())
            .icon(self.icon)
            .about(self.about.clone())
            .width(self.width)
            .alert()
            .stamp(crate::welcome::stamp(app, cx))
            .body(listed);
        let sheet = if warns_of_loss {
            warns(look, sheet, no, answers)
        } else {
            sheet.foot(std::iter::once(no).chain(answers))
        };
        sheet.el(App::give_up_dialog)
    }
}

/// Takes the name that was typed, or says why it can't be that.
type Named = Box<dyn Fn(&mut App, &str, &mut Tx) -> Result<(), String>>;

const FIELD: &str = "name/field";
/// Letters a name may have. More is a slip of the clipboard.
const LONGEST: usize = 200;

/// Asks for a name.
pub struct Name {
    title: String,
    about: String,
    hint: String,
    yes: &'static str,
    edit: TextEdit,
    wrong: String,
    then: Option<Named>,
}

impl Name {
    /// Asks `title`, with `first` in the field, all of it chosen so that typing replaces it.
    pub fn new(
        title: impl Into<String>,
        first: &str,
        yes: &'static str,
        then: impl Fn(&mut App, &str, &mut Tx) -> Result<(), String> + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            about: String::new(),
            hint: "Name".into(),
            yes,
            edit: to_be_replaced(first),
            wrong: String::new(),
            then: Some(Box::new(then)),
        }
    }

    /// The name of a file: its extension stays when it is typed over.
    #[must_use]
    pub fn of_file(mut self) -> Self {
        self.edit = to_be_typed(std::mem::take(&mut self.edit.text), false);
        self
    }

    /// With a line under the question.
    #[must_use]
    pub fn about(mut self, words: impl Into<String>) -> Self {
        self.about = words.into();
        self
    }

    /// With what the empty field says.
    #[must_use]
    pub fn hint(mut self, words: impl Into<String>) -> Self {
        self.hint = words.into();
        self
    }

    /// Opens it, with the keyboard in the field.
    pub fn open(self, app: &mut App, tx: &mut Tx) {
        app.show_next(self);
        tx.focus_when_shown(FIELD, false);
    }

    fn done(app: &mut App, tx: &mut Tx) {
        let Some(it) = app.dialog_as::<Self>() else {
            return;
        };
        let typed: String = it.edit.text.trim().chars().take(LONGEST).collect();
        if typed.is_empty() {
            it.wrong = "Type a name".into();
            return;
        }
        let Some(then) = it.then.take() else { return };
        // What it does may open a dialog of its own, which then stays.
        app.in_dialog(|it: &mut Self, app| match then(app, &typed, tx) {
            Ok(()) => News::Close,
            Err(why) => {
                (it.wrong, it.then) = (why, Some(then));
                News::Some
            }
        });
    }
}

impl Dialog for Name {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let field = TextField::new(look, FIELD, &self.edit, self.title.clone())
            .hint(self.hint.clone())
            .wrong(!self.wrong.is_empty())
            .el(
                |app: &mut App| app.field_in(|it: &mut Self| &mut it.edit),
                |app: &mut App, _: &mut Tx| {
                    if let Some(it) = app.dialog_as::<Self>() {
                        it.wrong.clear();
                    }
                },
                Self::done,
            );
        let wrong =
            (!self.wrong.is_empty()).then(|| words(self.wrong.clone(), style::TEXT, c.danger));
        Sheet::new(look, "name", self.title.clone())
            .about(self.about.clone())
            .width(400.0)
            .body(std::iter::once(field).chain(wrong))
            .foot([
                Button::new(look, "name/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "name/yes", self.yes)
                    .kind(Kind::Main)
                    .on_press(Self::done)
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }
}
