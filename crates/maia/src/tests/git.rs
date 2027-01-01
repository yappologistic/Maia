//! Marks, the branch at the foot, the sheet of branches and what is shared.

use maia_base::can;
use maia_base::tool::Tools;
use maia_config::Command;
use maia_config::settings::IgnoredFiles;

use super::Stage;
use crate::app::App;
use crate::git::demo;

mod base;
mod changes;
mod github;
mod history;
mod leaving;
mod remote;

/// Has `git` among the tools, with the settings of an invented person.
pub(super) fn with_git(folder: &std::path::Path) {
    let settings = folder.join("home.gitconfig");
    std::fs::write(
        &settings,
        "[user]\n\tname = Ada Lovelace\n\temail = ada@example.com\n[init]\n\tdefaultBranch = main\n",
    )
    .unwrap();
    let git = Tools::system().find("git").expect("the tests need git");
    program(
        folder,
        "git",
        &format!(
            "export HOME='{0}' XDG_CONFIG_HOME='{0}' GIT_CONFIG_GLOBAL='{1}'\n\
             export GIT_CONFIG_NOSYSTEM=1\nexec '{2}' \"$@\"",
            folder.display(),
            settings.display(),
            git.display()
        ),
    );
}

/// Puts a shell script where the window looks for tools.
fn program(folder: &std::path::Path, name: &str, script: &str) {
    maia_testkit::stand_in(&folder.join("tools"), name, script);
}

/// Has a program open pages that writes their addresses to the returned file. `None` where the
/// system opens them itself, which no test asks for.
fn opens_pages(stage: &Stage) -> Option<std::path::PathBuf> {
    if can::LIST_OF_PROGRAMS {
        return None;
    }
    let asked = stage.folder.path().join("opened");
    for name in ["xdg-open", "open"] {
        let script = format!(
            "for last; do :; done; echo \"$last\" >> '{0}.all'\n\
             cp '{0}.all' '{0}.part'; mv '{0}.part' '{0}'",
            asked.display()
        );
        stage.tool(name, &script);
    }
    Some(asked)
}

impl Stage {
    /// A window with a repository in the folder `harbor`, which it shows.
    pub(super) fn harbor(make: fn(&std::path::Path, &Tools) -> std::io::Result<()>) -> Self {
        Self::harbor_sized((1180.0, 760.0), make)
    }

    pub(super) fn harbor_sized(
        size: (f32, f32),
        make: fn(&std::path::Path, &Tools) -> std::io::Result<()>,
    ) -> Self {
        let mut stage = Self::prepared(size, &[], |folder| {
            with_git(folder);
            let tools = Tools::stand_ins(&folder.join("tools"));
            make(&folder.join("home/harbor"), &tools).unwrap();
        });
        stage.go("harbor");
        stage
    }

    /// Runs git in the folder `harbor`.
    fn git(&self, args: &[&str]) -> String {
        let tools = self.window.state.engines.around.tools.clone();
        demo::git(&tools, &self.path("harbor"), args, "").unwrap()
    }

    pub(super) fn write_file(&self, name: &str, text: &str) {
        let path = self.path("harbor").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    pub(super) fn pick(&mut self, name: &str) {
        let path = self.path("harbor").join(name);
        self.app().tab_mut().choose_path(&path);
        self.rest();
    }

    /// What was said last.
    fn said(&mut self) -> String {
        let said = self.app().notices.all().last();
        said.map(|notice| notice.words.clone()).unwrap_or_default()
    }
}

/// Lets the window go on until `check` holds.
fn until(stage: &mut Stage, check: impl Fn(&mut Stage) -> bool) {
    for _ in 0..2_000 {
        if check(stage) {
            return;
        }
        stage.rest();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let all = stage.window.elements();
    let texts: Vec<_> = all.iter().filter_map(|el| el.text.clone()).collect();
    panic!("it never came: {texts:?}");
}

/// The key of a part of the page in front.
fn part(stage: &Stage, name: &str) -> String {
    format!("git/{}/{name}", stage.window.state.panels.active())
}

/// Clicks a part of the page in front.
fn tap(stage: &mut Stage, name: &str) {
    let key = part(stage, name);
    stage.click(&key);
}

/// Opens the menu of what the keyboard is at, and takes its line that begins with `words`.
fn from_menu(stage: &mut Stage, words: &str) {
    stage.press("menu");
    take(stage, words);
}

/// The keys of the lines of the open menu that begin with `words` and can be taken.
fn lines_of_menu(stage: &Stage, words: &str) -> Vec<String> {
    let all = stage.window.elements();
    let lines = all.iter().filter(|el| {
        !el.exiting
            && !el.disabled
            && el.role.starts_with("menuitem")
            && el
                .label
                .as_deref()
                .is_some_and(|label| label.starts_with(words))
    });
    lines.filter_map(|el| el.key.clone()).collect()
}

/// Takes the line of the open menu that begins with `words`.
fn take(stage: &mut Stage, words: &str) {
    let lines = lines_of_menu(stage, words);
    let line = lines
        .first()
        .unwrap_or_else(|| panic!("no line {words} to take"));
    let line = line.clone();
    stage.click(&line);
}

/// Whether the open menu has a line that begins with `words` and can be taken.
fn offers(stage: &Stage, words: &str) -> bool {
    !lines_of_menu(stage, words).is_empty()
}
