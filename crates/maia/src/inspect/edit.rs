//! Changing a small text file in its preview.

mod drafts;
mod held;
mod leave;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;

use maia_base::names::shown;
use maia_base::words::THE_BIN;
use maia_config::Command;
use maia_ops::undo::{Change, Kind as Did, Record};
use maia_text::edit::{Before, Doubt, Edit, Unsaved, indentation};
use maia_text::language::language_for;
use maia_ui::{Button, Kind, TextField, dot, hairline, line, style};
use rune::{El, Key, KeyEvent, TextEdit, Tx};
use rune_kit::{CodeEditor, IndentStyle};

pub(super) use drafts::Draft;

use super::bar;
use super::code::Colours;
use super::kit;
use super::paper::Letters;
use super::show::{Place, Show};
use super::text::search::{self, Hunt};
use crate::app::App;
use crate::panels::Id;
use crate::popup::Lines;
use crate::tab::Tab;
use crate::writes::Written;

pub(super) use held::Held;

/// The height of the row with what comes in place of what is found.
const ROW: f32 = 40.0;
/// One narrower than this has only room for the buttons in the line below the text.
const WORDY: f32 = 240.0;

/// How a save ended: the file, whether it worked, and what went to the trash if something did.
struct Saved {
    edit: Edit,
    ended: Result<Before, Unsaved>,
    kept: Option<PathBuf>,
}

/// A save that is under way.
struct Saving {
    text: String,
    /// It was asked for once more, with what was typed since.
    again: bool,
    /// What the person was asked about it and said yes to.
    agreed: Vec<Doubt>,
    answer: Written<Saved>,
}

/// A file that is changed.
pub struct Editing {
    path: PathBuf,
    edit: Edit,
    saving: Option<Saving>,
    text: TextEdit,
    /// The text that the file has.
    known: String,
    language: Option<&'static str>,
    indent: IndentStyle,
    hunt: Option<Hunt>,
    replaces: bool,
    /// It is over as soon as it is saved.
    ends: bool,
    is_over: bool,
    /// The preview that takes its place has been asked for.
    has_left: bool,
    /// What [`Tab::acts`] said when it was opened.
    since: Option<(u64, u64)>,
}

impl Editing {
    /// Of a file that was opened with this text, when [`Tab::acts`] said
    /// `since`.
    pub fn new(edit: Edit, text: String, since: Option<(u64, u64)>) -> Self {
        let path = edit.path().to_owned();
        let indent = match indentation(&text) {
            "\t" => IndentStyle::Tabs,
            spaces => IndentStyle::Spaces(spaces.len()),
        };
        Self {
            language: language_of(&path, &text),
            path,
            edit,
            saving: None,
            text: TextEdit::new(&text),
            known: text,
            indent,
            hunt: None,
            replaces: false,
            ends: false,
            is_over: false,
            has_left: false,
            since,
        }
    }

    /// Whether something in it is not in the file, nor on its way there.
    fn is_unsaved(&self) -> bool {
        let saved = self.saving.as_ref().map_or(&self.known, |it| &it.text);
        !self.is_over && self.text.text != *saved
    }

    /// The name of the file and what it is to have, unless it has it already.
    fn draft(&self) -> Option<(&OsStr, Vec<u8>)> {
        let is_kept = !self.is_over && self.text.text != self.known;
        let name = self.path.file_name().filter(|_| is_kept)?;
        Some((name, self.edit.draft(&self.text.text)))
    }

    pub(super) fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        shown(name)
    }

    fn save(&mut self, app: &App, agreed: Vec<Doubt>) {
        if let Some(saving) = &mut self.saving {
            saving.again = true;
            return;
        }
        let mut edit = self.edit.clone();
        let text = self.text.text.clone();
        let (written, known) = (text.clone(), agreed.clone());
        let trash = app.engines.around.bin.clone();
        let doing = format!("Saving “{}”", self.name());
        let answer = app.engines.write(doing, move || {
            let mut kept = None;
            let ended = edit.save(&written, &known, |at, was| {
                trash.put_named(at, was)?;
                kept = Some(was.to_owned());
                Ok(())
            });
            Saved { edit, ended, kept }
        });
        self.saving = Some(Saving {
            text,
            again: false,
            agreed,
            answer,
        });
    }

    /// Takes in how a save ended, and has the file stay chosen in the panel `at`, whose preview it
    /// is or was. `serial` is what questions about it know it by.
    fn take_saved(&mut self, app: &mut App, at: Id, serial: u64) -> bool {
        let was_saving = self.is_saving();
        let changed = self.take_answer(app, serial);
        if was_saving
            && !self.is_saving()
            && let Some(tab) = app.tab_of_mut(at)
            && let Some(since) = self.since
        {
            tab.stays_chosen(&self.path, since);
        }
        changed
    }

    fn take_answer(&mut self, app: &mut App, serial: u64) -> bool {
        let Some(saving) = self.saving.take() else {
            return false;
        };
        let name = self.name();
        let ended = match saving.answer.try_recv() {
            Err(TryRecvError::Empty) => {
                self.saving = Some(saving);
                return false;
            }
            Err(TryRecvError::Disconnected) => Err("Something went wrong in Maia".to_owned()),
            Ok(saved) => {
                self.edit = saved.edit;
                match saved.ended {
                    Ok(before) => Ok((before, saved.kept)),
                    Err(Unsaved::Ask(doubt)) => {
                        app.ask_to_save(serial, &name, doubt, saving.agreed);
                        return self.goes_on(app);
                    }
                    Err(why) => Err(why.to_string()),
                }
            }
        };
        match ended {
            Ok((before, kept)) => {
                self.known = saving.text;
                app.notices.say(if before == Before::Gone {
                    format!("Saved {name}. The old one was not kept, as {THE_BIN} takes nothing from its disk")
                } else {
                    format!("Saved {name}")
                });
                if let Some(was) = kept {
                    app.changed(Record::New(Change {
                        label: format!("Edit {name}"),
                        kind: Did::Replaced(vec![was]),
                        left: Vec::new(),
                    }));
                }
                // What was typed since is not in the file.
                if saving.again && self.is_unsaved() {
                    self.save(app, Vec::new());
                } else {
                    self.is_over |= self.ends && !self.is_unsaved();
                }
                true
            }
            Err(why) => {
                app.notices.complain(format!("Couldn't save {name}: {why}"));
                self.goes_on(app)
            }
        }
    }

    /// It was not saved, so neither it nor the window ends.
    fn goes_on(&mut self, app: &mut App) -> bool {
        self.ends = false;
        app.stay();
        true
    }

    fn find(&mut self, app: &mut App, id: Id, replaces: bool) {
        self.replaces |= replaces;
        let selected = self.text.selected();
        if !selected.is_empty() && !selected.contains('\n') {
            app.inspect.typed_mut(id).find.text = selected.to_owned();
        }
        self.look_again(app, id);
        search::take_keyboard(app, id);
    }

    /// Looks for what is typed in the field, in the text as it is now.
    pub fn look_again(&mut self, app: &App, id: Id) {
        let query = &app.inspect.typed(id).find.text;
        self.hunt = Some(Hunt::in_text(&self.text.text, query));
    }

    fn step(&mut self, app: &mut App, id: Id, forward: bool) {
        if let Some(hunt) = &mut self.hunt {
            hunt.step(forward);
        }
        self.show_hit(app, id);
    }

    /// Selects the match that was gone to and brings it into sight.
    pub fn show_hit(&mut self, app: &mut App, id: Id) {
        let hit = self.hunt.as_ref().and_then(Hunt::finder);
        let Some(hit) = hit.and_then(maia_text::find::Finder::current) else {
            return;
        };
        (self.text.anchor, self.text.focus) = (hit.start, hit.end);
        let place = app.inspect.typed(id).layout.position_for_byte(hit.start);
        if let Some([_, y]) = place {
            let key = app.key_in_show(id, "edit/scroll");
            let y = (y - 80.0).max(0.0);
            app.inspect
                .then(move |tx| tx.scroll_to_instant(key, 0.0, y));
        }
    }

    fn replace(&mut self, app: &mut App, id: Id, all: bool) {
        let with = app.inspect.typed(id).replace.text.clone();
        let Some(Hunt::Whole(finder, _)) = &mut self.hunt else {
            return;
        };
        let mut text = self.text.text.clone();
        let count = if all {
            finder.replace_all(&mut text, &with)
        } else {
            usize::from(finder.replace(&mut text, &with).is_some())
        };
        if count == 0 {
            return;
        }
        let from = finder.current().map(|hit| hit.start);
        self.text.replace_text_recorded(text);
        let query = app.inspect.typed(id).find.text.clone();
        let mut hunt = Hunt::in_text(&self.text.text, &query);
        if let Some(from) = from {
            hunt.go_on_from(from);
        }
        self.hunt = Some(hunt);
        if all {
            let count = maia_base::say::number(count as u64);
            app.notices.say(format!("Replaced {count}"));
        }
        self.show_hit(app, id);
    }

    fn replace_row(&self, app: &App, at: Place) -> El {
        let look = &app.look;
        let id = at.panel;
        let has_any = self.hunt.as_ref().is_some_and(|hunt| hunt.told().1);
        let button = |name: &str, label: &str, all: bool| {
            Button::new(look, at.key(name), label)
                .off(!has_any)
                .on_press(move |app: &mut App, _: &mut Tx| {
                    app.with_editing(id, |editing, app| editing.replace(app, id, all));
                })
                .el()
        };
        let typed = &app.inspect.typed(id).replace;
        let field = TextField::new(look, replace_key(id), typed, "Replace with").el(
            move |app: &mut App| &mut app.inspect.typed_mut(id).replace,
            |_, _| {},
            move |app: &mut App, _: &mut Tx| {
                app.with_editing(id, |editing, app| editing.replace(app, id, false));
            },
        );
        let line = || rune::row().w(at.size[0]).h(ROW).px(8.0).pb(8.0).gap(6.0);
        let buttons = [
            button("replace", "Replace", false),
            button("replace-all", "All", true),
        ];
        if search::is_narrow(at) {
            let below = line().items_center().justify_end().children(buttons);
            return rune::col()
                .child(line().items_center().child(field.grow(1.0).shrink()))
                .child(below);
        }
        line()
            .items_center()
            .child(field.grow(1.0).shrink())
            .children(buttons)
    }

    fn editor(&self, app: &App, at: Place) -> El {
        let look = &app.look;
        let c = &look.colors;
        let id = at.panel;
        let letters = Letters::of(app);
        let kit = kit::kit(look, &letters);
        let (language, code) = (self.language, c.code);
        let hits = self.hunt.as_ref().and_then(Hunt::finder);
        // The line of the cursor is lighter, and words of the dark macOS style are weaker than white.
        let strongest = if look.is_mac() { 0.42 } else { 0.5 };
        let hits = hits.map(|finder| {
            let hits = finder.within(0..self.text.text.len());
            // As many as are ever tinted at once in a preview.
            let hits = hits.take(2000).map(|(bytes, is_current)| {
                let strength = if is_current { strongest } else { 0.24 };
                rune::TextHighlight::new(bytes, c.warn.alpha(strength))
            });
            hits.collect::<Vec<_>>()
        });
        CodeEditor::new(&self.text)
            .key(at.key("edit"))
            .label(format!("Text of {}", self.name()))
            .highlight_spans(move |text| {
                let colours = Colours::read(text, language);
                let parts = colours.within(0..text.len(), &code);
                parts
                    .map(|(bytes, color)| rune::Span::new(bytes.start, bytes.end).color(color))
                    .collect()
            })
            .highlight_key((language, format!("{:?}", c.code.keyword)))
            .style(letters.font)
            .line_numbers(app.inspect.options.numbers)
            .wrap(self.wraps(app))
            .width(Some(at.size[0]))
            .height(at.size[1])
            .plain()
            .indent(self.indent)
            .highlight_active_line(true)
            .spellcheck(false)
            .caret_color(c.accent)
            .selection_color(c.selected)
            .text_highlights(hits.unwrap_or_default())
            .layout_handle(&app.inspect.typed(id).layout)
            .on_edit_opt(move |app: &mut App| {
                app.inspect
                    .show_as::<Self>(id)
                    .map(|editing| &mut editing.text)
            })
            .on_change(move |app: &mut App, _: &mut Tx| {
                app.with_editing(id, |editing, app| {
                    if editing.hunt.is_some() {
                        editing.look_again(app, id);
                    }
                });
            })
            .build(&kit)
    }

    fn wraps(&self, app: &App) -> bool {
        app.inspect.options.wraps(self.language.is_none())
    }
}

/// The key of the field for what comes in place of what is found.
fn replace_key(id: Id) -> String {
    format!("inspector/{id}/replace")
}

impl Show for Editing {
    fn view(&self, app: &App, at: Place) -> El {
        let id = at.panel;
        let bar = self.hunt.as_ref().map(|hunt| {
            let next = move |app: &mut App, on, _: &mut Tx| {
                app.with_editing(id, |editing, app| editing.step(app, id, on));
                app.inspect
                    .then(move |tx| tx.focus(search::field_key(id), false));
            };
            let close = move |app: &mut App, tx: &mut Tx| app.stop_finding(id, tx);
            search::bar(app, at, hunt, self.replaces, next, close)
        });
        let replaces = self.hunt.is_some() && self.replaces;
        let row = replaces.then(|| {
            rune::col()
                .child(self.replace_row(app, at))
                .child(hairline(&app.look))
        });
        let above = match (bar.is_some(), replaces) {
            (true, true) if search::is_narrow(at) => search::BAR + 2.0 * ROW,
            (true, true) => search::BAR + ROW,
            (true, false) => search::BAR,
            _ => 0.0,
        };
        rune::col()
            .size(at.size[0], at.size[1])
            .children(bar)
            .children(row)
            .child(self.editor(app, at.below(above)))
    }

    fn bar(&self, app: &App, at: Place) -> Vec<El> {
        let look = &app.look;
        let c = &look.colors;
        let id = at.panel;
        let is_changed = self.is_saving() || self.is_unsaved();
        let words = if is_changed { "Not saved" } else { "Saved" };
        // Where there is no room for the words beside the buttons the dot says it.
        let has_room = at.size[0] >= WORDY;
        let told = has_room.then(|| line(words, style::META, c.quiet));
        let mark = is_changed.then(|| dot(c.warn, 8.0));
        let close = Button::new(look, at.key("stop"), "Done")
            .kind(Kind::Plain)
            .help("Stop editing", vec!["Esc".to_owned()])
            .on_press(move |app: &mut App, _: &mut Tx| app.stop_editing(id))
            .el();
        let save = Button::new(look, at.key("save"), "Save")
            .kind(if is_changed { Kind::Main } else { Kind::Plain })
            .off(!is_changed)
            .busy(self.saving.is_some())
            .help("Save", vec!["Ctrl".to_owned(), "S".to_owned()])
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.save_edit(id);
            })
            .el();
        // In a line as high as they are they would touch its edges, which a ground shows.
        let (close, save) = (close.h(24.0), save.h(24.0));
        vec![
            rune::row()
                .grow(1.0)
                .gap(6.0)
                .items_center()
                .role("status")
                .label(words)
                .children(mark)
                .children(told),
            close,
            save,
        ]
    }

    fn has_letters(&self) -> bool {
        true
    }

    fn menu(&self, app: &App, _: Id, lines: &mut Lines) {
        bar::for_lines(app, lines);
        bar::text_sizes(app, lines);
    }

    fn can(&self, command: Command) -> bool {
        matches!(
            command,
            Command::FindInPreview | Command::InspectorLineNumbers | Command::InspectorWrap
        )
    }

    fn is_on(&self, app: &App, command: Command) -> Option<bool> {
        match command {
            Command::InspectorLineNumbers => Some(app.inspect.options.numbers),
            Command::InspectorWrap => Some(self.wraps(app)),
            _ => None,
        }
    }

    fn run(&mut self, app: &mut App, _: Id, command: Command, tx: &mut Tx) {
        let options = &mut app.inspect.options;
        match command {
            Command::InspectorLineNumbers => options.numbers = !options.numbers,
            Command::InspectorWrap => options.turn_wrap(self.language.is_none()),
            _ => {}
        }
        tx.instant();
    }

    fn poll(&mut self, app: &mut App, at: Id) -> bool {
        let serial = app.inspect.now(at).map_or(0, |now| now.serial);
        let changed = self.take_saved(app, at, serial);
        // Once: each time lets go of what is being read, and it would never come.
        if self.is_over && !self.is_saving() && !std::mem::replace(&mut self.has_left, true) {
            app.inspect_again(at);
            return true;
        }
        changed
    }

    fn holds_on(&self) -> bool {
        !self.is_over || self.is_saving()
    }

    #[cfg(any(test, feature = "pictures"))]
    fn is_busy(&mut self) -> bool {
        self.is_saving()
    }
}

impl App {
    /// Lends what is edited in the panel `id` to `with`.
    fn with_editing(&mut self, id: Id, with: impl FnOnce(&mut Editing, &mut Self)) {
        self.with_show(id, |show, app| {
            if let Some(editing) = show.as_a_mut::<Editing>() {
                with(editing, app);
            }
        });
    }

    /// Opens the text of the file at the keyboard for changing it.
    pub(crate) fn edit_in_preview(&mut self) {
        self.wish_of_preview(super::turn::Wish::Edit);
        let id = self.panels.active();
        if self.subject_of(id).is_some() {
            self.hold_keys(id);
        }
    }

    /// Begins to edit the file in the panel `id`, or says why that cannot be done.
    pub(super) fn begin_editing(&mut self, id: Id) {
        let Some(subject) = self.inspect.now(id).map(|now| now.subject.clone()) else {
            return;
        };
        let name = self.name_of_path(&subject.path);
        if self.inspect.show_as::<Editing>(id).is_some() {
            return;
        }
        if subject.folder || !subject.real || subject.special.is_some() {
            let why = if subject.folder {
                "It is a folder"
            } else if subject.real {
                "It is no plain file"
            } else {
                "It is in an archive"
            };
            return self.refuse(&name, why);
        }
        let path = subject.path;
        let answer = self.engines.errand(move || Edit::open(&path));
        self.inspect.opening = Some((id, name, answer));
    }

    fn refuse(&mut self, name: &str, why: &str) {
        self.notices.complain(format!("Can't edit {name}: {why}"));
    }

    /// Takes in a file that was opened for being changed.
    pub(super) fn poll_opening(&mut self) -> bool {
        let Some((id, name, answer)) = self.inspect.opening.take() else {
            return false;
        };
        match answer.try_recv() {
            Err(TryRecvError::Empty) => {
                self.inspect.opening = Some((id, name, answer));
                return false;
            }
            Err(TryRecvError::Disconnected) => {}
            Ok(Err(why)) => self.refuse(&name, &why.to_string()),
            Ok(Ok((edit, text))) => {
                // Another file may have come in its place meanwhile.
                let shown = self.inspect.now(id).map(|now| &now.subject.path);
                if shown.is_some_and(|path| path == edit.path()) {
                    // Who let go of it while it was opened does not want it chosen.
                    let tab = self.tab_of(id);
                    let tab = tab.filter(|tab| tab.targets() == [edit.path()]);
                    let since = tab.map(Tab::acts);
                    self.show_instead(id, Box::new(Editing::new(edit, text, since)));
                    self.stay_with_show(id);
                    self.inspect.focus = Some(id);
                    let key = self.key_in_show(id, "edit");
                    self.inspect.then(move |tx| {
                        tx.instant();
                        tx.focus_when_shown(key, false);
                    });
                }
            }
        }
        true
    }

    /// Ends the edit in the panel `id`, after asking when something in it is not saved.
    pub(crate) fn stop_editing(&mut self, id: Id) {
        let Some(serial) = self.inspect.now(id).map(|now| now.serial) else {
            return;
        };
        self.with_editing(id, |editing, app| {
            if editing.is_unsaved() {
                app.ask_to_leave(serial, editing.name());
            } else if editing.is_saving() {
                editing.ends = true;
            } else {
                editing.is_over = true;
            }
        });
        self.inspect.then(Tx::blur);
    }

    /// Saves what is edited in the panel `id`.
    pub(crate) fn save_edit(&mut self, id: Id) {
        self.with_editing(id, |editing, app| {
            if editing.is_unsaved() {
                editing.save(app, Vec::new());
            }
        });
    }

    /// Opens the bar for finding while editing, and the one for what comes in its place.
    pub(crate) fn replace_in_edit(&mut self, id: Id) {
        self.with_editing(id, |editing, app| editing.find(app, id, true));
    }

    /// The text that is edited in the panel `id`.
    #[cfg(any(test, feature = "pictures"))]
    pub(crate) fn edited(&mut self, id: Id) -> Option<&mut TextEdit> {
        let editing = self.inspect.show_as::<Editing>(id)?;
        Some(&mut editing.text)
    }

    fn stop_finding(&mut self, id: Id, tx: &mut Tx) {
        self.with_editing(id, |editing, _| {
            editing.hunt = None;
            editing.replaces = false;
        });
        tx.focus(self.key_in_show(id, "edit"), false);
    }

    /// A key in a field of the preview, before anything else has it. True when it was for this.
    pub(crate) fn preview_field_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let id = self.panels.active();
        let is_ours = tx.focused().is_some_and(|key| {
            // The editor calls the field in it so.
            key == "input" || key == search::field_key(id) || key == replace_key(id)
        });
        if !is_ours || event.mods.alt {
            return false;
        }
        if self.inspect.show_as::<Editing>(id).is_none() {
            // Escape in the field of any other preview closes the bar it is in.
            return event.key == Key::Escape
                && self
                    .with_show(id, |show, app| show.key(app, id, event, tx))
                    .unwrap_or(false);
        }
        let is_finding = self
            .inspect
            .show_as::<Editing>(id)
            .is_some_and(|editing| editing.hunt.is_some());
        match &event.key {
            Key::Escape if is_finding => self.stop_finding(id, tx),
            Key::Escape => self.stop_editing(id),
            Key::Command(letter) => match letter.to_ascii_lowercase() {
                's' => self.save_edit(id),
                'f' => self.with_editing(id, |editing, app| editing.find(app, id, false)),
                'h' => self.replace_in_edit(id),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// Something else is looked for in the text that is edited in the panel `id`.
    pub(super) fn hunt_while_editing(&mut self, id: Id) {
        self.with_editing(id, |editing, app| {
            editing.look_again(app, id);
            editing.show_hit(app, id);
        });
    }

    /// Opens the bar for finding while editing.
    pub(super) fn find_while_editing(&mut self, id: Id) {
        self.with_editing(id, |editing, app| editing.find(app, id, false));
    }
}

/// The language of the file at `path`, which has this text.
fn language_of(path: &Path, text: &str) -> Option<&'static str> {
    let name = path.file_name()?.to_string_lossy();
    language_for(&name, text.lines().next().unwrap_or_default())
}
