//! The window that asks which file another program may open or save: the ordinary one, with a
//! bar along the foot for the name, the program's own filter and questions, and the answer.

mod bar;

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::names::shown;
use maia_base::say;
use maia_desktop::mime::{Shape, Types};
use maia_desktop::picker::{Item, Picker, Shown, Step, last_folder, remember_folder};
use maia_desktop::portal::{Answer, Mode, Pick, Rule};
use maia_ui::{Button, Dialog as Sheet, Kind};
use rune::{Cx, El, TextEdit, Tx};

use crate::app::App;
use crate::ask::warns;
use crate::dialog::Dialog;
use crate::engines::Surroundings;
use crate::finder::How;
use crate::inside;
use crate::panels::Id;
use crate::tab::{Moment, Tab};

#[cfg(test)]
pub use bar::name;
pub use bar::{HIGH, NAME, bar};

/// What is asked is a few hundred bytes, and this at most.
const LONGEST: u64 = 1 << 20;
/// Items chosen that are looked at one by one to say what they are. More are counted.
const LOOKED_AT: usize = 500;
/// The size of the window.
const SIZE: (f32, f32) = (980.0, 640.0);

/// A question for a file, while it is open.
pub struct Picking {
    picker: Picker,
    /// What is typed as the name to save under.
    name: TextEdit,
    /// Whether the field for that gets the keyboard with the next frame.
    to_name: bool,
    /// The answer and the folder it was given in, once there is one.
    answer: Option<(Answer, Option<PathBuf>)>,
    /// Where the answer goes, and what remembers the folder for the next time.
    pub to: Option<(File, PathBuf)>,
}

/// `maia --pick`: what is asked comes in, a window asks it, and the answer goes out.
pub fn ask(around: Surroundings) -> Result<(), String> {
    let mut asked = Vec::new();
    let _ = std::io::stdin().take(LONGEST).read_to_end(&mut asked);
    let out = maia_base::output::take().map_err(|error| say::error(&error))?;
    let memory = around.data.join("picker-folder");
    let pick = Pick::decode(&asked);
    let parent = rune::TransientParent::parse_foreign(&pick.parent);
    let mut app = App::to_pick(around, pick, last_folder(&memory));
    let mut title = String::new();
    if let Some(picking) = &mut app.picking {
        picking.picker.title().clone_into(&mut title);
        picking.to = Some((out, memory));
    }
    let spec = rune::AppSpec {
        title: title.into(),
        size: SIZE,
        ..crate::spec(App::begin)
    };
    let mut window = crate::dressed(rune::App::new(spec).with_state(app));
    // One of its own, so that a desktop can be told to let it float.
    window = window.app_id(format!("{}.Picker", crate::ID));
    if let Some(parent) = parent {
        window = window.transient_for(parent);
    }
    window.args([]).try_run()
}

/// The item `id` of `tab`.
fn item(tab: &Tab, id: u32) -> Option<Item> {
    Some(Item {
        path: tab.path_of(id)?,
        folder: tab.item(id)?.is_folder(),
    })
}

/// What of a tab matters to the question.
struct Chosen {
    folder: Option<PathBuf>,
    in_archive: bool,
    has_below: bool,
    selected: Vec<Item>,
    cursor: Option<Item>,
}

impl Chosen {
    fn of(tab: &Tab) -> Self {
        let item = |id: u32| item(tab, id);
        let chosen = if tab.choice.marks.is_empty() {
            Vec::new()
        } else {
            tab.meant()
        };
        let real = tab.is_real() && tab.smart.is_none() && tab.trouble.is_none();
        Self {
            folder: real.then(|| tab.path.clone()),
            in_archive: tab.archive.is_some(),
            has_below: tab.flat || !tab.open.is_empty(),
            selected: chosen.into_iter().filter_map(item).collect(),
            cursor: tab.choice.cursor.and_then(item),
        }
    }

    fn shown(&self) -> Shown<'_> {
        Shown {
            folder: self.folder.as_deref(),
            in_archive: self.in_archive,
            has_below: self.has_below,
            selected: &self.selected,
            cursor: self.cursor.as_ref(),
        }
    }
}

impl Picking {
    /// The window goes: what was asked is answered. One that crashes answers nothing, which says
    /// as much.
    pub fn tell(&mut self) {
        let Some((mut out, memory)) = self.to.take() else {
            return;
        };
        let (answer, folder) = match self.answer.take() {
            Some(answered) => answered,
            None => (Picker::cancelled(), None),
        };
        // The program that asked may be gone.
        let _ = out.write_all(&answer.encode()).and_then(|()| out.flush());
        drop(out);
        if let Some(folder) = folder {
            remember_folder(&memory, &folder);
        }
    }

    /// What was answered.
    #[cfg(test)]
    pub fn answer(&self) -> Option<&(Answer, Option<PathBuf>)> {
        self.answer.as_ref()
    }

    /// What would be answered now, in words, and whether there is anything to answer.
    fn summary(&self, tab: &Tab) -> (String, bool) {
        let marks = &tab.choice.marks;
        match self.picker.pick().mode {
            Mode::Save => (String::new(), !self.name.text.trim().is_empty()),
            Mode::SaveFiles => {
                const NAMED: usize = 12;
                let files = &self.picker.pick().files;
                let names: Vec<_> = files.iter().take(NAMED).map(shown).collect();
                let more = files.len().saturating_sub(NAMED);
                let more = (more > 0).then(|| format!(" and {more} more"));
                (names.join(", ") + &more.unwrap_or_default(), true)
            }
            Mode::Open if marks.len() > LOOKED_AT => {
                (say::count(marks.len(), "item", "items"), true)
            }
            Mode::Open => self.picker.summary(&Chosen::of(tab).shown()),
        }
    }

    /// Lets `work` have the question with the name as it is typed, and types what becomes of that.
    fn with_name<T>(&mut self, work: impl FnOnce(&mut Picker) -> T) -> T {
        self.picker.name.clone_from(&self.name.text);
        let done = work(&mut self.picker);
        if self.picker.name != self.name.text {
            self.write_name();
        }
        done
    }

    /// The name in the field with the part before its ending chosen, so that typing keeps that.
    fn write_name(&mut self) {
        let mut edit = TextEdit::new(&self.picker.name);
        let stem = match edit.text.rfind('.') {
            Some(dot) if dot > 0 => dot,
            _ => edit.text.len(),
        };
        (edit.anchor, edit.focus) = (0, stem);
        self.name = edit;
    }
}

impl App {
    /// A window that asks `pick`. It begins where the last one ended, in `last`, unless the
    /// program says where.
    pub fn to_pick(around: Surroundings, pick: Pick, last: Option<PathBuf>) -> Self {
        let rules = pick.filters.iter().flat_map(|filter| &filter.rules);
        // Reading the types of files takes a moment that most questions can do without.
        let types = if rules.into_iter().any(|rule| matches!(rule, Rule::Type(_))) {
            Types::load(&around.folders)
        } else {
            Types::default()
        };
        let home = around.folders.home.clone();
        let picker = Picker::new(pick, Arc::new(types), &home);
        let mut app = Self::open(around, &[picker.start(last)]);
        app.begin_to_pick(picker);
        app
    }

    fn begin_to_pick(&mut self, picker: Picker) {
        let saving = picker.pick().mode == Mode::Save;
        let mut picking = Picking {
            picker,
            name: TextEdit::default(),
            to_name: saving,
            answer: None,
            to: None,
        };
        picking.write_name();
        self.picking = Some(picking);
        self.filter_picked();
    }

    /// Asks `pick` in this window, for pictures.
    #[cfg(any(test, feature = "pictures"))]
    pub fn picks(&mut self, pick: Pick) {
        let home = self.engines.around.folders.home.clone();
        let picker = Picker::new(pick, Arc::default(), &home);
        self.begin_to_pick(picker);
    }

    /// Lists show what the program's filter lets through.
    fn filter_picked(&mut self) {
        let accept = self.picking.as_ref().and_then(|it| it.picker.accept());
        self.rules.pick = accept.cloned().map(|accept| {
            let fits = move |item: &maia_fs::listing::Item<'_>| {
                let shape = match (item.is_folder(), item.is_program()) {
                    (true, _) => Shape::Folder,
                    (_, true) => Shape::Executable,
                    _ => Shape::File,
                };
                accept.fits(&item.text(), shape)
            };
            Arc::new(fits) as maia_fs::view::Pick
        });
        self.rules_changed();
    }

    /// The button that answers.
    pub fn pick_go(&mut self, tx: &mut Tx) {
        let chosen = Chosen::of(self.tab());
        self.pick_with(&chosen, tx, |picker, shown| Some(picker.go(shown)));
    }

    /// Enter in the list. False when it does what it does in any window.
    pub fn pick_enter(&mut self, tx: &mut Tx) -> bool {
        let tab = self.tab();
        let mut chosen = Chosen::of(tab);
        // The keyboard is at the first item before anything is chosen.
        chosen.cursor = tab.at().and_then(|id| item(tab, id));
        self.pick_with(&chosen, tx, Picker::enter)
    }

    /// The item `id` was opened in `panel`, with the pointer or as what its filter found first.
    /// False as before.
    pub fn pick_open(&mut self, panel: Id, id: u32, tx: &mut Tx) -> bool {
        let Some(tab) = self.tab_of(panel) else {
            return false;
        };
        let Some(item) = item(tab, id) else {
            return false;
        };
        let chosen = Chosen::of(tab);
        if let Some(picking) = &self.picking {
            let saves = picking.picker.pick().mode == Mode::Save;
            // The button answers from the panel in front, and for what is chosen there: who does
            // not want this file written over now may press it next.
            self.panels.focus(panel);
            if saves
                && !item.folder
                && let Some(tab) = self.tab_of_mut(panel)
            {
                tab.choice.only(id);
            }
        }
        self.pick_with(&chosen, tx, |picker, shown| picker.activate(&item, shown))
    }

    /// Opens the file at `path`, which was found beside the list of `panel`, or answers with it when
    /// that is what the window is there for. Where a file is no answer that panel shows its folder.
    pub fn open_or_pick(&mut self, panel: Id, path: PathBuf, tx: &mut Tx) {
        let Some(picking) = &self.picking else {
            return self.open_files(vec![path]);
        };
        // As above.
        self.panels.focus(panel);
        if picking.picker.pick().mode == Mode::Save {
            // Whoever does not want it written over goes on from where it is.
            self.show_found_in(panel, path.clone(), false, How::Here);
        }
        let item = Item {
            path: path.clone(),
            folder: false,
        };
        let chosen = Chosen {
            folder: path.parent().map(Path::to_path_buf),
            in_archive: inside::is_packed(&path),
            // It may be far from what that panel shows.
            has_below: true,
            selected: Vec::new(),
            cursor: None,
        };
        let mut is_answer = true;
        self.pick_with(&chosen, tx, |picker, shown| {
            let step = picker.activate(&item, shown);
            is_answer = step != Some(Step::Stay);
            step
        });
        if !is_answer {
            self.show_found_in(panel, path, false, How::Here);
        }
    }

    fn pick_with(
        &mut self,
        chosen: &Chosen,
        tx: &mut Tx,
        step: impl FnOnce(&mut Picker, &Shown<'_>) -> Option<Step>,
    ) -> bool {
        let Some(picking) = &mut self.picking else {
            return false;
        };
        let step = picking.with_name(|picker| step(picker, &chosen.shown()));
        let Some(step) = step else { return false };
        self.pick_step(step, tx);
        true
    }

    fn pick_step(&mut self, step: Step, tx: &mut Tx) {
        let Some(picking) = &mut self.picking else {
            return;
        };
        match step {
            Step::Close(answer, folder) => {
                // Twice only when two presses came before the window went: the first holds.
                picking.answer.get_or_insert((answer, folder));
                tx.close_window();
            }
            Step::Enter(folder) => {
                if picking.picker.entered() {
                    picking.write_name();
                    picking.to_name = true;
                }
                let id = self.panels.active();
                self.go(id, Moment::new(folder));
            }
            Step::AskReplace {
                message,
                answer,
                folder,
            } => self.show(Replace {
                message,
                answer: Some((answer, folder)),
            }),
            Step::Say(why) => self.notices.complain(why),
            Step::AskName => picking.to_name = true,
            Step::Stay => {}
        }
        self.poll_picker(tx);
    }

    /// A key in the window that asks: what is typed as the name needs Escape to close it.
    pub(crate) fn picker_key(&mut self, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
        let in_name = self.picking.is_some()
            && event.key == rune::Key::Escape
            && tx.focused().is_some_and(|key| key.ends_with(NAME));
        if in_name {
            self.pick_nothing(tx);
        }
        in_name
    }

    /// Closes the window without an answer.
    pub fn pick_nothing(&mut self, tx: &mut Tx) {
        self.pick_step(Step::Close(Picker::cancelled(), None), tx);
    }

    /// Something else is chosen in the list: the name of a file is the one to save under.
    pub fn pick_follows(&mut self) {
        let saves = |it: &Picking| it.picker.pick().mode == Mode::Save;
        if !self.picking.as_ref().is_some_and(saves) {
            return;
        }
        let tab = self.tab();
        let alone = (tab.choice.marks.len() == 1).then(|| tab.choice.marks.iter().next());
        let alone = alone.flatten().and_then(|id| item(tab, id));
        if let Some(picking) = &mut self.picking {
            picking.with_name(|picker| picker.select(alone.as_ref()));
        }
    }

    pub(crate) fn poll_picker(&mut self, tx: &mut Tx) {
        let Some(picking) = &mut self.picking else {
            return;
        };
        if std::mem::take(&mut picking.to_name) {
            tx.focus_when_shown(NAME, false);
        }
    }

    /// Uses another of the program's filters.
    fn pick_filter(&mut self, filter: usize) {
        if let Some(picking) = &mut self.picking {
            picking.picker.set_filter(filter);
            self.filter_picked();
        }
    }
}

/// Asks before a file is written over.
struct Replace {
    message: String,
    answer: Option<(Answer, PathBuf)>,
}

impl Dialog for Replace {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let sheet = Sheet::new(look, "replace", self.message.clone())
            .about("Replacing overwrites what is in it.")
            .width(420.0)
            .alert()
            .stamp(crate::welcome::stamp(app, cx));
        let no = Button::new(look, "replace/no", "Cancel")
            .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
            .el();
        let yes = Button::new(look, "replace/yes", "Replace")
            .kind(Kind::Danger)
            .on_press(|app: &mut App, tx: &mut Tx| {
                let answer = app.dialog_as::<Self>().and_then(|it| it.answer.take());
                app.close_dialog();
                if let Some((answer, folder)) = answer {
                    app.pick_step(Step::Close(answer, Some(folder)), tx);
                }
            })
            .el();
        warns(look, sheet, no, [yes]).el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }
}
