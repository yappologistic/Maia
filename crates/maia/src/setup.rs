//! Maia on this computer: installing it, having it open folders and answer for files, its updates
//! and the file its settings are in.

use std::path::PathBuf;
use std::sync::Arc;

use maia_config::{Command, Known, Settings};
use maia_desktop::editor::{self, Editor};
use maia_desktop::update::{State, Updater};
use maia_ui::icons;
use rune::{Pixels, Tx};

use crate::app::App;
use crate::ask::Ask;
use crate::engines::Surroundings;
use crate::options::Part;
use crate::start::{VERSION, chores};
use crate::tab::Moment;

/// The side of Maia's own sign in pixels, as it comes.
const MARK: u32 = 256;

/// How Maia stands to this computer. Reading it asks the disk and the bus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// Whether the program that runs is the installed one.
    pub installed: bool,
    /// Whether folders open in it.
    pub default: bool,
    /// Whether it asks which file to open or save for other programs.
    pub picker: bool,
    /// What the desktop lacks for that.
    pub missing: Option<&'static str>,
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
    updater: Option<Updater>,
    /// Maia's own sign, once it was read for something that shows it.
    pub mark: Option<Pixels>,
}

impl Setup {
    /// How far looking for an update is.
    pub fn update(&self) -> State {
        self.updater.as_ref().map_or(State::Idle, Updater::state)
    }

    /// Whether it can be changed now.
    pub fn is_ready(&self) -> bool {
        !self.busy
    }
}

fn read(around: &Surroundings, app: &Arc<maia_desktop::mime::Catalogue>) -> Option<Standing> {
    let installer = chores::installer(around, around.program.clone()?, Arc::clone(app));
    let routing = chores::routing(around);
    Some(Standing {
        installed: installer.is_installed(),
        default: installer.is_default(),
        picker: routing.is_on(),
        missing: routing.missing(),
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
            },
        );
    }

    /// Reads Maia's own sign.
    pub fn look_at_mark(&mut self) {
        if self.setup.mark.is_none() {
            self.later(
                || maia_media::picture::decode(maia_desktop::install::ICON, MARK),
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
        work: impl FnOnce(&chores::Installer, &chores::Routing) -> Result<String, String>
        + Send
        + 'static,
    ) {
        if self.setup.busy {
            self.notices.say("Still at work on the last change");
            return;
        }
        self.setup.busy = true;
        let (around, catalogue) = self.own();
        self.later(
            move || {
                let Some(maia) = around.program.clone() else {
                    return (Err("Maia can't tell where it is".into()), None);
                };
                let installer = chores::installer(&around, maia, Arc::clone(&catalogue));
                let went = work(&installer, &chores::routing(&around));
                (went, read(&around, &catalogue))
            },
            move |app, (went, known), _| {
                app.setup.busy = false;
                app.setup.known = known;
                match went {
                    Ok(words) => app.notices.say(words),
                    Err(words) => app.notices.complain(format!("{failed}: {words}")),
                }
            },
        );
    }

    /// Has folders open in Maia, or in what opened them before.
    pub fn open_folders_here(&mut self, on: bool) {
        self.set_up(
            "Couldn't change the default file manager",
            move |installer, _| {
                if on {
                    installer.set_default()
                } else {
                    installer.unset_default()
                }
            },
        );
    }

    /// Has Maia ask which file to open or save for other programs, or gives that back.
    pub fn ask_for_files(&mut self, on: bool) {
        self.set_up(
            "Couldn't change who asks for files",
            move |installer, routing| {
                let maia = installer.starts();
                let set = routing.set(on.then_some(maia.as_path()));
                set.map(Into::into)
                    .map_err(|error| maia_base::say::error(&error))
            },
        );
    }

    /// The one that looks for updates, which nothing starts before it is asked for.
    fn updater(&mut self) -> Option<Updater> {
        if self.setup.updater.is_none() {
            let around = &self.engines.around;
            self.setup.updater = Some(Updater::new(
                around.program.clone()?,
                VERSION,
                &around.folders.home,
                &around.cache.join("maia"),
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
            State::Available(release) => updater.install(release),
            State::Ready(_) => match updater.start_again() {
                Ok(()) => self.run(Command::Quit, tx),
                Err(words) => self
                    .notices
                    .complain(format!("Maia couldn't be started again: {words}")),
            },
            State::Idle | State::Latest | State::Failed(_) | State::NoWrite(_) => updater.check(),
            State::Checking | State::Downloading(_) | State::Installing(_) => {}
        }
    }

    fn settings_file(&self) -> PathBuf {
        self.engines.around.config.join(Settings::FILE)
    }

    pub(super) fn run_setup(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::Install => self.set_up("Install failed", |maia, _| maia.install()),
            Command::Uninstall => self.show_over(
                Ask::new(
                    &icons::TRASH_2,
                    "Uninstall Maia?",
                    "Takes Maia out of ~/.local/bin and the applications, and gives folders back to what opened them before. Your settings stay.",
                )
                .danger()
                .answer("Uninstall", |app, _| {
                    app.set_up("Uninstall failed", |maia, _| maia.uninstall());
                }),
            ),
            Command::SetDefault => self.open_folders_here(true),
            Command::CheckUpdates => {
                if matches!(self.setup.update(), State::Idle | State::Latest | State::Failed(_)) {
                    self.next_update(tx);
                }
                self.show_options(Part::System, tx);
            }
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
        self.later(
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
