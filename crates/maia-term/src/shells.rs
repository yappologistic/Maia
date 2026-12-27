//! The shells of the terminal pane, one of them shown. That one goes along with the folder the
//! active panel shows; the others stay where they were left. None runs once the pane is closed.

use std::io;
use std::path::{Path, PathBuf};

use maia_base::{Wake, paths};

use crate::Program;
use crate::screen::Size;
use crate::shell::Shell;

/// The size of a pane before it was drawn.
const FIRST_SIZE: Size = Size {
    columns: 80,
    rows: 24,
};

/// The folder the active panel shows.
#[derive(Clone, Copy, Debug)]
pub struct Panel<'a> {
    /// What it shows, whatever that is: a change of it takes the shell along.
    pub shows: &'a Path,
    /// The same as a folder a shell can go to; `None` in an archive, the trash and other views
    /// that are none.
    pub folder: Option<&'a Path>,
}

/// The shells of the terminal pane.
#[derive(Debug)]
pub struct Shells {
    list: Vec<Shell>,
    shown: usize,
    program: Program,
    size: Size,
    next_id: u64,
    wake: Wake,
}

impl Shells {
    /// A pane without a shell. `wake` is called when the one shown has something new to draw,
    /// and when any of them ended.
    pub fn new(program: Program, wake: Wake) -> Self {
        Self {
            list: Vec::new(),
            shown: 0,
            program,
            size: FIRST_SIZE,
            next_id: 0,
            wake,
        }
    }

    /// All of them, in the order of their tabs.
    pub fn list(&self) -> &[Shell] {
        &self.list
    }

    /// The same, to be named.
    pub fn list_mut(&mut self) -> &mut [Shell] {
        &mut self.list
    }

    /// Whether the pane is closed.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The index of the one shown.
    pub fn shown_index(&self) -> usize {
        self.shown
    }

    /// The one shown, to be looked at.
    pub fn front(&self) -> Option<&Shell> {
        self.list.get(self.shown)
    }

    /// The same, to do something with it.
    pub fn shown(&mut self) -> Option<&mut Shell> {
        self.list.get_mut(self.shown)
    }

    /// Starts another shell in the folder the panel shows, or in the home folder, and shows it
    /// after the one that was.
    pub fn open(&mut self, panel: Panel<'_>) -> io::Result<()> {
        let folder = panel
            .folder
            .filter(|folder| folder.is_dir())
            .map_or_else(paths::home, PathBuf::from);
        let shell = Shell::start(&self.program, folder, self.size, self.next_id, &self.wake)?;
        self.next_id += 1;
        if let Some(before) = self.shown() {
            before.set_shown(false);
        }
        let at = if self.list.is_empty() {
            0
        } else {
            self.shown + 1
        };
        self.list.insert(at, shell);
        self.show(at, panel);
        Ok(())
    }

    /// Shows the shell at `index`. It goes on from where it was: only the next move of the
    /// panel takes it along.
    pub fn show(&mut self, index: usize, panel: Panel<'_>) {
        self.shown = index.min(self.list.len().saturating_sub(1));
        for (index, shell) in self.list.iter_mut().enumerate() {
            shell.set_shown(index == self.shown);
        }
        if let Some(shell) = self.shown() {
            panel.shows.clone_into(&mut shell.seen);
        }
    }

    /// Shows the shell after the one shown, or the one before, round the ends.
    pub fn switch(&mut self, forward: bool, panel: Panel<'_>) {
        let count = self.list.len();
        if count > 0 {
            self.show(
                (self.shown + if forward { 1 } else { count - 1 }) % count,
                panel,
            );
        }
    }

    /// Closes the shell at `index` and hangs it up. In place of the one shown comes the one
    /// after it, or the last.
    pub fn close(&mut self, index: usize, panel: Panel<'_>) {
        if index >= self.list.len() {
            return;
        }
        self.list.remove(index);
        if index < self.shown {
            self.shown -= 1;
        } else if index == self.shown {
            self.show(index, panel);
        }
    }

    /// Closes all of them.
    pub fn close_all(&mut self) {
        self.list.clear();
        self.shown = 0;
    }

    /// Closes those that ended. Whether there were any.
    pub fn close_ended(&mut self, panel: Panel<'_>) -> bool {
        let before = self.list.len();
        while let Some(index) = self.list.iter().position(|shell| shell.pty().has_ended()) {
            self.close(index, panel);
        }
        self.list.len() < before
    }

    /// Takes the shell shown to the folder the panel shows, if that is another one than before.
    /// One that is not at its prompt stays, and is not taken there later either.
    pub fn follow(&mut self, panel: Panel<'_>) {
        let Some(shell) = self.shown().filter(|shell| shell.seen != panel.shows) else {
            return;
        };
        panel.shows.clone_into(&mut shell.seen);
        if let Some(folder) = panel.folder {
            shell.go_to(folder);
        }
    }

    /// Fits all of them to the size of the pane.
    pub fn resize(&mut self, size: Size) {
        if size != self.size {
            self.size = size;
            self.list.iter_mut().for_each(|shell| shell.resize(size));
        }
    }
}
