//! Where a project starts: the folder that holds its repository or its manifest.
//!
//! Code search looks from there, tasks are read from the folders on the way up to it, and
//! relative paths are written from it.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::work::Cancel;

/// Asks git a question about the work tree at a path, and gives back what it printed.
///
/// A repository can come from anywhere, so what is given here has to run nothing that the
/// repository's own settings name, write nothing, and bound how long and how much git answers.
pub type Git = Arc<dyn Fn(&Path, &[&str], &Cancel) -> io::Result<Vec<u8>> + Send + Sync>;

/// Files that make a folder the top of a project when there is no repository.
pub const MARKERS: &[&str] = &[
    "Cargo.toml",
    "package.json",
    "deno.json",
    "deno.jsonc",
    "pyproject.toml",
    "setup.py",
    "go.mod",
    "composer.json",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
    "CMakeLists.txt",
    "meson.build",
    "build.zig",
    "mix.exs",
    "pubspec.yaml",
    "stack.yaml",
    "Gemfile",
    "Makefile",
    "makefile",
    "GNUmakefile",
    "justfile",
    "Justfile",
    "Taskfile.yml",
];

/// `dir` and the folders above it that may be the top of its project. `home` and `/` are only
/// when `dir` is one of them: a home folder kept in git for its settings is no project.
pub(crate) fn candidates<'a>(dir: &'a Path, home: &'a Path) -> impl Iterator<Item = &'a Path> {
    dir.ancestors()
        .take_while(move |at| *at == dir || (*at != home && at.parent().is_some()))
}

/// The repository `dir` is in: the nearest folder with a `.git`, which is a file in a worktree or
/// a submodule. Neither `home` nor `/` counts for a folder inside it.
pub fn git_root(dir: &Path, home: &Path) -> Option<PathBuf> {
    candidates(dir, home)
        .find(|at| std::fs::symlink_metadata(at.join(".git")).is_ok())
        .map(Path::to_path_buf)
}

/// The top of the project `dir` is in: its repository, else the nearest folder with a manifest,
/// else `dir` itself.
pub fn root(dir: &Path, home: &Path) -> PathBuf {
    git_root(dir, home)
        .or_else(|| {
            candidates(dir, home)
                .find(|at| MARKERS.iter().any(|name| at.join(name).is_file()))
                .map(Path::to_path_buf)
        })
        .unwrap_or_else(|| dir.to_path_buf())
}

/// `path` written from `root` ("src/main.rs"), or whole when it is not below it.
pub fn relative(path: &Path, root: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rest) if !rest.as_os_str().is_empty() => rest.to_string_lossy().into_owned(),
        _ => path.to_string_lossy().into_owned(),
    }
}

/// `path:line`, the way compilers and search tools write a place in a file.
pub fn with_line(path: &str, line: u32) -> String {
    format!("{path}:{line}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Tree;

    #[test]
    fn paths_are_written_from_the_projects_top() {
        let tree = Tree::new("project");
        let home = Path::new("/home/nobody");
        tree.folder("repo/.git");
        tree.file("repo/crates/a/Cargo.toml", "");
        tree.file("repo/crates/a/src/lib.rs", "");
        tree.file("loose/pkg/package.json", "{}");
        tree.folder("loose/pkg/src");
        tree.folder("nothing/here");
        let at = |path: &str| tree.path(path);
        assert_eq!(
            root(&at("repo/crates/a/src"), home),
            at("repo"),
            "the repository beats the nearer manifest"
        );
        assert_eq!(root(&at("loose/pkg/src"), home), at("loose/pkg"));
        assert_eq!(root(&at("nothing/here"), home), at("nothing/here"));
        assert_eq!(git_root(&at("nothing/here"), home), None);
        let file = at("repo/crates/a/src/lib.rs");
        assert_eq!(relative(&file, &at("repo")), "crates/a/src/lib.rs");
        assert_eq!(with_line("src/lib.rs", 12), "src/lib.rs:12");
        assert_eq!(relative(&file, &at("other")), file.to_string_lossy());
        assert_eq!(relative(&file, &file), file.to_string_lossy());
    }

    #[test]
    fn a_home_kept_in_git_is_not_a_project() {
        let tree = Tree::new("project-home");
        tree.folder("home/.git");
        tree.folder("home/notes");
        let home = tree.path("home");
        assert_eq!(git_root(&home.join("notes"), &home), None);
        assert_eq!(root(&home.join("notes"), &home), home.join("notes"));
        assert_eq!(git_root(&home, &home), Some(home.clone()), "asked itself");
    }
}
