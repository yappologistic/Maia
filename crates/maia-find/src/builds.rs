//! Build output and installed dependencies: Cargo's `target`, `node_modules`, Python environments
//! and caches, `dist` and `build` beside a manifest that makes them, caches of tools.
//!
//! Searches pass them over, and they can be cleared away: whatever made them makes them again.
//! So a folder counts as one only by a name no person gives, or by a name beside the manifest of
//! the tool that writes it there, or by a mark its tool left inside.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use maia_base::Wake;
use maia_base::folder::{self, Kind, Names};
use maia_base::time;
use maia_base::work::{Cancel, CancelOnDrop, start};
use maia_fs::walk::{Folder, Options, on_virtual, walk};

use crate::read::Buffer;
use crate::sized::sized;

/// What made a folder that can be made again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Build {
    /// `node_modules`.
    NodePackages,
    /// `__pycache__`.
    PythonBytecode,
    /// Caches of pytest, mypy, ruff and hypothesis.
    PythonToolCache,
    /// `.tox` and `.nox`.
    PythonTestEnvironments,
    /// A folder with a `pyvenv.cfg` and nothing that Python doesn't put beside it.
    PythonEnvironment,
    /// Cargo's `target`.
    Rust,
    /// Maven's `target`.
    Maven,
    /// `.gradle`.
    GradleCache,
    /// Gradle's `build`.
    Gradle,
    /// `build` or `dist` beside a manifest that writes it.
    Output,
    /// Dart's and Flutter's.
    Dart,
    /// `.next`.
    Next,
    /// `.nuxt` and `.output`.
    Nuxt,
    /// `.svelte-kit`.
    SvelteKit,
    /// `.parcel-cache`.
    Parcel,
    /// `.turbo`.
    Turborepo,
    /// `.angular`.
    Angular,
    /// Zig's.
    Zig,
    /// Mix's `_build` and `deps`.
    Elixir,
    /// Stack's and Cabal's.
    Haskell,
    /// A folder that says it is a cache, by the cache directory standard.
    Cache,
}

impl Build {
    /// What it is called.
    pub fn title(self) -> &'static str {
        match self {
            Self::NodePackages => "Node packages",
            Self::PythonBytecode => "Python bytecode",
            Self::PythonToolCache => "Python tool cache",
            Self::PythonTestEnvironments => "Python test environments",
            Self::PythonEnvironment => "Python environment",
            Self::Rust => "Rust build",
            Self::Maven => "Maven build",
            Self::GradleCache => "Gradle cache",
            Self::Gradle => "Gradle build",
            Self::Output => "Build output",
            Self::Dart => "Dart build",
            Self::Next => "Next.js build",
            Self::Nuxt => "Nuxt build",
            Self::SvelteKit => "SvelteKit build",
            Self::Parcel => "Parcel cache",
            Self::Turborepo => "Turborepo cache",
            Self::Angular => "Angular cache",
            Self::Zig => "Zig build",
            Self::Elixir => "Elixir build",
            Self::Haskell => "Haskell build",
            Self::Cache => "Cache",
        }
    }

    /// What a folder called `name` is, `beside` telling which names its parent has.
    pub fn by_name(name: &[u8], beside: impl Fn(&[u8]) -> bool) -> Option<Self> {
        let any = |names: &[&str]| names.iter().any(|name| beside(name.as_bytes()));
        let node = || any(&["package.json"]);
        let gradle = || {
            any(&[
                "build.gradle",
                "build.gradle.kts",
                "settings.gradle",
                "settings.gradle.kts",
            ])
        };
        Some(match name {
            b"node_modules" => Self::NodePackages,
            b"__pycache__" => Self::PythonBytecode,
            b".pytest_cache" | b".mypy_cache" | b".ruff_cache" | b".hypothesis" => {
                Self::PythonToolCache
            }
            b".tox" | b".nox" => Self::PythonTestEnvironments,
            b"target" if any(&["Cargo.toml"]) => Self::Rust,
            b"target" if any(&["pom.xml"]) => Self::Maven,
            b".gradle" if gradle() => Self::GradleCache,
            b"build" if gradle() => Self::Gradle,
            b"build" | b"dist"
                if any(&["package.json", "pyproject.toml", "setup.py", "setup.cfg"]) =>
            {
                Self::Output
            }
            b"build" if any(&["CMakeLists.txt", "meson.build"]) => Self::Output,
            b"build" | b".dart_tool" if any(&["pubspec.yaml"]) => Self::Dart,
            b".next" if node() => Self::Next,
            b".nuxt" | b".output" if node() => Self::Nuxt,
            b".svelte-kit" if node() => Self::SvelteKit,
            b".parcel-cache" if node() => Self::Parcel,
            b".turbo" if node() => Self::Turborepo,
            b".angular" if node() => Self::Angular,
            b"zig-cache" | b".zig-cache" | b"zig-out" if any(&["build.zig"]) => Self::Zig,
            b"_build" | b"deps" if any(&["mix.exs"]) => Self::Elixir,
            b".stack-work" if any(&["stack.yaml"]) => Self::Haskell,
            b"dist-newstyle" if any(&["cabal.project"]) => Self::Haskell,
            _ => return None,
        })
    }

    /// What a folder is by what it holds.
    fn by_contents(folder: &folder::Folder, names: &Names) -> Option<Self> {
        if names.has(b".git") {
            // Someone's work, whatever else is in it.
            None
        } else if names.has(b"pyvenv.cfg") {
            is_only_environment(names).then_some(Self::PythonEnvironment)
        } else if names.has(b"CACHEDIR.TAG") && is_tagged(folder) {
            Some(Self::Cache)
        } else {
            None
        }
    }

    /// Whether what is in the folder speaks against it being only output. A repository inside is
    /// someone's work, whatever its folder is called; and Cargo always leaves one of a few names,
    /// where "target" is a word a person uses too.
    fn is_belied_by(self, names: &Names) -> bool {
        const CARGO: [&[u8]; 6] = [
            b"CACHEDIR.TAG",
            b".rustc_info.json",
            b"debug",
            b"release",
            b"doc",
            b"package",
        ];
        names.has(b".git") || (self == Self::Rust && !CARGO.iter().any(|name| names.has(name)))
    }
}

/// Whether an environment is all there is. `python -m venv .` makes one in the very folder a person
/// has their program in, and no install brings that back.
fn is_only_environment(names: &Names) -> bool {
    const PARTS: [&[u8]; 20] = [
        b"pyvenv.cfg",
        b"bin",
        b"Scripts",
        b"include",
        b"Include",
        b"lib",
        b"Lib",
        b"lib64",
        b"share",
        b"etc",
        b"man",
        b"doc",
        b"tcl",
        b"local",
        b".gitignore",
        b"CACHEDIR.TAG",
        b".lock",
        b"pip-selfcheck.json",
        b"__pycache__",
        b".DS_Store",
    ];
    (0..names.len()).all(|at| PARTS.contains(&names.name(at)))
}

/// Whether the folder's `CACHEDIR.TAG` begins as the standard says. The name alone is not enough.
fn is_tagged(folder: &folder::Folder) -> bool {
    const SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
    let mut start = Buffer::default();
    folder
        .file(OsStr::new("CACHEDIR.TAG"))
        .is_ok_and(|mut file| start.fill(&mut file, SIGNATURE.len()).is_ok())
        && start.bytes() == SIGNATURE
}

/// Hidden folders looked into anyway: where Python environments usually are.
const ENVIRONMENTS: [&[u8]; 2] = [b".venv", b".env"];

/// Leaves the build output in a folder out of a walk.
pub(crate) fn skip_in(folder: &mut Folder<'_>) {
    for at in 0..folder.names.len() {
        if is_output(folder, at) {
            folder.skip(at);
        }
    }
}

/// Whether the item at `index` is a folder of build output, by its name.
pub fn is_output(folder: &Folder<'_>, index: usize) -> bool {
    folder.names.what(index) == Kind::Folder
        && Build::by_name(folder.names.name(index), |name| folder.names.has(name)).is_some()
}

/// A folder that can be made again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The folder.
    pub path: PathBuf,
    /// What made it.
    pub build: Build,
    /// When it last changed, in seconds since 1970: a build or an install touches it.
    pub modified: Option<i64>,
    /// Bytes in it, once added up.
    pub size: Option<u64>,
}

/// Hands every folder of build output below `root` to `found` as it turns up, from several
/// threads. `root` itself is none. Not entered: what was found, `.git` and other hidden folders
/// but for Python environments, links, and other file systems.
pub fn find(root: &Path, cancel: &Cancel, found: impl Fn(Found) + Sync) {
    if on_virtual(root) {
        return;
    }
    let options = Options {
        hidden: true,
        other_disks: false,
        threads: 0,
    };
    // What is passed down is what the parent makes of the names in it: a folder is judged once
    // it is open, by its name and by what it holds.
    let visit = |folder: &mut Folder<'_>, above: &Arc<[(Vec<u8>, Build)]>, (): &mut ()| {
        let name = folder.path.file_name().unwrap_or_default();
        let name = name.as_encoded_bytes();
        let by_name = above.iter().find(|(known, _)| known == name);
        let build = by_name
            .map(|&(_, build)| build)
            .filter(|build| !build.is_belied_by(folder.names))
            .or_else(|| Build::by_contents(folder.open, folder.names));
        if folder.depth > 0
            && let Some(build) = build
        {
            folder.skip_all();
            let about = folder.open.about();
            found(Found {
                path: folder.path.to_path_buf(),
                build,
                modified: about.ok().map(|about| time::seconds(about.modified)),
                size: None,
            });
            return Arc::default();
        }
        let mut below = Vec::new();
        for at in 0..folder.names.len() {
            if folder.names.what(at) != Kind::Folder {
                continue;
            }
            let name = folder.names.name(at);
            if let Some(build) = Build::by_name(name, |name| folder.names.has(name)) {
                below.push((name.to_vec(), build));
            } else if folder.names.is_private(at) && !ENVIRONMENTS.contains(&name) {
                folder.skip(at);
            }
        }
        below.into()
    };
    // A root that can't be read has nothing to clear away.
    let _ = walk(root, &options, cancel, Arc::default(), visit);
}

/// Whether the folder at `path` still is `build`, asked just before it is cleared away: a folder
/// itself and not a link to one, nothing mounted there, and marked as before.
pub fn is_still(path: &Path, build: Build) -> bool {
    let (Some(above), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    let read = |open: folder::Folder| {
        let mut names = Names::default();
        names.read(&open).map(|()| (open, names))
    };
    let above = folder::Folder::open(above, true).and_then(read);
    let Ok((above, beside)) = above else {
        return false;
    };
    let Ok((open, names)) = above.enter(name).and_then(read) else {
        return false;
    };
    if open.is_mounted() {
        return false;
    }
    let name = name.as_encoded_bytes();
    let by_name = Build::by_name(name, |name| beside.has(name));
    by_name.is_some_and(|now| now == build && !now.is_belied_by(&names))
        || Build::by_contents(&open, &names) == Some(build)
}

/// News of a [`Scan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// A folder, its size not known yet.
    Found(Found),
    /// The size of one found before.
    Size(PathBuf, u64),
}

/// A search for build output in progress, sizes included. Dropping it stops it.
#[derive(Debug)]
pub struct Scan {
    news: Receiver<News>,
    ended: bool,
    _stop: CancelOnDrop,
}

impl Scan {
    /// Looks below `root`.
    pub fn start(root: PathBuf, wake: Wake) -> Self {
        let (tx, news) = channel();
        let cancel = Cancel::new();
        let theirs = cancel.clone();
        start("builds", move || {
            sized(tx, &wake, &theirs, News::Size, |tell| {
                find(&root, &theirs, |found| {
                    tell(found.path.clone(), News::Found(found));
                });
            });
        });
        Self {
            news,
            ended: false,
            _stop: CancelOnDrop(cancel),
        }
    }

    /// Whether everything was said. Ask after [`news`](Self::news): what came last is followed by
    /// no other wake.
    pub fn is_done(&self) -> bool {
        self.ended
    }

    /// What is new since the last call. `None` once everything was said.
    pub fn news(&mut self) -> Option<Vec<News>> {
        if self.ended {
            return None;
        }
        let mut all = Vec::new();
        loop {
            match self.news.try_recv() {
                Ok(news) => all.push(news),
                Err(std::sync::mpsc::TryRecvError::Empty) => return Some(all),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.ended = true;
                    return (!all.is_empty()).then_some(all);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Tree, slashed, until};
    use std::collections::HashMap;

    const TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n# more";

    fn tree() -> Tree {
        let tree = Tree::new();
        for (path, text) in [
            ("rust/Cargo.toml", "[package]\n"),
            ("rust/target/debug/app", &"x".repeat(5000)),
            ("rust/src/target/keep.rs", "a source folder called target"),
            ("shoot/Cargo.toml", ""),
            (
                "shoot/target/arrow.svg",
                "a person's folder beside a manifest",
            ),
            ("web/package.json", "{}"),
            ("web/node_modules/a/index.js", &"y".repeat(3000)),
            ("web/node_modules/a/node_modules/b/i.js", "z"),
            ("web/dist/app.js", "1"),
            ("web/.next/cache/x", "2"),
            ("pages/package.json", "{}"),
            ("pages/dist/.git", "gitdir: ../.git/worktrees/dist"),
            (
                "plain/dist/readme.txt",
                "dist without a manifest is someone's",
            ),
            ("plain/build/notes.txt", "same"),
            ("py/pyproject.toml", ""),
            ("py/.venv/pyvenv.cfg", "home = /usr/bin\n"),
            ("py/.venv/lib/site.py", "s"),
            ("py/env/pyvenv.cfg", ""),
            ("py/pkg/__pycache__/m.pyc", "c"),
            ("py/.pytest_cache/v", "p"),
            ("tool/pyvenv.cfg", "made with `python -m venv .`"),
            ("tool/lib/python3/site.py", "s"),
            ("tool/main.py", "a program that nothing makes again"),
            ("misc/cache/CACHEDIR.TAG", TAG),
            ("misc/clone/CACHEDIR.TAG", TAG),
            ("misc/clone/.git/HEAD", "ref: refs/heads/main"),
            ("misc/other/CACHEDIR.TAG", "not what the standard says"),
            (
                ".hidden/node_modules/x.js",
                "hidden folders are not entered",
            ),
        ] {
            tree.file(path, text);
        }
        tree.link("web/node_modules", "plain/node_modules");
        tree
    }

    #[test]
    fn output_is_known_by_its_name_its_neighbours_and_its_marks() {
        let tree = tree();
        let mut scan = Scan::start(tree.root().to_path_buf(), Wake::none());
        let (mut found, mut sizes) = (Vec::new(), HashMap::new());
        until(|| {
            let Some(news) = scan.news() else {
                return Some(());
            };
            for news in news {
                match news {
                    News::Found(one) => found.push(one),
                    News::Size(path, size) => {
                        sizes.insert(path, size);
                    }
                }
            }
            None
        });
        let mut got: Vec<(String, &str)> = found
            .iter()
            .map(|one| {
                let path = slashed(crate::project::relative(&one.path, tree.root()));
                (path, one.build.title())
            })
            .collect();
        got.sort();
        let wanted = [
            ("misc/cache", "Cache"),
            ("py/.pytest_cache", "Python tool cache"),
            ("py/.venv", "Python environment"),
            ("py/env", "Python environment"),
            ("py/pkg/__pycache__", "Python bytecode"),
            ("rust/target", "Rust build"),
            ("web/.next", "Next.js build"),
            ("web/dist", "Build output"),
            ("web/node_modules", "Node packages"),
        ];
        assert_eq!(got, wanted.map(|(path, kind)| (path.to_owned(), kind)));
        assert_eq!(sizes[&tree.path("rust/target")], 5000);
        assert_eq!(sizes[&tree.path("web/node_modules")], 3001);
        assert_eq!(sizes.len(), found.len(), "every one is added up");
        assert!(found.iter().all(|one| one.modified.is_some()));
    }

    #[test]
    fn what_changed_since_is_no_longer_cleared_away() {
        let tree = tree();
        let still = |path: &str, build| is_still(&tree.path(path), build);
        assert!(still("rust/target", Build::Rust));
        assert!(still("py/env", Build::PythonEnvironment));
        assert!(still("misc/cache", Build::Cache));
        assert!(!still("rust/src/target", Build::Rust));
        assert!(!still("web/dist", Build::Rust), "it is something else");
        assert!(!still("plain/node_modules", Build::NodePackages), "a link");
        std::fs::remove_file(tree.path("rust/Cargo.toml")).unwrap();
        assert!(!still("rust/target", Build::Rust));
        std::fs::remove_file(tree.path("py/env/pyvenv.cfg")).unwrap();
        assert!(!still("py/env", Build::PythonEnvironment));
        assert!(!still("gone/node_modules", Build::NodePackages));
        assert!(!is_still(Path::new("/"), Build::Cache));
        assert!(!still("tool", Build::PythonEnvironment), "a program too");
        assert!(!still("misc/clone", Build::Cache), "someone's work");
        // The folder it is in may be reached by a link, as a home on another disk is.
        if tree.link("web", "linked") {
            assert!(still("linked/dist", Build::Output));
        }
        tree.file("web/dist/.git/HEAD", "ref: refs/heads/main");
        assert!(!still("web/dist", Build::Output), "someone's work is in it");
        assert!(still("web/node_modules", Build::NodePackages));
        tree.folder("borrowed");
        tree.link(tree.path("web/node_modules"), "borrowed/node_modules");
        assert!(!still("borrowed/node_modules", Build::NodePackages));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_mounted_folder_is_told_from_another() {
        let is_mounted = |path| {
            let folder = folder::Folder::open(Path::new(path), true);
            folder.unwrap().is_mounted()
        };
        assert!(is_mounted("/proc") && !is_mounted("/proc/self"));
    }

    #[test]
    fn a_name_counts_only_beside_its_manifest() {
        for (name, beside, build) in [
            ("node_modules", "", Build::NodePackages),
            ("__pycache__", "", Build::PythonBytecode),
            (".ruff_cache", "", Build::PythonToolCache),
            (".tox", "", Build::PythonTestEnvironments),
            ("target", "Cargo.toml", Build::Rust),
            ("target", "pom.xml", Build::Maven),
            (".gradle", "settings.gradle", Build::GradleCache),
            ("build", "build.gradle.kts", Build::Gradle),
            ("dist", "setup.py", Build::Output),
            ("build", "CMakeLists.txt", Build::Output),
            (".dart_tool", "pubspec.yaml", Build::Dart),
            (".next", "package.json", Build::Next),
            (".output", "package.json", Build::Nuxt),
            (".svelte-kit", "package.json", Build::SvelteKit),
            (".parcel-cache", "package.json", Build::Parcel),
            (".turbo", "package.json", Build::Turborepo),
            (".angular", "package.json", Build::Angular),
            ("zig-out", "build.zig", Build::Zig),
            ("deps", "mix.exs", Build::Elixir),
            (".stack-work", "stack.yaml", Build::Haskell),
            ("dist-newstyle", "cabal.project", Build::Haskell),
        ] {
            let of = |known: &str| Build::by_name(name.as_bytes(), |name| name == known.as_bytes());
            assert_eq!(of(beside), Some(build), "{name}");
            assert_eq!(
                of("notes.txt"),
                beside.is_empty().then_some(build),
                "{name}"
            );
        }
    }

    #[test]
    fn a_smart_folder_leaves_output_out() {
        use maia_fs::facts::Nothing;
        use maia_fs::gather::{Gather, Piece};
        use maia_fs::smart::{Finder, SmartFolder};

        let tree = tree();
        tree.file("rust/target/debug/notes.txt", "");
        let smart = SmartFolder {
            root: tree.root().to_path_buf(),
            query: "ext:txt".into(),
            ..SmartFolder::default()
        };
        let tags = Arc::new(maia_fs::tags::Tags::new(Wake::none()));
        let finder = Finder::new(&smart, Arc::new(Nothing), tags, Arc::new(is_output), 0);
        let options = Options {
            hidden: false,
            other_disks: false,
            threads: 2,
        };
        let mut gather = Gather::below(smart.root, options, finder, Wake::none());
        let mut listing = maia_fs::listing::Listing::new(tree.root());
        until(|| {
            while let Some(piece) = gather.take() {
                if let Piece::Part(batch) = piece {
                    listing.push(batch);
                }
            }
            gather.is_done().then_some(())
        });
        let mut found = Vec::new();
        listing.each(0..listing.end(), |_, item| {
            found.push(item.path(Path::new("")));
        });
        found.sort();
        let want = ["plain/build/notes.txt", "plain/dist/readme.txt"];
        assert_eq!(found, want.map(PathBuf::from));
    }
}
