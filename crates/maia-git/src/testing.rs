//! Real repositories for the tests, in a folder of their own and away from the settings of
//! whoever runs them.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use maia_base::tool::Tools;

use crate::Repository;

/// A folder with a repository in `tree`, the programs it may run in `bin`, and the settings of
/// an invented person in `settings`.
pub(crate) struct Fixture {
    folder: PathBuf,
    root: PathBuf,
}

impl Fixture {
    pub(crate) fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
        let folder = temp.join(format!("maia-git-{name}-{}-{number}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("bin")).unwrap();
        let at = Self {
            root: folder.join("tree"),
            folder,
        };
        fs::create_dir(&at.root).unwrap();
        fs::write(
            at.folder.join("settings"),
            "[user]\n\tname = Ada Lovelace\n\temail = ada@example.com\n\
             [init]\n\tdefaultBranch = main\n[merge]\n\tconflictStyle = merge\n",
        )
        .unwrap();
        let git = Tools::system().find("git").expect("the tests need git");
        at.program(
            "git",
            &format!(
                "export HOME='{0}' XDG_CONFIG_HOME='{0}' GIT_CONFIG_GLOBAL='{0}/settings'\n\
                 export GIT_CONFIG_NOSYSTEM=1\nexec '{1}' \"$@\"",
                at.folder.display(),
                git.display()
            ),
        );
        at.git(&["init", "-q"]);
        at
    }

    /// The top of the work tree.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// A path beside the work tree.
    pub(crate) fn outside(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    pub(crate) fn tools(&self) -> Tools {
        Tools::stand_ins(&self.folder.join("bin"))
    }

    pub(crate) fn repository(&self) -> Repository {
        Repository::around(&self.root, &self.tools()).expect("a work tree")
    }

    /// Puts a shell script where the tools are looked for.
    pub(crate) fn program(&self, name: &str, script: &str) -> PathBuf {
        let path = self.folder.join("bin").join(name);
        // Written by another process: a file this one has open for writing, or a child that was
        // just split from it, can't be run.
        let written = Tools::system()
            .tool("sh")
            .unwrap()
            .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
            .arg(&path)
            .input(format!("#!/bin/sh\n{script}\n"))
            .run()
            .unwrap();
        assert!(written.ok(), "{}", written.complaint);
        path
    }

    /// A program that leaves a mark when it runs, and passes its input on.
    pub(crate) fn trap(&self, name: &str) -> String {
        let mark = self.outside(&format!("ran-{name}"));
        let script = format!("echo x >> '{}'; cat", mark.display());
        self.program(name, &script).display().to_string()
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

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}
