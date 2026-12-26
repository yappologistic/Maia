//! Servers, phones and cameras: opening them, answering what they ask, and closing them.

use std::sync::mpsc::{Receiver, Sender, channel};

use maia_desktop::network::{Failure, Login, Opened, Place, Question, label};
use maia_ui::{Item, icons};
use rune::Tx;

use super::connect::Connect;
use crate::app::App;
use crate::panels::Id;
use crate::popup::Lines;
use crate::tab::Moment;

/// A share or a device that is being opened.
pub(super) struct Joining {
    address: String,
    /// What is written on it.
    name: String,
    /// The panel it opens in, and whether in a tab of its own.
    panel: Id,
    aside: bool,
    done: Receiver<Result<Opened, Failure>>,
    questions: Receiver<Asked>,
    /// What waits for an answer now.
    asked: Option<Asked>,
}

/// A question, and where its answer goes. The thread that asked waits until this is gone.
struct Asked {
    question: Question,
    answer: Sender<usize>,
}

impl App {
    /// Whether the place at `address` is being opened or closed.
    pub fn is_joining(&self, address: &str) -> bool {
        let mut all = self.places.joining.iter();
        all.any(|it| it.address == address) || self.places.leaving.iter().any(|it| it == address)
    }

    /// Opens the share or the device at `address` and goes there; `aside` in a tab of its own.
    pub fn connect(&mut self, address: String, login: Login, aside: bool) {
        if self.is_joining(&address) {
            return;
        }
        let mut known = self.places.seen.places.iter();
        let known = known.find(|place| place.address == address);
        let name = known.map_or_else(|| label(&address), |place| place.name.clone());
        let (network, wake) = (self.engines.network.clone(), self.engines.bell.wake());
        let (ask, questions) = channel();
        let to = address.clone();
        let done = self.engines.long_errand(move || {
            network.open(&to, &login, &|question| {
                let (answer, chosen) = channel();
                let question = question.clone();
                ask.send(Asked { question, answer }).ok()?;
                wake.wake();
                chosen.recv().ok()
            })
        });
        self.places.joining.push(Joining {
            address,
            name,
            panel: self.panels.active(),
            aside,
            done,
            questions,
            asked: None,
        });
    }

    /// Nobody waits for the place at `address` any more.
    pub(super) fn give_up(&mut self, address: &str) {
        self.places.joining.retain(|it| it.address != address);
    }

    /// What the server at `address` asks.
    pub(super) fn question_of(&self, address: &str) -> Option<&Question> {
        let mut all = self.places.joining.iter();
        let joining = all.find(|it| it.address == address)?;
        joining.asked.as_ref().map(|asked| &asked.question)
    }

    /// Answers it with its choice `at`.
    pub(super) fn answer_server(&mut self, address: &str, at: usize) {
        let mut all = self.places.joining.iter_mut();
        let joining = all.find(|it| it.address == address);
        if let Some(asked) = joining.and_then(|it| it.asked.take()) {
            // When nobody waits any more there is nothing to answer.
            let _ = asked.answer.send(at);
        }
    }

    /// Takes in what became of what is being opened.
    pub(super) fn poll_joining(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        let mut done = Vec::new();
        let mut ask = None;
        // The server waits while the person is at another dialog.
        let can_ask = |it: &Joining| self.dialog.is_none() || Connect::is_for(self, &it.address);
        let can_ask: Vec<bool> = self.places.joining.iter().map(can_ask).collect();
        let mut can_ask = can_ask.into_iter();
        self.places.joining.retain_mut(|it| {
            if can_ask.next() == Some(true)
                && let Ok(asked) = it.questions.try_recv()
            {
                it.asked = Some(asked);
                ask = Some(it.address.clone());
                changed = true;
            }
            match it.done.try_recv() {
                Ok(result) => {
                    let (address, name) = (
                        std::mem::take(&mut it.address),
                        std::mem::take(&mut it.name),
                    );
                    done.push((address, name, it.panel, it.aside, result));
                    false
                }
                Err(why) => why == std::sync::mpsc::TryRecvError::Empty,
            }
        });
        if let Some(address) = ask
            && !Connect::is_for(self, &address)
        {
            self.show(Connect::trying(&address));
        }
        for (address, name, panel, aside, result) in done {
            changed = true;
            self.joined(&address, &name, (panel, aside), result, tx);
        }
        changed
    }

    fn joined(
        &mut self,
        address: &str,
        name: &str,
        (panel, aside): (Id, bool),
        result: Result<Opened, Failure>,
        tx: &mut Tx,
    ) {
        let here = Connect::is_for(self, address);
        self.engines.devices.look_again();
        match result {
            Ok(opened) => {
                if maia_desktop::network::is_address(address) {
                    self.saved.note_server(address);
                    self.keep_saved();
                }
                if here {
                    self.close_dialog();
                }
                match opened.advice {
                    Some(advice) => self.notices.say(advice),
                    None => self.notices.say(format!("Connected to {name}")),
                }
                let to = Moment::new(opened.folder);
                if aside {
                    self.new_tab(panel, to, true);
                } else {
                    self.go(panel, to);
                }
            }
            Err(Failure::Cancelled) if here => self.close_dialog(),
            Err(Failure::Cancelled) => {}
            Err(why) if here => {
                let is_login = why == Failure::Login;
                self.in_dialog::<Connect>(|it, _| it.refused(why.to_string()));
                if is_login {
                    tx.focus_when_shown(Connect::USER, true);
                }
            }
            // There is a place to give a name and a password.
            Err(Failure::Login) => {
                self.show_next(Connect::closed_to_us(address));
                tx.focus_when_shown(Connect::USER, true);
            }
            Err(why) => {
                let words = format!("Couldn’t connect to {name}: {why}");
                self.notices.complain(words);
            }
        }
    }

    /// Closes a share or a device. Tabs that are in it go to the drives first, since what is
    /// open in it keeps it.
    pub fn disconnect(&mut self, of: &Place) {
        if self.is_joining(&of.address) {
            return;
        }
        if let Some(folder) = &of.folder {
            self.leave(std::slice::from_ref(folder));
        }
        self.places.leaving.push(of.address.clone());
        let (network, place) = (self.engines.network.clone(), of.clone());
        self.later(
            move || {
                let result = network.close(&place);
                (place, result)
            },
            |app, (place, result), _| {
                app.places.leaving.retain(|it| *it != place.address);
                app.engines.devices.look_again();
                let name = &place.name;
                match result {
                    Ok(()) => app.notices.say(format!("Disconnected {name}")),
                    Err(why) => app
                        .notices
                        .complain(format!("Couldn’t disconnect {name}: {why}")),
                }
            },
        );
    }

    /// The share or the device whose folder is `path`.
    pub fn share_at(&self, path: &std::path::Path) -> Option<&Place> {
        let mut all = self.places.seen.places.iter();
        all.find(|place| place.folder.as_deref() == Some(path))
    }

    /// Adds what can be done with a share or a device to `lines`.
    pub fn share_deeds(&self, of: &Place, lines: &mut Lines) {
        let busy = self.is_joining(&of.address);
        let place = of.clone();
        if of.is_mounted {
            let item = Item::act("Disconnect").signed(Some(&icons::UNPLUG));
            lines.line(item.off_when(busy), move |app, _| app.disconnect(&place));
        } else {
            let item = Item::act("Connect").signed(Some(&icons::PLUG));
            lines.line(item.off_when(busy), move |app, _| {
                app.connect(place.address.clone(), Login::default(), false);
            });
        }
        if maia_desktop::network::is_address(&of.address) {
            let address = of.address.clone();
            let item = Item::act("Copy Address").signed(Some(&icons::CLIPBOARD_COPY));
            lines.line(item, move |app, tx| {
                tx.copy(address.clone());
                app.notices.say("Copied");
            });
        }
    }
}
