//! The palette: every command, by name, with its keys.

use maia_base::command_key;
use maia_config::Command;
use maia_config::commands::Category;
use maia_ui::{
    IconButton, Inks, Part, RAIL, Went, badge, found, hairline, icons, in_rail, key_caps, line,
    rail, style,
};
use rune::{El, Icon, Key, KeyEvent, Tx};

use super::signs::{of_category, sign};
use super::{Typed, rank};
use crate::app::App;
use crate::dialog::News;
use crate::finder::{self, Finder, Finds, HEAD, How, ROW, Row, Shown};
use crate::options::keys::KeyEditor;

/// An alias typed in full is what is meant, whatever else fits.
const ALIAS: rank::Rank = 5000;
/// How far what only a word of its description fits stands behind the others.
const BEHIND: rank::Rank = 300;
/// The height of a row in short lists.
const SHORT: f32 = 28.0;

/// Which commands are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shelf {
    /// All of them.
    #[default]
    All,
    /// Those with a star.
    Starred,
    /// Those of a category.
    Of(Category),
}

/// A line of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// Over some commands, and how many.
    Head(&'static str, usize),
    /// A command, under the heading of this number.
    One(Command, usize),
}

/// What the palette lists.
#[derive(Default)]
pub struct Commands {
    shelf: Shelf,
    text: String,
    lines: Vec<Line>,
    /// How many of those found are on each shelf.
    counts: Vec<(Shelf, usize)>,
    went: Went,
    short: bool,
}

impl Commands {
    fn at(&self, at: usize) -> Option<Command> {
        match self.lines.get(at) {
            Some(Line::One(command, _)) => Some(*command),
            _ => None,
        }
    }

    fn shelves() -> impl Iterator<Item = Shelf> {
        let of = Category::ALL.into_iter().map(Shelf::Of);
        [Shelf::All, Shelf::Starred].into_iter().chain(of)
    }

    fn holds(app: &App, shelf: Shelf, command: Command) -> bool {
        match shelf {
            Shelf::All => true,
            Shelf::Starred => app.is_starred(command),
            Shelf::Of(category) => command.info().category == category,
        }
    }

    /// The commands that `text` finds, best first.
    fn found(app: &App, text: &str) -> Vec<Command> {
        let typed = Typed::new(text);
        let mut ranked: Vec<(rank::Rank, Command)> = Command::here()
            .filter_map(|command| {
                let info = command.info();
                let alias = app.saved.aliases.get(info.id);
                if alias.is_some_and(|alias| alias.eq_ignore_ascii_case(text.trim())) {
                    return Some((ALIAS, command));
                }
                let rank = typed.rank_with(info.title, info.category.title());
                let about = || Some(typed.rank_with(info.title, info.about)? - BEHIND);
                Some((rank.or_else(about)?, command))
            })
            .collect();
        ranked.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
        ranked.into_iter().map(|(_, command)| command).collect()
    }

    /// Puts together what is listed.
    fn look(&mut self, app: &App) {
        self.short = app.settings.compact_lists;
        self.lines.clear();
        let searching = !self.text.trim().is_empty();
        let all = if searching {
            Self::found(app, &self.text)
        } else {
            Command::here().collect()
        };
        let count = |shelf| {
            let on = all.iter().filter(|it| Self::holds(app, shelf, **it));
            (shelf, on.count())
        };
        self.counts = Self::shelves().map(count).collect();
        if searching || self.shelf != Shelf::All {
            let on = all.into_iter();
            let on = on.filter(|command| Self::holds(app, self.shelf, *command));
            self.lines = on.map(|command| Line::One(command, 0)).collect();
            return;
        }
        let known = |ids: &[String]| {
            let known = ids.iter().filter_map(|id| Command::from_id(id));
            known.filter(|command| command.is_here()).collect()
        };
        let mut groups: Vec<(&'static str, Vec<Command>)> = vec![
            ("Recent", known(&app.saved.recent_cmds)),
            ("Starred", known(&app.saved.quick)),
        ];
        groups.extend(Category::ALL.into_iter().map(|category| {
            let of = all.iter().copied();
            let of = of.filter(|command| command.info().category == category);
            (category.title(), of.collect())
        }));
        for (group, (name, commands)) in groups.into_iter().enumerate() {
            if !commands.is_empty() {
                self.lines.push(Line::Head(name, commands.len()));
                let one = |command| Line::One(command, group);
                self.lines.extend(commands.into_iter().map(one));
            }
        }
    }

    /// Goes to the next shelf that has something on it.
    fn turn(&mut self, on: bool, app: &App) {
        let full: Vec<Shelf> = self
            .counts
            .iter()
            .filter(|(shelf, count)| *shelf == Shelf::All || *count > 0)
            .map(|(shelf, _)| *shelf)
            .collect();
        let here = full.iter().position(|shelf| *shelf == self.shelf);
        let here = here.unwrap_or(0);
        let next = if on {
            (here + 1) % full.len().max(1)
        } else {
            here.checked_sub(1).unwrap_or(full.len().saturating_sub(1))
        };
        self.shelf = full.get(next).copied().unwrap_or_default();
        self.look(app);
    }

    /// Goes to `shelf`, from a press on it.
    fn pull(app: &mut App, shelf: Shelf) {
        app.in_dialog(|finder: &mut Finder<Self>, app| {
            finder.kind.shelf = shelf;
            finder.kind.look(app);
            finder.begin();
            News::Some
        });
    }
}

impl App {
    /// Whether the person keeps `command` among those with a star.
    pub fn is_starred(&self, command: Command) -> bool {
        let id = command.info().id;
        self.saved.quick.iter().any(|starred| starred == id)
    }

    /// Gives `command` a star, or takes it.
    pub fn star(&mut self, command: Command) {
        let id = command.info().id;
        if self.is_starred(command) {
            self.saved.quick.retain(|starred| starred != id);
        } else {
            self.saved.quick.push(id.to_owned());
        }
        self.keep_saved();
    }
}

/// The buttons of the row of `command`, there while the hand or the keyboard is at it.
fn buttons(app: &App, command: Command, Shown { marked, inks, .. }: Shown<'_>) -> El {
    let look = &app.look.in_found_row(marked);
    let id = command.info().id;
    let starred = app.is_starred(command);
    let (sign, what) = if starred {
        (&icons::STAR_FILLED, "Take the Star")
    } else {
        (&icons::STAR, "Star")
    };
    let mut star = IconButton::new(look, format!("star/{id}"), sign, what)
        .keys(vec!["Ctrl".into(), "D".into()])
        .size(24.0)
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.star(command);
            app.in_dialog(|finder: &mut Finder<Commands>, app| {
                finder.kind.look(app);
                News::Some
            });
        });
    if starred {
        star = star.ink(inks.found);
    }
    let keys = IconButton::new(
        look,
        format!("keys/{id}"),
        &icons::KEYBOARD,
        "Keys and Alias",
    )
    .keys(vec!["Ctrl".into(), "Enter".into()])
    .size(24.0)
    .on_press(move |app: &mut App, _: &mut Tx| {
        app.show_over(KeyEditor::new(app, command));
    })
    .el();
    let at_rest = |shown: bool| if marked || shown { 1.0 } else { 0.0 };
    rune::row()
        .gap(2.0)
        .child(keys.group_opacity(at_rest(false), 1.0))
        .child(star.el().group_opacity(at_rest(starred), 1.0))
}

impl Finds for Commands {
    const KEY: &'static str = "palette";
    const WIDTH: f32 = 760.0;
    const HEIGHT: Option<f32> = Some(450.0);

    fn label(&self) -> String {
        "Search commands".into()
    }

    fn count(&self) -> usize {
        self.lines.len()
    }

    fn is_row(&self, at: usize) -> bool {
        self.at(at).is_some()
    }

    fn high(&self, at: usize) -> f32 {
        match (self.at(at), self.short) {
            (None, _) => HEAD,
            (_, true) => SHORT,
            (_, false) => ROW,
        }
    }

    fn id(&self, at: usize) -> String {
        match self.lines.get(at) {
            Some(Line::Head(name, _)) => format!("head/{name}"),
            Some(Line::One(command, group)) => format!("{group}/{}", command.info().id),
            None => String::new(),
        }
    }

    fn row(&self, app: &App, at: usize, shown: Shown<'_>) -> Row {
        let Shown {
            typed,
            inks,
            marked,
        } = shown;
        let look = &app.look;
        let command = match self.lines.get(at) {
            Some(Line::One(command, _)) => *command,
            Some(Line::Head(name, count)) => return finder::heading(app, name, *count),
            None => return finder::heading(app, "", 0),
        };
        let info = command.info();
        let can = app.can(command);
        let ink = if can { inks.name } else { inks.off };
        let name = found(
            info.title,
            &Typed::new(typed).places(info.title),
            style::TEXT,
            Inks { name: ink, ..inks },
        );
        let on_row = look.at_found_row(marked);
        let alias = app.saved.aliases.get(info.id);
        let alias = alias.map(|alias| badge(&on_row, alias.clone(), inks.found).a11y_hidden());
        let on = (app.is_on(command) == Some(true))
            .then(|| rune::icon(&icons::CHECK, 14.0).color(inks.found));
        let across = !typed.is_empty() && self.shelf == Shelf::All;
        let of = across.then(|| line(info.category.title(), style::META, inks.more).a11y_hidden());
        let caps = app.keymap.bindings(command).iter().take(2).map(|binding| {
            let keys: Vec<String> = binding.iter().flat_map(|chord| chord.parts()).collect();
            key_caps(&look.in_found_row(marked), &keys)
        });
        let caps = rune::row().gap(8.0).children(caps);
        let parts = std::iter::once(rune::icon(sign(command), 16.0).color(if can {
            inks.more
        } else {
            inks.off
        }))
        .chain([name.shrink()])
        .chain(alias)
        .chain(on)
        .chain(of)
        .chain([rune::spacer(), buttons(app, command, shown), caps]);
        Row::new(info.title, parts.collect())
    }

    fn typed(&mut self, app: &mut App, text: &str) {
        text.clone_into(&mut self.text);
        self.look(app);
    }

    fn choose(&mut self, app: &mut App, at: usize, _: How, tx: &mut Tx) -> News {
        let Some(command) = self.at(at) else {
            return News::None;
        };
        if !app.can(command) {
            return News::Some;
        }
        app.saved.note_command(command);
        app.keep_saved();
        // What it opens takes the place of the palette.
        app.run(command, tx);
        News::Close
    }

    fn key(&mut self, app: &mut App, at: Option<usize>, event: &KeyEvent, _: &mut Tx) -> News {
        let mods = event.mods;
        let command = at.and_then(|at| self.at(at));
        match (&event.key, command) {
            (Key::Tab, _) => self.turn(!mods.shift, app),
            (Key::PageDown, _) if mods.cmd => self.turn(true, app),
            (Key::PageUp, _) if mods.cmd => self.turn(false, app),
            (Key::Command('d'), Some(command)) => {
                app.star(command);
                self.look(app);
            }
            (Key::Enter, Some(command)) if mods.cmd => {
                app.show_over(KeyEditor::hearing(app, command));
            }
            (Key::Function(2), Some(command)) => {
                app.show_over(KeyEditor::naming(app, command));
            }
            _ => return News::None,
        }
        News::Some
    }

    fn nothing(&self, app: &App) -> El {
        let words = if self.text.trim().is_empty() {
            concat!(
                "Star a command, or press ",
                command_key!(),
                "D on it, to keep it here."
            )
        } else if self.counts.iter().any(|(_, count)| *count > 0) {
            "Only commands of other categories match"
        } else {
            "No command matches"
        };
        finder::nothing(app, words)
    }

    fn side(&self, app: &App, wide: bool) -> Option<El> {
        let searching = !self.text.trim().is_empty();
        let sign = |shelf: Shelf| -> (_, &'static Icon, _) {
            match shelf {
                Shelf::All => ("all", &icons::LIST, "All"),
                Shelf::Starred => ("starred", &icons::STAR, "Starred"),
                Shelf::Of(of) => (of.title(), of_category(of), of.title()),
            }
        };
        let chosen = self.counts.iter().position(|(of, _)| *of == self.shelf);
        let key = format!("palette/shelf/{}", sign(self.shelf).0);
        self.went
            .to(chosen.map(|at| (key.as_str(), in_rail(&app.look, at))));
        let parts = self.counts.iter().map(|&(shelf, count)| {
            let (key, icon, name) = sign(shelf);
            let part = Part {
                key: format!("palette/shelf/{key}"),
                icon,
                name: name.to_owned(),
                end: if count > 0 {
                    count.to_string()
                } else {
                    String::new()
                },
                on: shelf == self.shelf,
                faint: searching && count == 0,
            };
            part.el(&app.look, &self.went, wide)
                .preserve_focus_on_press(true)
                .on_press(move |app: &mut App, _: &mut Tx| Self::pull(app, shelf))
        });
        let [with, without] = RAIL;
        Some(rail(
            &app.look,
            "palette/shelves",
            "Categories",
            if wide { with } else { without },
            parts.collect(),
        ))
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("Enter", "Run"),
            ("Tab", "Category"),
            ("Ctrl+D", "Star"),
            ("Ctrl+Enter", "Keys"),
            ("F2", "Alias"),
        ]
    }

    /// What the marked one does, on a line of its own: beside the keys most would be cut off.
    fn note(&self, app: &App, at: Option<usize>) -> Option<El> {
        let look = &app.look;
        let told = at.and_then(|at| self.at(at)).map(|command| {
            let about = command.info().about;
            if app.can(command) {
                about.to_owned()
            } else {
                format!("Not possible here. {about}")
            }
        });
        let told = line(told.unwrap_or_default(), style::META, look.colors.quiet);
        let told = told.role("status").shrink().min_w(0.0);
        let row = rune::row().w_full().h(ROW).px(18.0).items_center();
        Some(
            rune::col()
                .w_full()
                .child(hairline(look))
                .child(row.child(told)),
        )
    }
}
