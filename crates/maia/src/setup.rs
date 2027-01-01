//! Maia on this computer: installing it, having it open folders and answer for files, its updates
//! and the file its settings are in.

mod daily;

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;

use maia_base::can;
use maia_config::{Command, Known, Settings};
use maia_desktop::editor::{self, Editor};
use maia_desktop::join;
use maia_desktop::update::{self, State, Updater, Went};
use maia_ui::icons;
use rune::{Pixels, Tx, WakeKey};

use crate::app::App;
use crate::ask::Ask;
use crate::engines::Surroundings;
use crate::options::Part;
use crate::start::{VERSION, chores};
use crate::tab::Moment;

/// When is looked whether the window was drawn.
const DRAWN: WakeKey = WakeKey::new(104);

/// The side of Maia's own sign in pixels, as it comes.
const MARK: u32 = 256;

/// What is said when folders could not be given to Maia, or back.
const FOLDERS: &str = "Couldn't change the default file manager";

/// How Maia stands to this computer. Reading it asks the disk and the bus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// How it stands to the desktop.
    pub desktop: join::Standing,
    /// The editor that is taken when none is set.
    pub editor: Option<String>,
    /// Whether there is curl, which pictures of authors come with.
    pub curl: bool,
}

/// What is known and under way of all this.
#[derive(Default)]
pub struct Setup {
    /// How Maia stands to this computer, once that was read.
    pub known: Option<Standing>,
    /// Whether something is being read or changed.
    busy: bool,
    pub(crate) updater: Option<Updater>,
    /// How far that was when the window was drawn last.
    seen: Option<State>,
    daily: daily::Daily,
    /// Maia's own sign, once it was read for something that shows it.
    pub mark: Option<Pixels>,
    /// Whether this window said that Maia is updated.
    pub said_updated: bool,
    /// Whether what is there of an update is still to be read, and whether the window was drawn.
    pub(crate) is_to_answer: bool,
    drawn: Cell<bool>,
    /// Whether what is there of an update was read, which another thread does.
    is_answered: bool,
    /// Why folders were not given to Maia, or back, when that was tried last.
    pub no_folders: Option<String>,
}

impl Setup {
    /// Whether the program that put this version in place can be told now that it runs.
    pub(crate) fn may_answer(&self) -> bool {
        self.is_to_answer && self.drawn.get()
    }

    /// Whether the window was drawn and that program may still not have been told.
    pub(crate) fn owes_answer(&self) -> bool {
        self.drawn.get() && !self.is_answered
    }

    /// How far looking for an update is.
    pub fn update(&self) -> State {
        self.updater.as_ref().map_or(State::Idle, Updater::state)
    }

    /// Whether looking for an update, or getting one, is further than when this was asked last. The
    /// window is drawn again only when something says that there is news.
    fn has_come_further(&mut self) -> bool {
        let now = self.updater.as_ref().map(Updater::state);
        let is_new = now != self.seen;
        self.seen = now;
        is_new
    }

    /// Whether a newer version takes the place of this one.
    pub fn replaces_itself(&self) -> bool {
        self.updater.as_ref().is_some_and(Updater::replaces_itself)
    }

    /// Whether it can be changed now.
    pub fn is_ready(&self) -> bool {
        !self.busy
    }
}

fn read(around: &Surroundings, app: &Arc<maia_desktop::mime::Catalogue>) -> Option<Standing> {
    let joined = chores::joined(around, around.program.clone()?, Arc::clone(app));
    Some(Standing {
        desktop: joined.map(|it| it.standing()).unwrap_or_default(),
        editor: Editor::find("", &editor::from_environment(), &around.tools).map(|it| it.label),
        curl: around.tools.have("curl"),
    })
}

impl App {
    /// Reads how Maia stands to this computer, in the background.
    pub fn look_at_setup(&mut self) {
        if self.setup.busy {
            return;
        }
        self.setup.busy = true;
        let (around, catalogue) = self.own();
        self.later(
            move || read(&around, &catalogue),
            |app, known, _| {
                app.setup.busy = false;
                app.setup.known = known;
                app.tell_shown(true);
            },
        );
    }

    /// Reads Maia's own sign.
    pub fn look_at_mark(&mut self) {
        if self.setup.mark.is_none() {
            self.later(
                || maia_media::picture::decode(maia_desktop::program::ICON, MARK),
                |app, sign, _| {
                    app.setup.mark = sign.map(|sign| crate::git::pixels(&sign.pixels));
                },
            );
        }
    }

    fn own(&self) -> (Surroundings, Arc<maia_desktop::mime::Catalogue>) {
        (
            self.engines.around.clone(),
            Arc::clone(&self.engines.catalogue),
        )
    }

    /// Changes something about it in the background and says how that went. `failed` is what
    /// could not be done.
    fn set_up(
        &mut self,
        failed: &'static str,
        work: impl FnOnce(&chores::Joined) -> Result<String, String> + Send + 'static,
    ) {
        if self.setup.busy {
            self.notices.say("Still at work on the last change");
            return;
        }
        self.setup.busy = true;
        self.setup.no_folders = None;
        let (around, catalogue) = self.own();
        self.write_then(
            "Setting up Maia".to_owned(),
            move || {
                let maia = around.program.clone();
                let joined =
                    maia.and_then(|maia| chores::joined(&around, maia, Arc::clone(&catalogue)));
                let Some(joined) = joined else {
                    return (Err("Maia can't tell where it is".into()), None);
                };
                (work(&joined), read(&around, &catalogue))
            },
            move |app, (went, known), _| {
                app.setup.busy = false;
                app.setup.known = known;
                match went {
                    Ok(words) => app.notices.say(words),
                    Err(words) => {
                        let words = format!("{failed}: {words}");
                        app.setup.no_folders = (failed == FOLDERS).then(|| words.clone());
                        app.notices.complain(words);
                    }
                }
            },
        );
    }

    /// Has folders open in Maia, or in what opened them before.
    pub fn open_folders_here(&mut self, on: bool) {
        self.set_up(FOLDERS, move |maia| maia.open_folders(on));
    }

    /// Has Maia ask which file to open or save for other programs, or gives that back.
    pub fn ask_for_files(&mut self, on: bool) {
        self.set_up("Couldn't change who asks for files", move |maia| {
            maia.ask_for_files(on)
        });
    }

    /// The one that looks for updates. It is made when it is first asked for one.
    pub(crate) fn updater(&mut self) -> Option<Updater> {
        if self.setup.updater.is_none() {
            let around = &self.engines.around;
            self.setup.updater = Some(Updater::new(
                around.program.clone()?,
                VERSION,
                &around.folders.home,
                &around.ours,
                around.tools.clone(),
                self.engines.bell.wake(),
            ));
        }
        self.setup.updater.clone()
    }

    /// Does what comes next about an update: looks for one, gets it, starts it.
    pub fn next_update(&mut self, tx: &mut Tx) {
        let Some(updater) = self.updater() else {
            self.notices.complain("Maia can't tell where it is");
            return;
        };
        match updater.state() {
            State::Available(release) => {
                let held = self.engines.writes.begin_long("Updating Maia".to_owned());
                updater.install(release, held);
            }
            State::Ready(_) => {
                self.start_after(updater);
                self.run(Command::Quit, tx);
            }
            State::Idle | State::Latest | State::Failed(_) | State::NoWrite(_) => updater.check(),
            State::Checking | State::Downloading(_) | State::Installing(_) => {}
        }
    }

    /// The window was drawn. That Maia runs is only known then.
    pub fn is_drawn(&self) {
        self.setup.drawn.set(true);
    }

    /// Answers the program that put this version in place, once the window was drawn: it takes the
    /// version before away then, and that one has to come back where no window can be opened.
    pub(crate) fn poll_answer(&mut self, tx: &mut Tx) {
        if self.setup.may_answer() {
            self.setup.is_to_answer = false;
            self.tell_of_update();
        } else if self.setup.is_to_answer && can::UPDATE_ON_LEAVING {
            // A window that nobody touches may have no other reason to look again.
            tx.wake_at_key(DRAWN, tx.clock() + 0.5);
        }
    }

    /// The same for a window that is closed before that thread came to it. One that was never drawn
    /// does not answer: macOS has even a covered one drawn, so something is wrong with this version.
    pub(crate) fn answer_on_leaving(&mut self) {
        if can::UPDATE_ON_LEAVING && self.setup.owes_answer() {
            self.setup.is_answered = true;
            // Nobody is there to be told.
            let _ = update::outcome(&self.engines.around.ours, VERSION);
        }
    }

    /// Says how an update went that was put in place while no Maia ran.
    fn tell_of_update(&mut self) {
        if !can::UPDATE_ON_LEAVING {
            self.setup.is_answered = true;
            return;
        }
        let ours = self.engines.around.ours.clone();
        self.later(
            move || update::outcome(&ours, VERSION),
            |app, went, _| {
                app.setup.is_answered = true;
                app.take_outcome(went);
            },
        );
    }

    fn take_outcome(&mut self, went: Option<Went>) {
        match went {
            Some(Went::Well(number)) => self.say_updated(&number),
            Some(Went::Badly(why)) => self.notices.complain(why),
            Some(Went::Waits) => {
                self.notices
                    .say("An update waits for Maia to close. Close it, and the new one opens");
                let ours = self.engines.around.ours.clone();
                let at_last = move || update::outcome_at_last(&ours, VERSION);
                let answer = self.engines.long_errand(at_last);
                self.when(answer, |app, went, _| app.take_outcome(went));
            }
            None => {}
        }
    }

    fn settings_file(&self) -> PathBuf {
        self.engines.around.config.join(Settings::FILE)
    }

    pub(super) fn run_setup(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::Install => self.set_up("Install failed", join::Joined::install),
            Command::Uninstall => self.show_over(
                Ask::new(
                    &icons::TRASH_2,
                    "Uninstall Maia?",
                    "Takes Maia out of ~/.local/bin and the applications, and gives folders back to what opened them before. Your settings stay.",
                )
                .danger()
                .answer("Uninstall", |app, _| {
                    app.set_up("Uninstall failed", join::Joined::uninstall);
                }),
            ),
            Command::SetDefault => self.open_folders_here(true),
            Command::CheckUpdates => {
                if matches!(self.setup.update(), State::Idle | State::Latest | State::Failed(_)) {
                    self.next_update(tx);
                }
                self.show_options(Part::System, tx);
            }
            Command::UpdateMaia => self.update_maia(tx),
            Command::OpenConfig => {
                let (file, settings) = (self.settings_file(), self.settings.clone());
                let folder = self.engines.around.config.clone();
                self.later(
                    move || {
                        if file.exists() {
                            return Ok(file);
                        }
                        Known::load(&folder)
                            .write(&folder, &settings, |all| all)
                            .map(|_| file)
                    },
                    |app, file, _| match file {
                        Ok(file) => app.open_files(vec![file]),
                        Err(error) => app.notices.complain(format!(
                            "The settings couldn't be written: {}",
                            maia_base::say::error(&error)
                        )),
                    },
                );
            }
            Command::RevealConfig => {
                let folder = self.engines.around.config.clone();
                self.later(
                    move || std::fs::create_dir_all(&folder).map(|()| folder),
                    |app, folder, _| match folder {
                        Ok(folder) => {
                            let panel = app.panels.active();
                            app.new_tab(panel, Moment::new(folder), true);
                        }
                        Err(error) => app.notices.complain(format!(
                            "The folder couldn't be made: {}",
                            maia_base::say::error(&error)
                        )),
                    },
                );
            }
            Command::ResetConfig => self.show_over(
                Ask::new(
                    &icons::ROTATE_CCW,
                    "Reset all options and keys?",
                    "Everything in Options goes back to how it came, your own actions and keys too. The settings of now are kept in config.json.bak.",
                )
                .danger()
                .answer("Reset", |app, _| app.reset_settings()),
            ),
            _ => return false,
        }
        true
    }

    /// Puts every setting back, once those of now are kept in a file.
    fn reset_settings(&mut self) {
        let (file, now) = (self.settings_file(), self.settings.clone());
        let kept = file.with_extension("json.bak");
        self.write_then(
            "Keeping the settings".to_owned(),
            move || maia_base::files::save_json(&kept, &now),
            |app, kept, _| match kept {
                Ok(()) => {
                    app.settings = Settings::default();
                    app.keep_settings();
                    app.notices
                        .say("Settings are reset. The ones before are in config.json.bak");
                }
                // What can't be had back is not thrown away.
                Err(error) => app.notices.complain(format!(
                    "Nothing was reset, since the settings of now couldn't be kept: {}",
                    maia_base::say::error(&error)
                )),
            },
        );
    }
}
