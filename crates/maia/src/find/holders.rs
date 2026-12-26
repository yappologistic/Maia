//! What's Using: the programs that have a file open or listen on a port, and stopping them.

use maia_find::holders::{Holders, Process, Row, What};
use maia_ui::{Button, Dialog as Sheet, TextField, hairline, icons, line, spinner, style, words};
use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};

use super::ask::{self, Ask};
use super::rows::{self, TWO, inks, row, rows, rows_alone, status, step};
use crate::app::App;
use crate::dialog::{Dialog, News};

const LIST: &str = "holders/list";
const FIELD: &str = "holders/field";
/// The rows the sheet has room for before it scrolls.
const SHOWN: usize = 8;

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
    fn ask(&mut self, at: usize, now: f64) -> News {
        self.at = at;
        let process = self.process(at).filter(|process| process.is_mine());
        let Some(process) = process.cloned() else {
            return News::Some;
        };
        if self.holders.is_stopping(&process) {
            return News::Some;
        }
        let force = self.holders.is_stubborn(&process);
        self.ask_about(process, force, now);
        News::Some
    }

    fn ask_about(&mut self, process: Process, force: bool, now: f64) {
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
            since: now,
        };
        self.ask = Some((process, force, ask));
    }

    fn stop(&mut self) -> News {
        if let Some((process, force, _)) = self.ask.take() {
            self.holders.stop(&process, force);
        }
        News::Some
    }

    fn foot(&self, app: &App, narrow: bool) -> Vec<El> {
        let look = &app.look;
        if let Some((_, _, ask)) = &self.ask {
            let home = if self.ports { FIELD } else { LIST };
            return ask::foot(
                look,
                "holders",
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
        let field = self.ports.then(|| {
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
            rune::row()
                .w_full()
                .px(18.0)
                .pb(12.0)
                .child(field.grow(1.0))
        });
        let list = if count == 0 {
            let note = words(self.holders.empty_note(), style::TEXT, look.colors.quiet)
                .max_w(420.0)
                .align(rune::Align::Center);
            let note = rune::row().w_full().px(24.0).py(36.0).center().child(note);
            if self.ports {
                note
            } else {
                rows::nothing_alone(LIST, note)
            }
        } else if self.ports {
            rows(LIST, count, |_, _| TWO, one)
        } else {
            rows_alone(LIST, count, self.at, |_, _| TWO, one)
        };
        let list = rune::col()
            .w_full()
            .shrink()
            .min_h(0.0)
            .h(rows::high(count.clamp(2, SHOWN), TWO))
            .child(list);
        Sheet::new(look, "holders", self.holders.title())
            .about(self.about.clone())
            .icon(&icons::PLUG)
            .width(620.0)
            .flush()
            .body(field.into_iter().chain([hairline(look), list]))
            .foot(self.foot(app, rows::wide(cx) < rows::NARROW))
            .el(rows::on(|it: &mut Self, _, _| match it.ask.take() {
                Some(_) => News::Some,
                None => News::Close,
            }))
    }

    fn key(&mut self, _: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if event.key == Key::Escape && self.ask.take().is_some() {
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
                Some((.., ask)) if ask.is_unread(tx) => News::Some,
                Some(_) => self.stop(),
                None => self.ask(self.at, tx.clock()),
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
            self.ask_about(process, true, tx.clock());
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
    let (ink, faint) = inks(look, here);
    let name = process.as_ref().map_or_else(
        || "Another user's program".to_owned(),
        |process| process.name.clone(),
    );
    let mut about = Vec::new();
    about.extend(
        process
            .as_ref()
            .map(|process| format!("PID {}", process.pid)),
    );
    about.extend(hold.as_ref().map(maia_find::holders::Hold::text));
    about.extend(port.as_ref().map(maia_find::holders::Port::text));
    let mine = process.as_ref().is_some_and(Process::is_mine);
    let uid = process
        .as_ref()
        .map(|process| process.uid)
        .or(port.as_ref().map(|port| port.uid));
    let owner = uid.filter(|_| !mine).map(|uid| {
        let name = maia_fs::people::name(maia_fs::people::users(), uid);
        maia_ui::badge(look, name, faint)
    });
    let number = port.as_ref().map(|port| {
        rune::row()
            .w(56.0)
            .child(line(port.number.to_string(), style::LABEL, ink))
    });
    let deed = process.as_ref().filter(|_| mine).map(|process| {
        if it.holders.is_stopping(process) {
            return spinner(look, 14.0, faint);
        }
        let label = if it.holders.is_stubborn(process) {
            "Force Stop"
        } else {
            "Stop"
        };
        Button::new(look, format!("holders/stop/{at}"), label)
            .on_press(rows::on(move |it: &mut Users, _, tx| {
                it.ask(at, tx.clock())
            }))
            .el()
            .label(format!("{label} {}", process.name))
    });
    let about = about.join(" · ");
    row(look, TWO, here)
        .children(number)
        .child(
            rune::col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(line(name, style::TEXT, ink).truncate())
                .child(line(about, style::META, faint).truncate_middle()),
        )
        .children(owner)
        .children(deed)
        .on_press(rows::on(move |it: &mut Users, _, _| {
            it.at = at;
            it.ask = None;
            News::Some
        }))
        .on_double_press(rows::on(move |it: &mut Users, _, tx| {
            it.ask(at, tx.clock())
        }))
}
