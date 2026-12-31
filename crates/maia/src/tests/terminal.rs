//! The terminal under the files.

use std::path::Path;

use maia_config::Command;
use rune::{Mods, PointerButton, WheelEvent};

use super::Stage;
use crate::terminal::{SCREEN, USUAL};

impl Stage {
    /// Waits until the terminal shows `words`.
    fn terminal_shows(&mut self, words: &str) {
        for _ in 0..600 {
            self.rest();
            if self.app().terminal_text().contains(words) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("no {words:?} in\n{}", self.app().terminal_text());
    }

    /// Gives new terminals a program that prints `text` and then repeats what is typed.
    pub fn terminal_prints(&mut self, text: &str) {
        let script = format!("printf '{text}'; exec cat");
        let program = maia_testkit::stand_in(self.folder.path(), "prints", &script);
        self.app().terminal_runs(maia_term::Program::new(program));
    }

    /// The middle of a cell of the terminal, in the window.
    fn cell(&mut self, column: f32, row: f32) -> (f32, f32) {
        let [x, y, ..] = self.rect("terminal/text");
        let [wide, high] = self.app().terminal_cell();
        (x + (column + 0.5) * wide, y + (row + 0.5) * high)
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.window.pointer_down(from.0, from.1);
        self.window
            .pointer_move(from.0.midpoint(to.0), from.1.midpoint(to.1));
        self.window.pointer_move(to.0, to.1);
        self.window.pointer_up(to.0, to.1);
        self.rest();
    }

    fn held(&mut self, mods: Mods) {
        self.window
            .physical_input(rune::PhysicalInput::Modifiers(mods));
        self.rest();
    }

    fn terminal_has_keys(&mut self) -> bool {
        self.app().terminal.has_keys
    }
}

#[test]
fn a_terminal_opens_takes_what_is_typed_and_closes() {
    let mut it = Stage::new(&["a.txt", "b.txt"]);
    it.terminal_prints("ready\\n");
    it.press("apart `");
    it.terminal_shows("ready");
    assert!(it.terminal_has_keys());
    it.write("abc");
    it.press("down");
    it.press("enter");
    it.terminal_shows("abc");
    assert!(it.chosen().is_empty(), "the files get none of it");
    // A click on the files takes the keyboard back, and the same key goes into the terminal.
    let [x, y, w, _] = it.rect("terminal/edge");
    let above = (x + w * 0.5, y - 60.0);
    it.drag(above, above);
    assert!(!it.terminal_has_keys());
    it.press("apart `");
    assert!(it.terminal_has_keys() && it.app().terminal.is_open());
    it.press("apart `");
    assert!(!it.app().terminal.is_open());
    assert!(!it.shows("ready"));
    it.press("down");
    assert_eq!(it.chosen().len(), 1, "keys are for the files again");
}

#[test]
fn every_command_is_at_hand_in_the_terminal() {
    let mut it = Stage::new(&["a.txt"]);
    it.terminal_prints("ready\\n");
    it.run(Command::TerminalPanel);
    it.terminal_shows("ready");
    it.press("ctrl shift p");
    assert!(it.app().over.dialog.is_some());
    it.write("zoom");
    it.press("escape");
    assert!(it.app().over.dialog.is_none() && it.terminal_has_keys());
    it.write("typed on");
    it.terminal_shows("typed on");
    assert!(!it.app().terminal_text().contains("zoom"));
}

#[test]
fn a_terminal_that_ends_closes() {
    let mut it = Stage::new(&[]);
    it.run(Command::TerminalPanel);
    it.write("exit");
    it.press("enter");
    for _ in 0..400 {
        it.rest();
        if !it.app().terminal.is_open() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("it stays");
}

#[test]
fn letters_of_a_third_level_are_only_letters() {
    let mut it = Stage::new(&[]);
    it.terminal_prints("ready\\n");
    it.run(Command::NewTerminal);
    it.terminal_shows("ready");
    // Windows has the key for them held as Ctrl and Alt.
    it.window.key(rune::KeyEvent {
        key: rune::Key::Text("@".to_owned()),
        mods: Stage::mods_of("apart alt"),
    });
    it.press("enter");
    it.terminal_shows("@\n@");
}

#[test]
#[cfg(unix)]
fn a_shell_goes_where_the_files_go() {
    let mut it = Stage::new(&["one/", "two/x.txt"]);
    it.run(Command::TerminalPanel);
    it.write("basename $PWD; echo here");
    it.press("enter");
    it.terminal_shows("home\nhere");
    let two = it.path("two");
    let id = it.app().panels.active();
    it.app().go(id, crate::tab::Moment::new(two));
    it.rest();
    std::thread::sleep(std::time::Duration::from_millis(100));
    it.write("ls; echo there");
    it.press("enter");
    it.terminal_shows("x.txt\nthere");
}

#[test]
fn shells_are_tabs() {
    let mut it = Stage::new(&[]);
    it.terminal_prints("ready\\n");
    it.run(Command::NewTerminal);
    it.press("ctrl shift t");
    it.run(Command::NewTerminal);
    let count = |it: &Stage| {
        let all = it.window.elements();
        all.iter()
            .filter(|el| {
                el.role == "tab"
                    && el
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("terminal/tab"))
            })
            .count()
    };
    assert_eq!(count(&it), 3);
    let shown = |it: &mut Stage| it.app().terminal_is().0;
    assert_eq!(shown(&mut it), 2);
    it.run(Command::NextTerminal);
    assert_eq!(shown(&mut it), 0, "round the end");
    it.run(Command::PrevTerminal);
    assert_eq!(shown(&mut it), 2);
    it.press("ctrl shift pageup");
    assert_eq!(shown(&mut it), 1);
    it.press("ctrl shift pagedown");
    assert_eq!(shown(&mut it), 2);
    it.click("terminal/tab/0");
    assert_eq!(shown(&mut it), 0);
    assert!(it.terminal_has_keys());
    it.press("ctrl shift w");
    assert_eq!(count(&it), 2);
    let [x, y, w, h] = it.rect("terminal/tab/2");
    it.window
        .button_down(x + w * 0.3, y + h * 0.5, PointerButton::Middle);
    it.window
        .button_up(x + w * 0.3, y + h * 0.5, PointerButton::Middle);
    it.rest();
    assert_eq!(count(&it), 0, "one alone has no tabs");
    it.run(Command::CloseTerminal);
    assert!(!it.app().terminal.is_open());
    assert!(!it.app().can(Command::NextTerminal));
}

#[test]
fn what_was_printed_can_be_searched() {
    let mut it = Stage::new(&[]);
    it.terminal_prints("apple\\npear\\napple tree\\n");
    it.run(Command::NewTerminal);
    it.terminal_shows("tree");
    it.press("ctrl shift f");
    it.write("apple");
    assert!(it.shows("2 of 2"));
    it.press("enter");
    assert!(it.shows("1 of 2"));
    it.press("shift enter");
    assert!(it.shows("2 of 2"));
    it.write("x");
    assert!(it.shows("No matches"));
    it.press("escape");
    assert!(!it.shows("No matches"));
    assert!(it.terminal_has_keys());
    it.write("typed");
    it.terminal_shows("typed");
    // What is selected is what is searched for.
    let from = it.cell(0.0, 1.0);
    let to = it.cell(3.0, 1.0);
    it.drag(from, to);
    it.run(Command::FindInTerminal);
    assert!(it.shows("1 of 1"));
}

#[test]
fn text_is_selected_copied_and_pasted() {
    let clipboard = rune::clipboard::memory();
    let mut it = Stage::new(&[]);
    it.window.use_clipboard(&clipboard);
    it.terminal_prints("one two-three four\\n");
    it.run(Command::NewTerminal);
    it.terminal_shows("four");
    let copied = |it: &mut Stage| {
        it.press("ctrl shift c");
        clipboard
            .text()
            .map(|text| text.to_string())
            .unwrap_or_default()
    };
    let (from, to) = (it.cell(0.0, 0.0), it.cell(6.0, 0.0));
    it.drag(from, to);
    assert_eq!(copied(&mut it), "one two");
    let at = it.cell(15.0, 0.0);
    for _ in 0..2 {
        it.window.pointer_down(at.0, at.1);
        it.window.pointer_up(at.0, at.1);
    }
    it.rest();
    assert_eq!(copied(&mut it), "four");
    it.window.pointer_down(at.0, at.1);
    it.window.pointer_up(at.0, at.1);
    it.rest();
    assert_eq!(
        copied(&mut it),
        "one two-three four",
        "three clicks take the line"
    );
    it.press("ctrl shift v");
    it.terminal_shows("one two-three four\none two-three four");
    it.press("enter");
    it.terminal_shows("four\none two-three four\none two-three four");
}

#[test]
fn links_open_where_they_lead() {
    let mut it = Stage::new(&["Letters/bank.txt", "notes.md"]);
    let letters = it.path("Letters");
    let written = |path: &Path| path.display().to_string().replace('\\', "\\\\");
    // The folder it is in is told as shells do.
    it.terminal_prints(&format!(
        "\\033]9;9;{}\\033\\\\{}\\nnotes.md\\n",
        written(&it.path("")),
        written(&letters)
    ));
    it.run(Command::NewTerminal);
    it.terminal_shows("notes.md");
    let ctrl = Stage::mods_of("ctrl");
    let at = it.cell(3.0, 0.0);
    it.window.pointer_move(at.0, at.1);
    it.held(ctrl);
    // What it leads to is looked for in the background.
    it.comes_to("a link", |it| it.app().terminal.is_on_link());
    it.window.pointer_down(at.0, at.1);
    it.window.pointer_up(at.0, at.1);
    it.held(Mods::default());
    assert_eq!(it.app().tab().path, letters);
    let at = it.cell(3.0, 1.0);
    it.window.pointer_move(at.0, at.1);
    it.held(ctrl);
    it.comes_to("a link", |it| it.app().terminal.is_on_link());
    it.window.pointer_down(at.0, at.1);
    it.window.pointer_up(at.0, at.1);
    it.held(Mods::default());
    assert_eq!(it.names(), ["Letters", "notes.md"]);
    assert_eq!(it.chosen(), ["notes.md"], "a file is shown in its folder");
}

#[test]
fn lines_that_would_be_taken_one_by_one_are_asked_about() {
    let mut it = Stage::new(&["a.txt"]);
    it.terminal_prints("ready\\n");
    it.run(Command::NewTerminal);
    it.terminal_shows("ready");
    let pastes = |it: &mut Stage, text: &str| {
        it.board.set_text(text);
        it.press("ctrl shift v");
    };
    // One waits for Enter.
    pastes(&mut it, "one\r\n");
    it.terminal_shows("one");
    assert!(it.app().over.dialog.is_none());
    it.press("enter");
    it.terminal_shows("one\none");
    pastes(&mut it, "two\nthree\n");
    assert!(it.shows("Paste 2 lines?"));
    // Enter comes by habit after a paste, and may not run what nobody has read.
    for key in ["enter", "escape"] {
        it.press(key);
        assert!(it.terminal_has_keys(), "and one types on after {key}");
        assert!(!it.app().terminal_text().contains("two"), "{key}");
        pastes(&mut it, "two\nthree\n");
    }
    it.press("escape");
    pastes(&mut it, &format!("two{}three\n", "\n".repeat(50)));
    assert!(it.shows("two\nthree"), "nothing is out of sight");
    it.press("escape");
    pastes(&mut it, "two\nthree\n");
    it.click("paste/yes");
    it.terminal_shows("two\nthree");
    assert!(it.terminal_has_keys() && it.app().over.dialog.is_none());
}

#[test]
fn a_link_says_where_it_leads_when_its_words_do_not() {
    let mut it = Stage::new(&[]);
    it.terminal_prints(
        "\\033]8;;https://harbor.example/x\\033\\\\my bank\\033]8;;\\033\\\\\\nhttps://lamp.example\\n",
    );
    it.run(Command::NewTerminal);
    it.terminal_shows("lamp.example");
    let over = |it: &mut Stage, row: f32| {
        let at = it.cell(3.0, row);
        it.window.pointer_move(at.0, at.1);
        it.held(Stage::mods_of("ctrl"));
        it.rest();
        it.window.find("terminal/leads").is_some()
    };
    assert!(over(&mut it, 0.0) && it.shows("https://harbor.example/x"));
    assert!(!over(&mut it, 1.0), "that one can be read");
    assert!(over(&mut it, 0.0));
    it.held(Mods::default());
    it.rest();
    assert!(it.window.find("terminal/leads").is_none());
}

#[test]
fn the_wheel_goes_through_what_was_printed() {
    let mut it = Stage::new(&[]);
    let rows: Vec<String> = (1..=80).map(|n| format!("row {n}\\n")).collect();
    it.terminal_prints(&rows.concat());
    it.run(Command::NewTerminal);
    it.terminal_shows("row 80");
    assert!(!it.app().terminal_text().contains("row 50\n"));
    let (x, y) = it.cell(4.0, 4.0);
    let mut turn = WheelEvent::new(0.0, 400.0).at(x, y);
    turn.precise = true;
    it.window.wheel_event(turn);
    it.rest();
    assert!(it.app().terminal_text().contains("row 50\n"));
    it.press("shift end");
    assert!(it.app().terminal_text().contains("row 80\n"));
    it.press("shift home");
    assert!(it.app().terminal_text().starts_with("row 1\n"));
}

#[test]
fn its_edge_is_dragged_and_kept() {
    let mut it = Stage::with((1000.0, 700.0), &[], |around, _| {
        crate::app::App::open(around, &[])
    });
    it.terminal_prints("ready\\n");
    it.run(Command::NewTerminal);
    let [x, y, w, h] = it.rect("terminal/edge");
    let at = (x + w * 0.5, y + h * 0.5);
    it.drag(at, (at.0, at.1 - 60.0));
    assert_eq!(it.rect("terminal")[3], USUAL + 60.0);
    let at = (at.0, at.1 - 60.0);
    for _ in 0..2 {
        it.window.pointer_down(at.0, at.1);
        it.window.pointer_up(at.0, at.1);
    }
    it.rest();
    assert_eq!(it.rect("terminal")[3], USUAL, "two clicks take it back");
    it.drag((at.0, at.1 + 60.0), (at.0, 690.0));
    assert_eq!(it.rect("terminal")[3], crate::terminal::LEAST);
    it.app().finish();
    let state = it.folder.path().join("state");
    let kept = maia_config::Session::load(&state).terminal_height;
    assert_eq!(kept, crate::terminal::LEAST);
}

#[test]
fn an_edge_that_is_dragged_leaves_the_keyboard_where_it_is() {
    let mut it = Stage::new(&["a.txt"]);
    it.run(Command::SplitRight);
    it.terminal_prints("ready\\n");
    it.run(Command::NewTerminal);
    let elements = it.window.elements();
    let mut keys = elements.into_iter().filter_map(|el| el.key);
    let divider = keys.find(|key| key.starts_with("divider/"));
    for edge in ["terminal/edge", "side-grip", &divider.unwrap()] {
        let (x, y) = it.at(edge);
        it.drag((x, y), (x + 20.0, y - 20.0));
        assert!(it.terminal_has_keys(), "{edge}");
    }
}

/// Columns are as wide as the letters of the font that is set. Were they not, the cursor would
/// stand further from what is typed with each letter.
#[test]
fn columns_are_as_wide_as_the_letters_of_the_font_of_code() {
    let mut it = Stage::new(&[]);
    let own = it.app().terminal_cell();
    it.app().settings.inspector_font = "Google Sans Flex".into();
    let other = it.app().terminal_cell();
    let font = rune::TextStyle::new(it.app().settings.inspector_font_size, 400.0)
        .family(rune::Family::try_intern("Google Sans Flex").unwrap());
    let ten = rune::text::measure("0000000000", &[], font, None).0;
    assert!((other[0] * 10.0 - ten).abs() < 1.0, "{other:?} {ten}");
    assert!((other[0] - own[0]).abs() > 0.05, "{own:?} {other:?}");
}

#[test]
fn a_larger_window_has_more_cells() {
    let mut it = Stage::new(&[]);
    it.app().settings.font_size = 18.0;
    it.terminal_prints("ready\\n");
    it.run(Command::NewTerminal);
    it.terminal_shows("ready");
    let [_, _, w, _] = it.rect(SCREEN);
    let wide = it.app().terminal_cell()[0];
    let columns = f32::from(it.app().terminal_is().1);
    // Measured in the units of a window that is drawn larger.
    assert!(
        (columns * wide - (w - 24.0)).abs() < wide,
        "{columns} columns in {w}"
    );
}

#[test]
#[cfg(target_os = "linux")]
fn the_persons_own_terminal_opens_in_the_folder() {
    let mut it = Stage::new(&["Letters/"]);
    let said = it.folder.path().join("said");
    it.tool("xterm", &format!("pwd > '{}'", said.display()));
    let letters = it.path("Letters");
    let id = it.app().panels.active();
    it.app().go(id, crate::tab::Moment::new(letters.clone()));
    it.rest();
    it.press("apart shift `");
    let text = wait_for(&said);
    assert_eq!(Path::new(text.trim()), letters);
}

#[cfg(target_os = "linux")]
fn wait_for(file: &Path) -> String {
    for _ in 0..400 {
        if let Ok(text) = std::fs::read_to_string(file)
            && text.ends_with('\n')
        {
            return text;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("nobody wrote {}", file.display());
}
