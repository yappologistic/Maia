//! What's Using: the programs that have a file open or listen on a port, and stopping them.

use maia_find::holders::{Holders, Process, Row, What};
use maia_ui::{
    Button, Dialog as Sheet, Inks, Kind, Look, TextField, hairline, icons, line, spinner, style,
};
use rune::{Color, Cx, El, Key, KeyEvent, TextEdit, Tx};

use super::ask::{self, Ask, Return};
use super::rows::{self, TWO, row, rows, rows_alone, status, step, two};
use crate::app::App;
use crate::dialog::{Dialog, News};

/// The key of the sheet, which those of its buttons begin with.
const KEY: &str = "holders";
const LIST: &str = "holders/list";
const FIELD: &str = "holders/field";

struct Users {
    holders: Holders,
    /// The files asked about, as people read them; none for ports.
    about: String,
    ports: bool,
    typed: TextEdit,
    at: usize,
    /// The program that is asked about, whether it is forced, and the words.
    ask: Option<(Process, bool, Ask)>,
}

pub(super) fn open_paths(app: &mut App) {
    let tab = app.tab();
    let mut paths = tab.targets();
    if paths.is_empty() {
        paths.push(tab.path.clone());
    }
    let about = match paths.as_slice() {
        [one] => app.short(one),
        _ => format!("In {}", app.short(&tab.path)),
    };
    open(app, What::Paths(paths), about);
}

pub(super) fn open_ports(app: &mut App) {
    open(app, What::Ports, String::new());
}

fn open(app: &mut App, what: What, about: String) {
    let ports = what == What::Ports;
    let holders = Holders::start(what, app.engines.bell.wake());
    show(app, holders, about, ports);
}

pub(super) fn show(app: &mut App, holders: Holders, about: String, ports: bool) {
    app.show(Users {
        holders,
        about,
        ports,
        typed: TextEdit::default(),
        at: 0,
        ask: None,
    });
}

impl Users {
    fn process(&self, at: usize) -> Option<&Process> {
        self.holders.row(at)?.process.as_ref()
    }

    /// Asks before the program of the row `at` is stopped, when it is one of the person's own.
    fn ask(&mut self, at: usize, tx: &mut Tx) -> News {
        self.at = at;
        let process = self.process(at).filter(|process| process.is_mine);
        let Some(process) = process.cloned() else {
            return News::Some;
        };
        if self.holders.is_stopping(&process) {
            return News::Some;
        }
        let force = self.holders.is_stubborn(&process);
        self.ask_about(process, force, tx);
        News::Some
    }

    fn ask_about(&mut self, process: Process, force: bool, tx: &mut Tx) {
        let question = Holders::question(&process, force);
        // The question first, what may be lost below it.
        let (first, about) = question
            .split_once("? ")
            .map_or((question.clone(), String::new()), |(first, about)| {
                (format!("{first}?"), about.to_owned())
            });
        let ask = Ask {
            words: first,
            about,
            yes: if force { "Force Stop" } else { "Stop" },
            for_good: true,
            is_red: false,
            since: tx.clock(),
        };
        ask.comes_up(KEY, tx);
        self.ask = Some((process, force, ask));
    }

    /// What has the keyboard while nothing is asked.
    fn home(&self) -> &'static str {
        if self.ports { FIELD } else { LIST }
    }

    fn stop(&mut self) -> News {
        if let Some((process, force, _)) = self.ask.take() {
            self.holders.stop(&process, force);
        }
        News::Some
    }

    /// The field that narrows down which ports are listed.
    fn field(&self, look: &Look, count: usize) -> El {
        let field = TextField::new(look, FIELD, &self.typed, "Filter by port")
            .hint("A port or a program…")
            .icon(&icons::SEARCH)
            .first()
            .follows(rows::lead(LIST, count, self.at))
            .el(
                |app: &mut App| app.field_in(|it: &mut Self| &mut it.typed),
                rows::on(|it: &mut Self, _, _| {
                    it.holders.ask(&it.typed.text);
                    it.at = 0;
                    News::Some
                }),
                |_: &mut App, _: &mut Tx| {},
            );
        let row = rune::row().w_full().px(18.0).pb(12.0);
        row.child(field.grow(1.0))
    }

    fn foot(&self, app: &App, narrow: bool) -> Vec<El> {
        let look = &app.look;
        if let Some((_, _, ask)) = &self.ask {
            let home = self.home();
            return ask::foot(
                look,
                KEY,
                ask,
                narrow,
                rows::on_and_back(home, |it: &mut Self, _, _| it.stop()),
                rows::on_and_back(home, |it: &mut Self, _, _| {
                    it.ask = None;
                    News::Some
                }),
            );
        }
        let said = self.holders.said().unwrap_or_default();
        vec![
            status(look, said),
            Button::new(look, "holders/again", "Refresh")
                .icon(&icons::REFRESH_CW)
                .help("Look again", vec!["Ctrl".into(), "R".into()])
                .on_press(rows::on(|it: &mut Self, _, _| {
                    it.holders.refresh();
                    News::Some
                }))
                .el(),
        ]
    }
}

impl Dialog for Users {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let count = self.holders.count();
        let field = self.ports.then(|| self.field(look, count));
        // Where there is a field, that has the keyboard.
        let list = match (count, self.ports) {
            (0, true) => rows::nothing_long(look, self.holders.empty_note()),
            (0, false) => {
                let why = rows::nothing_long(look, self.holders.empty_note());
                rows::nothing_alone(LIST, why)
            }
            (_, true) => rows(app, LIST, count, |_, _| TWO, one),
            (_, false) => rows_alone(app, LIST, count, self.at, |_, _| TWO, one),
        };
        Sheet::new(look, KEY, self.holders.title())
            .about(self.about.clone())
            .icon(&icons::PLUG)
            .width(620.0)
            .flush()
            .body(field.into_iter().chain([hairline(look), list]))
            .foot(self.foot(app, rows::wide(cx) < rows::NARROW))
            .el(rows::on(|it: &mut Self, _, _| ask::close(&mut it.ask)))
    }

    fn key(&mut self, _: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if event.key == Key::Escape && self.ask.take().is_some() {
            tx.focus(self.home(), false);
            return News::Some;
        }
        let count = self.holders.count();
        if step(&mut self.at, count, event, self.typed.text.is_empty()) {
            self.ask = None;
            rows::reveal(tx, LIST, self.at);
            return News::Some;
        }
        if event.is_command('r') {
            self.holders.refresh();
            return News::Some;
        }
        if rows::is_return(event, tx) {
            return match &self.ask {
                Some((.., ask)) => match ask.on_return(tx) {
                    Return::Unread => News::Some,
                    Return::Yes => self.stop(),
                    Return::No => ask::close(&mut self.ask),
                },
                None => self.ask(self.at, tx),
            };
        }
        News::None
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        let none = self.holders.count() == 0;
        if !self.holders.poll() {
            return News::None;
        }
        if none {
            rows::take_keyboard(tx, LIST);
        }
        self.at = self.at.min(self.holders.count().saturating_sub(1));
        if let Some(process) = self.holders.take_outlasted() {
            self.ask_about(process, true, tx);
        }
        tx.instant();
        News::Some
    }
}

fn one(app: &App, at: usize) -> El {
    let Some(it) = app.dialog_ref::<Users>() else {
        return rune::el();
    };
    let Some(Row {
        process,
        hold,
        port,
    }) = it.holders.row(at)
    else {
        return rune::el();
    };
    let look = &app.look;
    let here = at == it.at;
    let Inks {
        name: ink,
        more: faint,
        ..
    } = look.colors.inks(here);
    let name = process.as_ref().map_or_else(
        || "Another user's program".to_owned(),
        |process| process.name.clone(),
    );
    let about = [
        process.as_ref().map(|it| format!("PID {}", it.pid)),
        hold.as_ref().map(maia_find::holders::Hold::text),
        port.as_ref().map(maia_find::holders::Port::text),
    ];
    let about: Vec<String> = about.into_iter().flatten().collect();
    let mine = process.as_ref().is_some_and(|process| process.is_mine);
    let owner = match (process, port) {
        (Some(process), _) => process.owner.as_ref(),
        (None, port) => port.as_ref().and_then(|port| port.owner.as_ref()),
    };
    let owner = owner.filter(|_| !mine);
    let owner = owner.map(|name| maia_ui::badge(&look.in_row(here), name.clone(), faint));
    let number = port.as_ref().map(|port| {
        rune::row()
            .w(56.0)
            .child(line(port.number.to_string(), style::LABEL, ink))
    });
    let deed = process.as_ref().filter(|_| mine);
    let deed = deed.map(|process| stop(look, it, process, at, faint));
    row(look, TWO, here)
        .children(number)
        .child(two(
            line(name, style::TEXT, ink).truncate(),
            line(about.join(" · "), style::META, faint).truncate_middle(),
        ))
        .children(owner)
        .children(deed)
        .on_press(rows::on(move |it: &mut Users, _, _| {
            it.at = at;
            it.ask = None;
            News::Some
        }))
        .on_double_press(rows::on(move |it: &mut Users, _, tx| it.ask(at, tx)))
}

/// The button that stops `process`, or that it is being stopped.
fn stop(look: &Look, it: &Users, process: &Process, at: usize, ink: Color) -> El {
    if it.holders.is_stopping(process) {
        return spinner(look, 14.0, ink);
    }
    let label = if it.holders.is_stubborn(process) {
        "Force Stop"
    } else {
        "Stop"
    };
    // On the loud ground that macOS has under what is chosen a ground of its own would be lost.
    let on_row = &look.in_mac_row(at == it.at, true);
    let kind = if look.is_mac() && at == it.at {
        Kind::Plain
    } else {
        Kind::default()
    };
    Button::new(on_row, format!("holders/stop/{at}"), label)
        .kind(kind)
        .on_press(rows::on(move |it: &mut Users, _, tx| it.ask(at, tx)))
        .el()
        .label(format!("{label} {}", process.name))
}
