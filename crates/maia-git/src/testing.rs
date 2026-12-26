//! Real repositories for the tests, in a folder of their own and away from the settings of
//! whoever runs them.

use std::fs;
use std::path::{Path, PathBuf};

use maia_base::tool::Tools;
use maia_testkit::{TempFolder, lend_with, script, stand_in};

use crate::Repository;
use crate::paths;

/// A folder with a repository in `tree`, the programs it may run in `bin`, and the settings of
/// an invented person in `settings`.
pub(crate) struct Fixture {
    folder: TempFolder,
    root: PathBuf,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        let folder = TempFolder::new();
        let at = Self {
            root: folder.path().join("tree"),
            folder,
        };
        fs::create_dir(&at.root).unwrap();
        let settings = at.outside("settings");
        fs::write(
            &settings,
            "[user]\n\tname = Ada Lovelace\n\temail = ada@example.com\n\
             [init]\n\tdefaultBranch = main\n[merge]\n\tconflictStyle = merge\n",
        )
        .unwrap();
        let home = at.folder.path().as_os_str();
        let variables = [
            ("HOME", home),
            ("XDG_CONFIG_HOME", home),
            ("GIT_CONFIG_GLOBAL", settings.as_os_str()),
            ("GIT_CONFIG_NOSYSTEM", "1".as_ref()),
        ];
        let is_lent = lend_with(&at.outside("bin"), "git", &variables);
        assert!(is_lent, "the tests need git");
        at.git(&["init", "-q"]);
        at
    }

    /// The top of the work tree.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// A path beside the work tree.
    pub(crate) fn outside(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub(crate) fn tools(&self) -> Tools {
        Tools::stand_ins(&self.outside("bin"))
    }

    pub(crate) fn repository(&self) -> Repository {
        Repository::around(&self.root, &self.tools()).expect("a work tree")
    }

    /// Puts a program that Maia runs where the tools are looked for.
    pub(crate) fn program(&self, name: &str, script: &str) {
        stand_in(&self.outside("bin"), name, script);
    }

    /// A script for git to run, by its name in the settings: there and in a shell a backslash
    /// says something of the letter behind it.
    pub(crate) fn script(&self, name: &str, text: &str) -> String {
        paths::text(&script(&self.outside("scripts"), name, text))
    }

    /// A script that leaves a mark when it runs, and passes its input on.
    pub(crate) fn trap(&self, name: &str) -> String {
        let mark = paths::text(&self.outside(&format!("ran-{name}")));
        self.script(name, &format!("echo x >> '{mark}'; cat"))
    }

    /// Whether the [`Self::trap`] of that name ran.
    pub(crate) fn ran(&self, name: &str) -> bool {
        self.outside(&format!("ran-{name}")).exists()
    }

    pub(crate) fn write(&self, path: &str, text: impl AsRef<[u8]>) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub(crate) fn text(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).unwrap()
    }

    /// Runs git in the work tree, as the person would at a terminal, and gives back its answer.
    pub(crate) fn git(&self, args: &[&str]) -> String {
        self.git_in(&self.root, args)
    }

    pub(crate) fn git_in(&self, folder: &Path, args: &[&str]) -> String {
        let (ok, text) = self.try_git(folder, args);
        assert!(ok, "git {args:?}: {text}");
        text.trim_end().to_owned()
    }

    /// As [`Self::git`], for something that stops at a conflict.
    pub(crate) fn git_fails(&self, args: &[&str]) {
        let (ok, text) = self.try_git(&self.root, args);
        assert!(!ok, "git {args:?} was to fail: {text}");
    }

    fn try_git(&self, folder: &Path, args: &[&str]) -> (bool, String) {
        let tool = self.tools().tool("git").unwrap().within(folder).args(args);
        let answer = tool.run().unwrap();
        let text = format!("{}{}", answer.text(), answer.complaint);
        (answer.ok(), if answer.ok() { answer.text() } else { text })
    }

    /// Writes a file and commits it; the new commit's name.
    pub(crate) fn commit(&self, path: &str, text: &str, subject: &str) -> String {
        self.write(path, text);
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", subject]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// Feeds a stream to `git fast-import`: many commits at once, with the dates it says.
    pub(crate) fn import(&self, stream: impl Into<Vec<u8>>) {
        let tool = self.tools().tool("git").unwrap().within(&self.root);
        let answer = tool.args(["fast-import", "--quiet"]).input(stream).run();
        let answer = answer.unwrap();
        assert!(answer.ok(), "{}", answer.complaint);
    }
}
