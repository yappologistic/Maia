//! Where files are, as text for other programs.

use std::path::{Path, PathBuf};

use maia_base::names::shell_word;
use maia_config::Command;
use maia_find::project;
use rune::Tx;

use super::common::name;
use crate::app::App;

/// `path` as a shell takes it: in quotes when something in it would mean something there.
pub fn quoted(path: &str) -> String {
    let speaks =
        |c: char| c.is_whitespace() || c.is_control() || "'\"$`\\!*?&;|<>()[]{}#~".contains(c);
    if path.contains(speaks) {
        shell_word(path)
    } else {
        path.to_owned()
    }
}

impl App {
    /// Copies the paths or the names of what is chosen, or of the folder itself, one to a line.
    pub(super) fn copy_paths(&mut self, how: Command, tx: &mut Tx) {
        let mut paths = self.tab().targets();
        if paths.is_empty() {
            paths.push(self.tab().path.clone());
        }
        // A drive that is not mounted is its device.
        for path in &mut paths {
            if let Some(device) = crate::place::unmounted(path) {
                *path = PathBuf::from(device);
            }
        }
        if !self.are_text(&paths, how == Command::CopyName) {
            return;
        }
        if how != Command::CopyPathRelative {
            return self.copy_lines(how, &paths, Path::new(""), tx);
        }
        let Some(first) = paths.first().cloned() else {
            return;
        };
        self.with_root(first, move |app, root, tx| {
            app.copy_lines(how, &paths, root, tx);
        });
    }

    /// Gives `copy` the folder that the path of `file` is told from: that of its project, or home.
    /// Not when something else was copied since: that is what is wanted then.
    fn with_root(&mut self, file: PathBuf, copy: impl FnOnce(&mut Self, &Path, &mut Tx) + 'static) {
        self.files.copies += 1;
        let number = self.files.copies;
        let home = self.engines.around.folders.home.clone();
        self.later(
            move || project_or_home_of(&file, &home),
            move |app, root, tx| {
                if app.files.copies == number {
                    copy(app, &root, tx);
                }
            },
        );
    }

    fn copy_lines(&mut self, how: Command, paths: &[PathBuf], root: &Path, tx: &mut Tx) {
        let written = |path: &PathBuf| match how {
            Command::CopyName => name(path),
            Command::CopyPathRaw => path.to_string_lossy().into_owned(),
            Command::CopyPathRelative => project::relative(path, root),
            _ => quoted(&path.to_string_lossy()),
        };
        let lines: Vec<String> = paths.iter().map(written).collect();
        let said = match (how, paths, lines.as_slice()) {
            (Command::CopyName | Command::CopyPathRelative, _, [one]) => one.clone(),
            (_, [one], _) => maia_base::paths::short(one),
            (Command::CopyName, ..) => format!("{} names", lines.len()),
            _ => format!("{} paths", lines.len()),
        };
        self.copy_words(lines.join("\n"), &said, tx);
    }

    /// Copies the whole of `path`, or that as one word of a shell.
    pub fn copy_path(&mut self, path: &Path, in_quotes: bool, tx: &mut Tx) {
        if self.are_text(&[path], false) {
            let words = path.to_string_lossy();
            let words = if in_quotes {
                shell_word(&words)
            } else {
                words.into_owned()
            };
            self.copy_words(words, "the path", tx);
        }
    }

    /// Whether these paths, or just the names, are text. Says so when one is not: what would be
    /// copied then is the path of nothing.
    fn are_text(&mut self, paths: &[impl AsRef<Path>], names: bool) -> bool {
        let is_text = |path: &&Path| match path.file_name().filter(|_| names) {
            Some(name) => name.to_str().is_some(),
            None => path.to_str().is_some(),
        };
        let odd = paths.iter().map(AsRef::as_ref).find(|path| !is_text(path));
        if let Some(odd) = odd {
            self.notices.complain(format!(
                "“{}” can’t be copied as text: not all of it is UTF-8",
                name(odd)
            ));
        }
        odd.is_none()
    }

    /// Copies the path of the file whose line a search has shown, with that line.
    pub(super) fn copy_path_line(&mut self) {
        let here = self.tab().targets();
        let known = self.files.line.clone();
        let Some((path, line)) = known.filter(|(path, _)| here.contains(path)) else {
            let why = "No line is known of that. Search Code finds files with one";
            return self.notices.say(why);
        };
        if !self.are_text(std::slice::from_ref(&path), false) {
            return;
        }
        self.with_root(path.clone(), move |app, root, tx| {
            let words = project::with_line(&project::relative(&path, root), line);
            app.copy_words(words.clone(), &words, tx);
        });
    }

    /// Remembers the line at which something was found in `path`, for the path to be copied with
    /// it and the editor to open there.
    pub fn note_line(&mut self, path: PathBuf, line: u32) {
        self.files.line = Some((path, line));
    }

    /// Copies `words`, and says that `said` was.
    pub fn copy_words(&mut self, words: String, said: &str, tx: &mut Tx) {
        self.files.copies += 1;
        tx.copy(words);
        self.notices.say(format!("Copied {said}"));
    }
}

fn project_or_home_of(path: &Path, home: &Path) -> PathBuf {
    let folder = match path.parent() {
        Some(folder) if !path.is_dir() => folder,
        _ => path,
    };
    project::root(folder, home)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Stage;

    fn copied(stage: &mut Stage, how: Command) -> String {
        stage.run(how);
        stage.copied()
    }

    #[test]
    fn a_path_is_quoted_when_a_shell_would_read_something_in_it() {
        assert_eq!(quoted("/srv/a-b_c.txt"), "/srv/a-b_c.txt");
        assert_eq!(quoted("/a b"), "'/a b'");
        assert_eq!(quoted("/it's $5"), r"'/it'\''s $5'");
        assert_eq!(quoted(r"/x\'; ls"), r"'/x'\\''\''; ls'");
        assert_eq!(quoted("/new\nline"), "'/new\nline'");
    }

    #[test]
    fn each_way_to_write_a_path_is_copied() {
        let mut stage = Stage::new(&["work/.git/", "work/src/my main.rs"]);
        let file = stage.path("work/src/my main.rs");
        let (folder, panel) = (stage.path("work/src"), stage.app().panels.active());
        stage
            .window
            .update(move |app, _| app.go(panel, crate::tab::Moment::new(folder)));
        stage.rest();
        // Nothing is chosen: it is the folder.
        assert_eq!(copied(&mut stage, Command::CopyPathRelative), "src");
        stage.app().tab_mut().choose_path(&file);
        let whole = file.display().to_string();
        assert_eq!(copied(&mut stage, Command::CopyPathRaw), whole);
        assert_eq!(copied(&mut stage, Command::CopyPath), format!("'{whole}'"));
        assert_eq!(copied(&mut stage, Command::CopyName), "my main.rs");
        let relative = "src/my main.rs";
        assert_eq!(copied(&mut stage, Command::CopyPathRelative), relative);
        assert!(stage.shows("Copied src/my main.rs"));
        stage.run(Command::CopyPathLine);
        assert!(stage.shows("No line is known of that"));
        stage.app().note_line(file, 12);
        let line = "src/my main.rs:12";
        assert_eq!(copied(&mut stage, Command::CopyPathLine), line);
    }

    #[test]
    fn a_path_that_is_no_text_is_not_copied_as_another() {
        use std::os::unix::ffi::OsStrExt;
        let mut stage = Stage::new(&["a.txt"]);
        stage.app().tab_mut().choice.clear();
        let odd = std::ffi::OsStr::from_bytes(b"caf\xe9");
        let folder = stage.path("").join(odd);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("b.txt"), "").unwrap();
        stage.run(Command::Refresh);
        stage.app().tab_mut().choose_path(&folder);
        for how in [
            Command::CopyPath,
            Command::CopyPathRaw,
            Command::CopyPathRelative,
            Command::CopyName,
        ] {
            assert_eq!(copied(&mut stage, how), "", "{how:?}");
        }
        assert!(stage.shows("can’t be copied as text"));
        stage
            .window
            .update(|app, tx| app.copy_path(&folder.join("b.txt"), true, tx));
        assert_eq!(stage.copied(), "");
        // The name alone is text.
        let panel = stage.app().panels.active();
        let inside = crate::tab::Moment::at(folder.clone(), folder.join("b.txt"));
        stage.window.update(|app, _| app.go(panel, inside));
        stage.rest();
        assert_eq!(copied(&mut stage, Command::CopyName), "b.txt");
    }
}
