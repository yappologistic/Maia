//! The whole window without a display: what a person does is done to it, and what is looked at is
//! what is on screen and on the disk.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};

use maia_base::tool::Tools;
use maia_config::Command;
use maia_desktop::place::{Display, Folders, Kernel, Session};
use maia_desktop::program::Program;
use maia_testkit::TempFolder;
use rune::{Env, Key, KeyEvent, Mods, PointerButton, Runtime};

use crate::app::App;
use crate::engines::Surroundings;
use crate::jobs::Asked;

mod astray;
mod bars;
mod commands;
mod drives;
mod edit;
mod files;
mod find;
mod finders;
mod git;
mod held;
mod hints;
mod inspect;
mod instant;
mod kept;
mod lists;
mod meant;
mod menus;
mod options;
mod palette;
mod panels;
mod places;
mod servers;
mod side;
mod start;
mod terminal;
mod text;
mod viewer;
mod views;
mod waits;
mod welcome;
mod window;

const FRAME: f64 = 1.0 / 60.0;

/// A window on a made-up home folder, with nothing of the computer it runs on.
pub(crate) struct Stage {
    pub window: Runtime<App>,
    pub folder: TempFolder,
    /// What programs put on for each other.
    pub board: rune::clipboard::MemoryClipboard,
}

/// Keeps what is written from the disk for as long as the answer lives.
pub fn slow_disk(stage: &mut Stage) -> Vec<Sender<()>> {
    let hold = |_| {
        let (gate, opens) = channel::<()>();
        stage.app().engines.writers.run(move || {
            let _ = opens.recv();
        });
        gate
    };
    (0..64).map(hold).collect()
}

impl Stage {
    /// A window on a home folder that has `files`; those that end in a slash are folders.
    pub fn new(files: &[&str]) -> Self {
        Self::sized((1000.0, 700.0), files)
    }

    pub fn sized(size: (f32, f32), files: &[&str]) -> Self {
        Self::with(size, files, |around, home| App::open(around, &[home]))
    }

    /// The same, after `prepare` has put more in the folder that everything is in.
    pub fn prepared(size: (f32, f32), files: &[&str], prepare: impl FnOnce(&Path)) -> Self {
        Self::with(size, files, |around, home| {
            prepare(home.parent().unwrap());
            App::open(around, &[home])
        })
    }

    /// One that `open` makes in the home folder it is given.
    pub fn with(
        size: (f32, f32),
        files: &[&str],
        open: impl FnOnce(Surroundings, PathBuf) -> App,
    ) -> Self {
        let folder = TempFolder::new();
        let at = |name: &str| folder.path().join(name);
        for name in [
            "home", "tools", "config", "data", "state", "trash", "kernel",
        ] {
            std::fs::create_dir(at(name)).unwrap();
        }
        for file in files {
            let path = at("home").join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            if file.ends_with('/') {
                std::fs::create_dir_all(path).unwrap();
            } else {
                std::fs::write(path, *file).unwrap();
            }
        }
        let home = at("home");
        let around = Surroundings {
            folders: Folders {
                config: home.join(".config"),
                config_dirs: Vec::new(),
                data: home.join(".local/share"),
                data_dirs: Vec::new(),
                state: home.join(".local/state"),
                bin: home.join(".local/bin"),
                runtime: None,
                home: home.clone(),
            },
            session: Session {
                bus: None,
                system_bus: String::new(),
                desktops: Vec::new(),
                display: Display::None,
                display_name: String::new(),
                terminal: None,
                languages: Vec::new(),
            },
            kernel: Kernel::stand_in(&at("kernel")),
            tools: Tools::stand_ins(&at("tools")),
            shell: maia_term::Program::new("/bin/sh"),
            trash: at("trash"),
            bin: maia_ops::Trash::at(&at("trash"), &[]),
            cache: home.join(".cache"),
            ours: home.join(".cache/maia"),
            thumbnails: home.join(".cache/thumbnails"),
            config: at("config"),
            data: at("data"),
            state: at("state"),
            system: at("system"),
            program: Some(Program {
                file: at("tools/maia"),
                image: None,
                search: Vec::new(),
            }),
        };
        let app = open(around, home);
        let window = crate::dressed(rune::App::new(crate::spec(|| {
            panic!("the state is given below")
        })))
        .with_state(app)
        .headless_runtime(size, Env::new(false, 1.0));
        let board = rune::clipboard::memory();
        let mut stage = Self {
            window,
            folder,
            board,
        };
        stage.window.use_clipboard(&stage.board);
        stage.rest();
        stage
    }

    /// Puts a program called `name` where Maia looks for programs.
    pub fn tool(&self, name: &str, script: &str) {
        maia_testkit::stand_in(&self.folder.path().join("tools"), name, script);
    }

    /// Lets the window use these programs of the computer. False when one is not there: then
    /// there is nothing to test.
    pub fn lend(&self, tools: &[&str]) -> bool {
        let there = self.folder.path().join("tools");
        tools.iter().all(|tool| maia_testkit::lend(&there, tool))
    }

    /// Makes an application that opens files of `kind` and writes what it was given to the
    /// returned file.
    pub fn application(&self, id: &str, name: &str, kind: &str) -> PathBuf {
        let out = self.folder.path().join(format!("{id}.out"));
        let script = format!(
            "printf '%s\\n' \"$@\" > '{0}.part'\nmv '{0}.part' '{0}'",
            out.display()
        );
        let script = maia_testkit::stand_in(&self.folder.path().join("tools"), id, &script);
        let folder = self.path(".local/share/applications");
        std::fs::create_dir_all(&folder).unwrap();
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec={} %F\nMimeType={kind};\n",
            script.display()
        );
        std::fs::write(folder.join(format!("{id}.desktop")), entry).unwrap();
        out
    }

    /// What was written to `path` by a program that was started, once it is there.
    pub fn written(&mut self, path: &Path) -> String {
        for _ in 0..1_000 {
            self.window.frame(FRAME);
            if let Ok(text) = std::fs::read_to_string(path) {
                return text;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("nothing was written to {}", path.display());
    }

    /// Chooses these in the list in front.
    pub fn select(&mut self, names: &[&str]) {
        let tab = self.window.state.tab_mut();
        let view = std::sync::Arc::clone(&tab.view);
        tab.choice.clear();
        let is_meant = |id: &u32| {
            let item = tab.item(*id);
            item.is_some_and(|item| names.contains(&item.text().as_ref()))
        };
        let places: Vec<usize> = (0..view.items.len())
            .filter(|at| view.items.get(*at).is_some_and(is_meant))
            .collect();
        assert_eq!(places.len(), names.len(), "{names:?} are not all listed");
        for at in places {
            tab.choice.add(&view, at..at + 1);
            tab.choice.cursor = view.items.get(at).copied();
        }
    }

    /// The text that was copied last.
    pub fn copied(&self) -> String {
        let text = self.board.text();
        text.map(|text| text.to_string()).unwrap_or_default()
    }

    pub fn app(&mut self) -> &mut App {
        &mut self.window.state
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join("home").join(name)
    }

    pub fn is(&self, name: &str) -> bool {
        self.path(name).symlink_metadata().is_ok()
    }

    /// Goes to a folder of the home folder.
    fn go(&mut self, name: &str) {
        let to = crate::tab::Moment::new(self.path(name));
        let id = self.app().panels.active();
        self.app().go(id, to);
        self.rest();
    }

    /// Waits until lists are read and changes to files are over, and draws until nothing moves.
    pub fn rest(&mut self) {
        let (mut moves, mut rested) = (true, 0);
        for _ in 0..2_000 {
            self.window.update(|app, _| app.settle());
            moves = self.window.frame(FRAME);
            let app = &self.window.state;
            let open = app.dialog.as_deref();
            let is_busy = app.views.is_busy() || open.is_some_and(crate::dialog::Dialog::is_busy);
            // Behind a paused job, or one with an open question, others wait.
            let stands = app.jobs.running.iter().any(|it| {
                let asked = &it.asked;
                it.job.is_paused() || matches!(asked, Asked::Left(_) | Asked::Waits(_))
            });
            let is_busy = is_busy || app.git.is_changing();
            let over = open.is_some() || stands || app.jobs.running.is_empty();
            if !moves
                && over
                && !is_busy
                && !app.inspect_reads()
                && !app.sidebar.is_looking()
                && app.later.is_empty()
                && app.launching.is_empty()
                && app.engines.writes.is_empty()
                && app.name_next.is_none()
            {
                // Twice in a row: what was changed on the disk can be on its way here.
                rested += 1;
                if rested == 2 {
                    return;
                }
            } else {
                rested = 0;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let app = &self.window.state;
        panic!(
            "it never comes to rest: moves {moves}, {} jobs, waits to name {:?}",
            app.jobs.running.len(),
            app.name_next
        );
    }

    /// Draws until it is so, for what works out of sight.
    pub fn comes_to(&mut self, what: &str, is: impl Fn(&mut Self) -> bool) {
        // Only what never comes takes this long, however busy the computer is.
        let end = std::time::Instant::now() + std::time::Duration::from_mins(1);
        while std::time::Instant::now() < end {
            self.window.frame(FRAME);
            if is(self) {
                return self.rest();
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let elements = self.window.elements();
        let words: Vec<_> = elements.into_iter().filter_map(|el| el.text).collect();
        panic!("it never comes to this: {what}\non screen: {words:?}");
    }

    /// Waits until these words are on screen.
    pub fn sees(&mut self, words: &str) {
        self.comes_to(words, |stage| stage.shows(words));
    }

    /// Lets more than a second go by, in which a person can read what is asked.
    pub fn pause(&mut self) {
        for _ in 0..12 {
            self.window.frame(0.1);
        }
        self.rest();
    }

    pub fn run(&mut self, command: Command) {
        self.window.update(|app, tx| app.run(command, tx));
        self.rest();
    }

    /// Presses a key as it is written in the settings: `ctrl shift n`, `down`, `x`.
    pub fn press(&mut self, keys: &str) {
        self.strike(keys);
        self.rest();
    }

    /// The same without waiting for anything, for keys that belong together: rest is as long as
    /// a person's pause between two.
    pub fn strike(&mut self, keys: &str) {
        self.window.key(Self::key_of(keys));
    }

    /// Presses a key and keeps it down for `times` more, as fast as the desktop sends it.
    pub fn keep_down(&mut self, keys: &str, times: usize) {
        self.strike(keys);
        for _ in 0..times {
            // What it did is over meanwhile, as jobs with small files are.
            std::thread::sleep(std::time::Duration::from_millis(3));
            self.window.update(|app, _| app.settle());
            self.window.frame(2.0 * FRAME);
            self.window.repeat_key(Self::key_of(keys));
        }
        self.rest();
    }

    fn key_of(keys: &str) -> KeyEvent {
        let mut mods = Mods::default();
        let mut key = Key::Escape;
        for part in keys.split(' ') {
            match part {
                "ctrl" => (mods.ctrl, mods.cmd) = (true, true),
                "shift" => mods.shift = true,
                "alt" => mods.alt = true,
                "up" => key = Key::Up,
                "down" => key = Key::Down,
                "left" => key = Key::Left,
                "right" => key = Key::Right,
                "enter" => key = Key::Enter,
                "delete" => key = Key::Delete,
                "home" => key = Key::Home,
                "pageup" => key = Key::PageUp,
                "pagedown" => key = Key::PageDown,
                "end" => key = Key::End,
                "escape" => key = Key::Escape,
                "tab" => key = Key::Tab,
                "backspace" => key = Key::Backspace,
                "menu" => key = Key::ContextMenu,
                "space" => key = Key::Text(" ".into()),
                named if named.len() > 1 && named.starts_with('f') => {
                    let number = named.trim_start_matches('f');
                    key = Key::Function(number.parse().unwrap());
                }
                letter if mods.ctrl => key = Key::Command(letter.chars().next().unwrap()),
                letter => key = Key::Text(letter.to_owned()),
            }
        }
        KeyEvent { key, mods }
    }

    /// Types into the field that has the keyboard.
    pub fn write(&mut self, text: &str) {
        for letter in text.chars() {
            let key = Key::Text(letter.to_string());
            self.window.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
        }
        self.rest();
    }

    pub fn click(&mut self, key: &str) {
        self.window.click(key);
        self.rest();
    }

    /// Presses twice at a point, as fast as people do.
    pub fn double_click(&mut self, (x, y): (f32, f32)) {
        self.window.pointer_move(x, y);
        for _ in 0..2 {
            self.window.pointer_down(x, y);
            self.window.frame(FRAME);
            self.window.pointer_up(x, y);
            self.window.frame(FRAME);
        }
        self.rest();
    }

    /// Presses the middle of the element `key` with another button than the left one.
    fn press_with(&mut self, key: &str, button: PointerButton) {
        let [x, y, w, h] = self.rect(key);
        let (x, y) = (x + w * 0.5, y + h * 0.5);
        self.window.button_down(x, y, button);
        self.window.button_up(x, y, button);
        self.rest();
    }

    /// The key of the item called `name` in the list in front.
    pub fn item(&self, name: &str) -> String {
        let tab = self.window.state.tab();
        let mut items = tab.view.items.iter();
        let id = items.find(|id| tab.item(**id).is_some_and(|item| item.text() == name));
        crate::list::item_key(*id.expect("it is listed"))
    }

    /// The left, the top, the width and the height of the element `key`.
    pub fn rect(&self, key: &str) -> [f32; 4] {
        let all = self.window.elements();
        let el = all.iter().find(|el| {
            let is_it = |own: &String| own == key || own.ends_with(&format!("/{key}"));
            !el.exiting && el.key.as_ref().is_some_and(is_it)
        });
        el.unwrap_or_else(|| panic!("no {key}")).rect
    }

    /// Where the element `key` is, in the window.
    pub fn at(&self, key: &str) -> (f32, f32) {
        let found = self.window.find(key);
        found.unwrap_or_else(|| panic!("no {key}"))
    }

    pub fn right_click(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.window.pointer_move(x, y);
        self.window.secondary_down(x, y);
        self.window.secondary_up(x, y);
        self.rest();
    }

    /// Rests the pointer on the element `key` for `seconds`.
    pub fn hover(&mut self, key: &str, seconds: f64) {
        let (x, y) = self.at(key);
        self.window.pointer_move(x, y);
        for _ in 0..(seconds / FRAME) as usize {
            self.window.frame(FRAME);
        }
        self.rest();
    }

    /// The key of the element that is called `label` to those who hear it.
    pub fn called(&self, role: &str, label: &str) -> String {
        let elements = self.window.elements();
        let found = elements
            .iter()
            .find(|el| !el.exiting && el.role == role && el.label.as_deref() == Some(label));
        found
            .unwrap_or_else(|| panic!("no {role} {label}"))
            .path
            .clone()
    }

    /// The labels of all elements with this role, from the top.
    pub fn labels(&self, role: &str) -> Vec<String> {
        let elements = self.window.elements();
        let with = elements.iter().filter(|el| !el.exiting && el.role == role);
        with.filter_map(|el| el.label.clone()).collect()
    }

    /// Holds these keys down for the presses that follow, "" for none.
    pub fn hold(&mut self, keys: &str) {
        let mods = Mods {
            ctrl: keys.contains("ctrl"),
            cmd: keys.contains("ctrl"),
            shift: keys.contains("shift"),
            ..Mods::default()
        };
        self.window
            .physical_input(rune::PhysicalInput::Modifiers(mods));
        self.window.frame(FRAME);
    }

    /// Turns the wheel at a point by `notches`, away from the person above zero, with these keys
    /// held.
    pub fn wheel(&mut self, at: (f32, f32), notches: f32, keys: &str) {
        self.hold(keys);
        self.window.pointer_move(at.0, at.1);
        for _ in 0..notches.abs().ceil() as usize {
            let by = notches / notches.abs().ceil();
            let mut turn = rune::WheelEvent::new(0.0, by * 40.0).at(at.0, at.1);
            turn.ticks = Some(by);
            (turn.mods.ctrl, turn.mods.cmd) = (keys.contains("ctrl"), keys.contains("ctrl"));
            turn.mods.shift = keys.contains("shift");
            self.window.wheel_event(turn);
        }
        self.hold("");
        self.rest();
    }

    /// Presses at `from`, moves to `to` and lets go there.
    pub fn carry(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.window.pointer_move(from.0, from.1);
        self.window.pointer_down(from.0, from.1);
        self.window.frame(FRAME);
        for step in 1..=4_u8 {
            let part = f32::from(step) / 4.0;
            let along = |from: f32, to: f32| from + (to - from) * part;
            self.window
                .pointer_move(along(from.0, to.0), along(from.1, to.1));
            self.window.frame(FRAME);
        }
        self.window.pointer_up(to.0, to.1);
        self.rest();
    }

    /// The names in the list in front, in order.
    pub fn names(&self) -> Vec<String> {
        let tab = self.window.state.tab();
        tab.view
            .items
            .iter()
            .filter_map(|id| Some(tab.item(*id)?.text().into_owned()))
            .collect()
    }

    /// What is chosen in it, in the order it is listed.
    pub fn chosen(&self) -> Vec<String> {
        let tab = self.window.state.tab();
        let listed = tab.view.items.iter().copied();
        let paths = tab.paths(listed.filter(|id| tab.choice.marks.has(*id)));
        paths
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    /// Whether these words are on screen.
    pub fn shows(&self, words: &str) -> bool {
        self.window
            .elements()
            .iter()
            .any(|el| !el.exiting && el.text.as_ref().is_some_and(|text| text.contains(words)))
    }
}
