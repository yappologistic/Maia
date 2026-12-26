//! Smart folders: making them, changing them, and their menus in the sidebar.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_base::say;
use maia_config::Command;
use maia_fs::smart::{SmartFolder, by_id, fresh_id, timeline};
use maia_ui::{Button, Dialog as Sheet, Item, Kind, TextField, icons, style, words};
use rune::{Cx, El, KeyEvent, TextEdit, Tx};

use super::hints::{conditions, mistake, read};
use super::rows;
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::panel::Panel;
use crate::panels::Id;
use crate::popup::Lines;

/// What a smart folder is made or changed in.
struct Edit {
    /// The number of the one that is changed; none for a new one.
    id: Option<u64>,
    title: String,
    name: TextEdit,
    root: TextEdit,
    query: TextEdit,
    wrong: Option<Wrong>,
    /// What is saved once it is known that its folder is there. It is dropped with this.
    saving: Option<(SmartFolder, Receiver<bool>)>,
}

/// What keeps it from being saved, and in which field.
enum Wrong {
    Name,
    Root(String),
    Query(String),
}

/// One made of what is in the filter now.
pub(super) fn save(app: &mut App) {
    let tab = app.tab();
    let now = maia_base::time::now();
    let smart = SmartFolder::from_filter(&tab.path, &tab.filter.text, now);
    app.edit_smart(None, &smart);
}

/// One for the folder in front, with nothing asked yet.
pub(super) fn new(app: &mut App) {
    let tab = app.tab();
    let root = if tab.is_real() {
        tab.path.clone()
    } else {
        app.engines.around.folders.home.clone()
    };
    let smart = SmartFolder {
        name: app.name_of_path(&root),
        root,
        ..SmartFolder::default()
    };
    app.edit_smart(None, &smart);
}

impl Edit {
    /// The smart folder as it is typed, or what is wrong with it.
    fn made(&self, app: &App) -> Result<SmartFolder, Wrong> {
        let name = self.name.text.trim();
        if name.is_empty() {
            return Err(Wrong::Name);
        }
        let root = app.folder_typed(&self.root.text);
        let query = self.query.text.trim();
        if let Some(wrong) = mistake(query, &read(query)) {
            return Err(Wrong::Query(wrong));
        }
        Ok(SmartFolder {
            id: self.id.unwrap_or(0),
            name: name.to_owned(),
            root,
            query: query.to_owned(),
            ..SmartFolder::default()
        })
    }

    fn save(&mut self, app: &mut App) -> News {
        match self.made(app) {
            Ok(smart) => {
                let root = smart.root.clone();
                let there = app.engines.errand(move || root.is_dir());
                self.saving = Some((smart, there));
                News::None
            }
            Err(wrong) => {
                self.wrong = Some(wrong);
                News::Some
            }
        }
    }

    fn field(
        &self,
        app: &App,
        (key, label, hint): (&'static str, &str, &str),
        of: fn(&mut Self) -> &mut TextEdit,
        wrong: Option<String>,
    ) -> El {
        let look = &app.look;
        let c = &look.colors;
        let edit = match key {
            "name" => &self.name,
            "root" => &self.root,
            _ => &self.query,
        };
        let mut field = TextField::new(look, format!("smart/{key}"), edit, label)
            .hint(hint)
            .wrong(wrong.is_some());
        if key == "name" {
            field = field.first();
        }
        if key == "query" {
            field = field.spans(conditions(look, &read(&edit.text)));
        }
        let field = field.el(
            move |app: &mut App| app.field_in(of),
            rows::on(|it: &mut Self, _, _| {
                it.wrong = None;
                News::Some
            }),
            |_: &mut App, _: &mut Tx| {},
        );
        let wrong = wrong.map(|wrong| words(wrong, style::META, c.danger).role("alert"));
        rune::col()
            .w_full()
            .gap(5.0)
            .child(maia_ui::line(label, style::HEAD, c.quiet))
            .child(field)
            .children(wrong)
    }
}

impl Dialog for Edit {
    fn poll(&mut self, app: &mut App, _: &mut Tx) -> News {
        let Some((smart, there)) = &self.saving else {
            return News::None;
        };
        let answer = there.try_recv();
        if answer == Err(TryRecvError::Empty) {
            return News::None;
        }
        let smart = smart.clone();
        self.saving = None;
        if answer == Ok(true) {
            app.keep_smart(smart);
            return News::Close;
        }
        let typed = app.short(&smart.root);
        self.wrong = Some(Wrong::Root(format!("There is no folder at {typed}")));
        News::Some
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.saving.is_some()
    }

    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let (mut name, mut root, mut query) = (None, None, None);
        match &self.wrong {
            Some(Wrong::Name) => name = Some("Give it a name".to_owned()),
            Some(Wrong::Root(why)) => root = Some(why.clone()),
            Some(Wrong::Query(why)) => query = Some(why.clone()),
            None => {}
        }
        let name = self.field(app, ("name", "Name", "Invoices"), |it| &mut it.name, name);
        let root = self.field(
            app,
            ("root", "Look in", "~/Documents"),
            |it| &mut it.root,
            root,
        );
        let query = self.field(
            app,
            ("query", "Find", "invoice type:pdfs modified<30d"),
            |it| &mut it.query,
            query,
        );
        let about = "It searches again each time it is opened, so it is never out of date.";
        Sheet::new(look, "smart-edit", self.title.clone())
            .about(about)
            .icon(&icons::FOLDER_SEARCH)
            .width(460.0)
            .body([name, root, query])
            .foot([
                Button::new(look, "smart/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "smart/yes", "Save")
                    .kind(Kind::Main)
                    .off(self.name.text.trim().is_empty())
                    .on_press(rows::on(|it: &mut Self, app, _| it.save(app)))
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if rows::is_return(event, tx) {
            return self.save(app);
        }
        News::None
    }
}

/// Another name for a smart folder or a tag.
pub(super) struct Rename {
    pub(super) of: Named,
    pub(super) typed: TextEdit,
}

pub(super) enum Named {
    Smart(u64),
    Tag(String),
}

impl Rename {
    fn done(&mut self, app: &mut App) -> News {
        let name = self.typed.text.trim().to_owned();
        if name.is_empty() {
            return News::None;
        }
        match &self.of {
            Named::Smart(id) => app.name_smart(*id, &name),
            Named::Tag(tag) => app.name_tag(tag.clone(), name),
        }
        News::Close
    }
}

impl Dialog for Rename {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let (title, about) = match &self.of {
            Named::Smart(_) => ("Rename smart folder", ""),
            Named::Tag(_) => (
                "Rename tag",
                "On every file in your home folder that has it.",
            ),
        };
        let field = TextField::new(look, "rename-place/field", &self.typed, "Name")
            .first()
            .el(
                |app: &mut App| app.field_in(|it: &mut Self| &mut it.typed),
                |_: &mut App, _: &mut Tx| {},
                |_: &mut App, _: &mut Tx| {},
            );
        Sheet::new(look, "rename-place", title)
            .about(about)
            .width(380.0)
            .body([field])
            .foot([
                Button::new(look, "rename-place/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "rename-place/yes", "Rename")
                    .kind(Kind::Main)
                    .off(self.typed.text.trim().is_empty())
                    .on_press(rows::on(|it: &mut Self, app, _| it.done(app)))
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if rows::is_return(event, tx) {
            return self.done(app);
        }
        News::None
    }
}

/// All of a name selected, to be typed over.
pub(super) fn all_of(name: &str) -> TextEdit {
    let mut edit = TextEdit::new(name);
    edit.anchor = 0;
    edit.focus = edit.text.len();
    edit
}

impl App {
    fn edit_smart(&mut self, id: Option<u64>, smart: &SmartFolder) {
        let title = match id {
            Some(_) => format!("Edit “{}”", smart.name),
            None => "New smart folder".to_owned(),
        };
        let edit = Edit {
            id,
            title,
            name: all_of(&smart.name),
            root: TextEdit::new(self.short(&smart.root)),
            query: TextEdit::new(smart.query_text()),
            wrong: None,
            saving: None,
        };
        self.show(edit);
    }

    /// Keeps `smart`: a new one goes to the end of the sidebar and is opened, one that was there
    /// is searched again wherever it is shown.
    pub(crate) fn keep_smart(&mut self, mut smart: SmartFolder) {
        let known = self.saved.smart.iter_mut().find(|it| it.id == smart.id);
        if let Some(known) = known {
            known.clone_from(&smart);
            self.search_again(&smart);
        } else {
            smart.id = fresh_id();
            self.saved.smart.push(smart.clone());
            let id = self.panels.active();
            self.open_smart(id, smart);
        }
        self.keep_saved();
    }

    fn search_again(&mut self, smart: &SmartFolder) {
        let (rules, shop) = (self.rules.clone(), self.engines.shop.clone());
        for tab in self.panels.iter_mut().flat_map(Panel::tabs_mut) {
            if tab.smart.as_ref().is_some_and(|it| it.id == smart.id) {
                tab.look_for(smart.clone(), &rules, &shop);
            }
        }
    }

    fn name_smart(&mut self, id: u64, name: &str) {
        let known = self.saved.smart.iter_mut().filter(|it| it.id == id);
        let shown = self.panels.iter_mut().flat_map(Panel::tabs_mut);
        let shown = shown
            .filter_map(|tab| tab.smart.as_mut())
            .filter(|it| it.id == id);
        for smart in known.chain(shown) {
            name.clone_into(&mut smart.name);
        }
        self.keep_saved();
    }

    /// Takes a smart folder out of the sidebar. A tab that shows it shows its folder.
    fn drop_smart(&mut self, id: u64) {
        self.saved.smart.retain(|it| it.id != id);
        self.keep_saved();
        let (rules, shop) = (self.rules.clone(), self.engines.shop.clone());
        for tab in self.panels.iter_mut().flat_map(Panel::tabs_mut) {
            if tab.smart.as_ref().is_some_and(|it| it.id == id) {
                tab.set_flat(false, &rules, &shop);
            }
        }
        self.rewatch();
    }

    /// Shows what `smart` finds, unless the folder it looks in is gone.
    pub fn open_smart(&mut self, id: Id, smart: SmartFolder) {
        let root = smart.root.clone();
        self.later_there(
            id,
            move || root.is_dir(),
            move |app, id, is_there| {
                if is_there {
                    app.go_smart(id, smart);
                } else {
                    app.say_gone(&smart);
                }
            },
        );
    }

    fn say_gone(&mut self, smart: &SmartFolder) {
        let root = self.short(&smart.root);
        self.notices.complain(format!("{root} is no longer there"));
    }

    /// The same in a tab of its own, which comes to the front when `show`.
    pub fn open_smart_apart(&mut self, id: Id, smart: SmartFolder, show: bool) {
        let root = smart.root.clone();
        self.later(
            move || root.is_dir(),
            move |app, is_there, _| {
                if !is_there {
                    return app.say_gone(&smart);
                }
                let front = app.panels.get(id).map(Panel::front);
                let to = crate::tab::Moment::new(smart.root.clone());
                app.new_tab(id, to, true);
                app.go_smart(id, smart);
                if let (false, Some(front), Some(panel)) = (show, front, app.panels.get_mut(id)) {
                    panel.show(front);
                    app.rewatch();
                }
            },
        );
    }

    /// Shows the files that changed last.
    pub fn go_timeline(&mut self) {
        if let Some(smart) = self.smart_of(maia_fs::smart::TIMELINE) {
            self.open_smart(self.panels.active(), smart);
        }
    }

    /// The smart folder, the tag's view or the Timeline with this number, in this window's home
    /// folder.
    pub fn smart_of(&self, id: u64) -> Option<SmartFolder> {
        let mut smart = by_id(&self.saved.smart, &self.saved.tags, id)?;
        if id == maia_fs::smart::TIMELINE || !smart.tag.is_empty() {
            smart.root.clone_from(&self.engines.around.folders.home);
        }
        Some(smart)
    }
}

/// The first lines of the menu of a smart folder, a tag and the Timeline.
fn open_lines(id: u64) -> Lines {
    let mut lines = Lines::new();
    let open = |apart: bool| {
        move |app: &mut App, _: &mut Tx| {
            let Some(smart) = app.smart_of(id) else {
                return;
            };
            let panel = app.panels.active();
            if apart {
                app.open_smart_apart(panel, smart, true);
            } else {
                app.open_smart(panel, smart);
            }
        }
    };
    lines
        .line(with(Item::act("Open"), &icons::EXTERNAL_LINK), open(false))
        .line(with(Item::act("Open in New Tab"), &icons::PLUS), open(true));
    lines
}

fn with(mut item: Item, sign: &'static rune::Icon) -> Item {
    if let Item::Act { icon, .. } = &mut item {
        *icon = Some(sign);
    }
    item
}

/// The menu of the smart folder `id` in the sidebar.
pub fn smart_menu(app: &mut App, id: u64, tx: &mut Tx) {
    let mut lines = open_lines(id);
    lines
        .rule()
        .line(
            with(Item::act("Edit…"), &icons::SLIDERS_HORIZONTAL),
            move |app, _| {
                if let Some(smart) = app.smart_of(id) {
                    app.edit_smart(Some(id), &smart);
                }
            },
        )
        .line(
            with(Item::act("Rename…"), &icons::PENCIL),
            move |app, _| {
                if let Some(smart) = app.smart_of(id) {
                    app.show(Rename {
                        of: Named::Smart(id),
                        typed: all_of(&smart.name),
                    });
                }
            },
        )
        .rule()
        .line(
            with(Item::act("Remove from Sidebar"), &icons::X),
            move |app, _| app.drop_smart(id),
        )
        .rule()
        .command(app, Command::NewSmart, Some(&icons::FOLDER_SEARCH));
    app.open_menu(lines, None, tx);
}

/// The menu of the tag called `tag` in the sidebar. A tag that is a colour keeps its name.
pub fn tag_menu(app: &mut App, tag: &str, tx: &mut Tx) {
    let mut lines = open_lines(maia_fs::smart::tag_id(tag));
    lines.rule();
    if maia_fs::tags::label(tag).is_none() {
        let tag = tag.to_owned();
        lines.line(
            with(Item::act("Rename Tag…"), &icons::PENCIL),
            move |app, _| {
                app.show(Rename {
                    typed: all_of(&tag),
                    of: Named::Tag(tag.clone()),
                });
            },
        );
    }
    let tag = tag.to_owned();
    let mut remove = with(Item::act("Remove from All Files…"), &icons::TRASH_2);
    if let Item::Act { danger, .. } = &mut remove {
        *danger = true;
    }
    lines.line(remove, move |app, _| app.drop_tag(tag.clone()));
    app.open_menu(lines, None, tx);
}

/// The menu of the Timeline in the sidebar.
pub fn timeline_menu(app: &mut App, tx: &mut Tx) {
    let lines = open_lines(timeline().id);
    app.open_menu(lines, None, tx);
}

/// What the row of a smart folder says when the pointer rests on it.
pub fn summary(app: &App, smart: &SmartFolder) -> String {
    let (query, root) = (smart.query_text(), app.short(&smart.root));
    if query.is_empty() {
        root
    } else {
        format!("{root} · {query}")
    }
}

/// "1 file", "12 files".
pub(super) fn files(paths: &[PathBuf]) -> String {
    say::count(paths.len(), "file", "files")
}
