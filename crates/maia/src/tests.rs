//! The whole window without a display: what a person does is done to it, and what is looked at is
//! what is on screen and on the disk.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};

use maia_base::can;
use maia_base::paths::from_slashes;
use maia_base::tool::Tools;
use maia_config::Command;
use maia_config::keys::CONTROL_APART;
use maia_desktop::place::{Display, Folders, Kernel, Session};
use maia_desktop::program::Program;
use maia_testkit::TempFolder;
use rune::{Env, Key, KeyEvent, Mods, PointerButton, Runtime};

use crate::app::App;
use crate::engines::Surroundings;

mod as_windows;
mod asks;
mod astray;
mod bars;
mod chrome;
mod command_bar;
mod commands;
mod drives;
mod edit;
mod files;
mod find;
mod finders;
mod git;
mod ground;
mod held;
mod hints;
mod hostile;
mod inspect;
mod instant;
mod kept;
mod lists;
mod mac;
mod manner;
mod marks;
mod meant;
mod menus;
mod monkey;
mod odd;
mod options;
mod palette;
mod panels;
mod parts;
mod places;
mod pointed;
mod rest;
mod seen;
mod servers;
mod side;
mod smooth;
mod start;
mod terminal;
mod text;
mod updates;
mod viewer;
mod views;
mod waits;
mod welcome;
mod window;

pub(crate) use command_bar::styled;

const FRAME: f64 = 1.0 / 60.0;

/// What a terminal is opened with on Linux, macOS and Windows.
const TERMINALS: [&str; 4] = ["xterm", "open", "wt", "pwsh"];
/// Scripts come in a file on macOS and as base64 on Windows.
const TERMINAL: &str = r#"{
    pwd
    for word; do
        printf '%s\n' "$word"
        case "$word" in
            *.command) cat "$word"; rm "$word" ;;
        esac
    done
    printf '%s' "$word" | base64 -d 2>/dev/null | tr -cd '[:print:]'
} > 'OUT.part'
mv 'OUT.part' 'OUT'"#;

/// The keys for what is meant with the letter of a switch, in a drag, and `apart` where macOS has
/// Control for a command and not Command, which has the key already.
const MEANT: [(&str, &str); 5] = if CONTROL_APART {
    [
        ("switch", "control"),
        ("apart", "control"),
        ("moving", "ctrl"),
        ("copying", "alt"),
        ("linking", "alt ctrl"),
    ]
} else {
    [
        ("switch", "alt"),
        ("apart", "ctrl"),
        ("moving", "shift"),
        ("copying", "ctrl"),
        ("linking", "ctrl shift"),
    ]
};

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

    /// The same, where the home folder is on a disk that can have no trash.
    pub fn without_trash(files: &[&str]) -> Self {
        Self::with((1000.0, 700.0), files, |around, home| {
            let trash = around.config.with_file_name("trash");
            let bin = maia_ops::Trash::missing_at(&trash, std::slice::from_ref(&home));
            App::open(Surroundings { bin, ..around }, &[home])
        })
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
        // Another test on this thread may have played such a system.
        crate::manner::play(None);
        let folder = TempFolder::new();
        let at = |name: &str| folder.path().join(name);
        for name in [
            "home", "tools", "config", "data", "state", "trash", "kernel",
        ] {
            std::fs::create_dir(at(name)).unwrap();
        }
        let home = at("home");
        maia_testkit::fill(&home, files);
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
            shell: maia_term::Program::new(maia_testkit::shell()),
            bin: maia_ops::Trash::at(&at("trash"), &[]),
            cache: at("cache"),
            ours: at("cache/maia"),
            thumbnails: at("cache/thumbnails"),
            config: at("config"),
            data: at("data"),
            state: at("state"),
            system: at("system"),
            program: Some(Program {
                file: at("tools/maia").with_extension(std::env::consts::EXE_EXTENSION),
                image: None,
                search: Vec::new(),
            }),
        };
        let app = open(around, home);
        let window = crate::dressed(rune::App::new(crate::spec(|| {
            panic!("the state is given below")
        })))
        .with_state(app)
        .headless_runtime(size, Env::new(false, 1.0))
        // Two things with one key would be drawn, but one of them would lose what it remembers.
        .strict_keys(true);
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

    /// Puts a program called `name` where Maia looks for programs, and says where that is.
    pub fn tool(&self, name: &str, script: &str) -> PathBuf {
        maia_testkit::stand_in(&self.folder.path().join("tools"), name, script)
    }

    /// The same for one that writes what it was given, a line each, to the returned file.
    pub fn noting(&self, name: &str) -> (PathBuf, PathBuf) {
        let out = self.folder.path().join(format!("{name}.out"));
        let script = format!(
            "printf '%s\\n' \"$@\" > '{0}.part'\nmv '{0}.part' '{0}'",
            out.display()
        );
        (self.tool(name, &script), out)
    }

    /// Gives the window a terminal, which writes to the returned file where it was opened, what it
    /// was given, and the script in that.
    pub fn terminal_tool(&self) -> PathBuf {
        let out = self.folder.path().join("terminal.out");
        for name in TERMINALS {
            self.tool(name, &TERMINAL.replace("OUT", out.to_str().unwrap()));
        }
        out
    }

    /// Lets the window use these programs of the computer. False when one is not there: then
    /// there is nothing to test.
    pub fn lend(&self, tools: &[&str]) -> bool {
        let there = self.folder.path().join("tools");
        tools.iter().all(|tool| maia_testkit::lend(&there, tool))
    }

    /// The same for ImageMagick, which has had two names.
    pub fn lend_magick(&self) -> bool {
        let there = maia_testkit::needs_one(&["magick", "convert"]);
        there.is_some_and(|name| match name {
            "convert" => self.lend(&["convert", "identify"]),
            name => self.lend(&[name]),
        })
    }

    /// Has one of the computer's own programs work in the folder that is shown. Whether it did.
    pub fn done_by(&self, program: &str, args: &[&str]) -> bool {
        let tool = Tools::system().tool(program).unwrap();
        let tool = tool.within(&self.path("")).args(args);
        tool.run().unwrap().ok()
    }

    /// Makes an application that opens files of `kind` and writes what it was given to the
    /// returned file. None on a system that knows its programs itself: a test starts none of those.
    pub fn application(&self, id: &str, name: &str, kind: &str) -> Option<PathBuf> {
        if !can::JOIN {
            return None;
        }
        let (script, out) = self.noting(id);
        let folder = self.path(".local/share/applications");
        std::fs::create_dir_all(&folder).unwrap();
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec={} %F\nMimeType={kind};\n",
            script.display()
        );
        std::fs::write(folder.join(format!("{id}.desktop")), entry).unwrap();
        self.window.state.engines.catalogue.refresh();
        Some(out)
    }

    /// What was written to `path` by a program that was started, once it is there.
    pub fn written(&mut self, path: &Path) -> String {
        let read = || std::fs::read_to_string(path).unwrap_or_default();
        let what = format!("something is written to {}", path.display());
        self.soon(&what, |_| !read().is_empty());
        read()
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

    /// What is called this below the home folder, with slashes between names.
    pub fn path(&self, name: &str) -> PathBuf {
        let home = self.folder.path().join("home");
        home.join(from_slashes(name.as_bytes()))
    }

    /// The path of that as the window says it.
    pub fn short(&self, name: &str) -> String {
        self.window.state.short(&self.path(name))
    }

    /// How many things are in the trash.
    pub fn trashed(&self) -> usize {
        self.window.state.engines.around.bin.list().len()
    }

    pub fn is(&self, name: &str) -> bool {
        self.path(name).symlink_metadata().is_ok()
    }

    /// Goes to a folder of the home folder.
    pub fn go(&mut self, name: &str) {
        let to = crate::tab::Moment::new(self.path(name));
        let id = self.app().panels.active();
        self.app().go(id, to);
        self.rest();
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

    /// Takes away what is said at the foot of the window. It leaves by itself after some seconds, and
    /// in a test that wants to see nothing move that could be now.
    pub fn hush(&mut self) {
        self.window
            .update(|app, _| app.notices = crate::notice::Notices::default());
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
            self.window.update(|app, _| _ = app.settle());
            self.window.frame(2.0 * FRAME);
            self.window.repeat_key(Self::key_of(keys));
        }
        self.rest();
    }

    /// The keys that are held with others, by their names or as in [`MEANT`]. `ctrl` is the one
    /// that commands are given with, Command on macOS, and `control` the one of that name.
    pub fn mods_of(keys: &str) -> Mods {
        let one = |key: &str| match key {
            "ctrl" if CONTROL_APART => Mods::CMD | Mods::LOGO,
            "control" if CONTROL_APART => Mods::CTRL,
            "ctrl" | "control" => Mods::CMD | Mods::CTRL,
            "shift" => Mods::SHIFT,
            "alt" => Mods::ALT,
            key => {
                let meant = MEANT.iter().find(|(name, _)| *name == key);
                meant.map_or(Mods::NONE, |(_, keys)| Self::mods_of(keys))
            }
        };
        keys.split(' ')
            .fold(Mods::NONE, |held, key| held | one(key))
    }

    fn key_of(keys: &str) -> KeyEvent {
        let mods = Self::mods_of(keys);
        let mut key = Key::Escape;
        for part in keys.split(' ') {
            match part {
                "ctrl" | "shift" | "alt" | "switch" | "apart" => {}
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
                letter if mods.cmd => key = Key::Command(letter.chars().next().unwrap()),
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
        crate::list::item_key(tab, *id.expect("it is listed"))
    }

    /// The left, the top, the width and the height of the element `key`.
    pub fn rect(&self, key: &str) -> [f32; 4] {
        self.finds(key).unwrap_or_else(|| panic!("no {key}"))
    }

    /// The same, or `None` when it isn't there.
    pub fn finds(&self, key: &str) -> Option<[f32; 4]> {
        let all = self.window.elements();
        let el = all.iter().find(|el| {
            let is_it = |own: &String| own == key || own.ends_with(&format!("/{key}"));
            !el.exiting && el.key.as_ref().is_some_and(is_it)
        });
        el.map(|el| el.rect)
    }

    /// Whether the ring of what has the keyboard is drawn around this.
    pub fn is_ringed(&self, key: &str) -> bool {
        // What is drawn is as large as on the screen.
        let zoom = self.window.state.zoom();
        let [x, y, w, h] = self.rect(key).map(|points| points * zoom);
        let mut drawn = self.window.instances().iter();
        drawn.any(|it| {
            let [left, top, wide, high] = it.rect;
            let beside = [x - left, y - top, left + wide - x - w, top + high - y - h];
            let is_around = beside.iter().all(|room| (1.0..5.0).contains(room));
            is_around && it.fill[3] < 0.01 && it.border[3] > 0.5
        })
    }

    /// Where the element `key` is, in the window.
    pub fn at(&self, key: &str) -> (f32, f32) {
        let found = self.window.find(key);
        found.unwrap_or_else(|| panic!("no {key}"))
    }

    pub fn middle_click(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.window.pointer_move(x, y);
        self.window.button_down(x, y, PointerButton::Middle);
        self.window.button_up(x, y, PointerButton::Middle);
        self.rest();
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
        let mods = Self::mods_of(keys);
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
            turn.mods = Self::mods_of(keys);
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
        // Where a line may end within a name is not seen.
        let has = |text: &str| text.contains(words) || text.replace('\u{200b}', "").contains(words);
        let elements = self.window.elements();
        let mut texts = elements.iter().filter(|el| !el.exiting);
        texts.any(|el| el.text.as_ref().is_some_and(|text| has(text)))
    }
}
