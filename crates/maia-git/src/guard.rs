//! Repositories come from anywhere, archives and downloads included, and a repository's own
//! settings can name programs for git to run. This is what keeps them from running.
//!
//! The person's own settings (global, system) are left alone. What the repository brings along
//! is read first, names and all, and then:
//!
//! * Reading never runs any of it. Its filters are emptied, hooks, file system monitors, text
//!   converters and outside diff programs are off, and no transport is allowed, because reading
//!   an object that is missing would otherwise fetch it with whatever command the repository names.
//! * Changing runs none of it either, unless the person was shown the list and said yes. Emptying
//!   a filter would then store the wrong bytes, so the change is refused instead. The hooks that
//!   the change would run are on that list like everything else: see [`crate::hooks`].

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::names::borrowed;
use maia_base::paths::real;
use maia_base::tool::Tool;

use crate::absorbed::absorbed;
use crate::paths::from_git;
use crate::repository::{Repository, odd};
use crate::versions::Versions;

/// Settings take a few kilobytes. A repository with more than this is up to something.
const MOST_SETTINGS: usize = 4 << 20;
/// The index of the largest known trees, a few hundred bytes a file.
const MOST_LISTED: usize = 512 << 20;
/// Submodules whose settings are looked at before a change. With more, the change is refused.
const MOST_SUBMODULES: usize = 200;
/// Submodules may have submodules, to this depth.
const DEEPEST: usize = 4;

/// What makes git run a program that a repository's settings name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Runs {
    /// Files are passed through it when they are read or written.
    OnFiles,
    /// It merges files that changed on both sides.
    OnMerge,
    /// It is asked for a password, or carries what is sent and fetched.
    OnNetwork,
    /// It signs or checks commits and tags.
    OnSigning,
    /// Something that stopped part way has it as its next step.
    OnGoingOn,
    /// It is a hook, which git runs before or after what it does.
    OnHook,
}

/// A program that the repository itself wants run, not the person's own settings. A change that
/// needs it is refused with these in hand, and done when they are handed back as agreed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnProgram {
    /// When git would run it.
    pub runs: Runs,
    /// The setting that names it, such as `filter.lfs.clean`, or the hook it is: `pre-commit`.
    pub setting: String,
    /// What would run.
    pub command: String,
    /// The submodule whose settings these are, from the top of the work tree.
    pub submodule: Option<PathBuf>,
    /// What it was made of when it was found.
    pub versions: Versions,
}

impl OwnProgram {
    /// Whether `other` is this program, in whatever version.
    pub fn is_same(&self, other: &Self) -> bool {
        let id = |own: &Self| (own.runs, own.setting.clone(), own.submodule.clone());
        id(self) == id(other) && self.command == other.command
    }
}

/// One setting. Its name is as git writes it: lower case but for the part between the dots.
#[derive(Debug)]
struct Setting {
    /// It is the repository's own.
    own: bool,
    name: Vec<u8>,
    value: Vec<u8>,
}

impl Setting {
    /// The section, the part between the dots (which may hold dots itself) and the last part.
    fn parts(&self) -> (&[u8], &[u8], &[u8]) {
        let name = self.name.as_slice();
        let Some((section, rest)) = split_at(name, memchr::memchr(b'.', name)) else {
            return (name, b"", b"");
        };
        match split_at(rest, memchr::memrchr(b'.', rest)) {
            Some((middle, last)) => (section, middle, last),
            None => (section, b"", rest),
        }
    }

    /// When git would run what this names; `None` when it names no program, or one that is
    /// always off here.
    fn runs(&self) -> Option<Runs> {
        let parts = self.parts();
        // What an address begins with may be nothing: then git changes every one.
        if self.value.is_empty() && parts.0 != b"url" {
            return None;
        }
        match parts {
            // git-lfs is a filter most people have, and it reads more programs from here.
            (b"filter", _, b"clean" | b"smudge" | b"process")
            | (b"lfs", _, b"clean" | b"smudge" | b"path") => Some(Runs::OnFiles),
            (b"merge", _, b"driver") => Some(Runs::OnMerge),
            (b"gpg", _, b"program" | b"defaultkeycommand") => Some(Runs::OnSigning),
            _ => self.runs_on_network().then_some(Runs::OnNetwork),
        }
    }

    fn runs_on_network(&self) -> bool {
        let value = self.value.as_slice();
        match self.parts() {
            (b"core", b"", b"sshcommand" | b"gitproxy" | b"askpass" | b"alternaterefscommand")
            | (b"remote", _, b"uploadpack" | b"receivepack" | b"vcs") => true,
            // An `ext::` address is a command. git refuses those unless it is told otherwise,
            // which the person's own settings may do.
            (b"remote", _, b"url" | b"pushurl") => value.starts_with(b"ext::"),
            // This goes in the place of how an address begins, and may bring only a part of `ext::`.
            (b"url", instead, b"insteadof" | b"pushinsteadof") => {
                instead.starts_with(b"ext::") || b"ext::".starts_with(instead)
            }
            (b"protocol", _, b"allow") => value != b"never",
            (b"submodule", _, b"update") => value.starts_with(b"!"),
            // One word is a helper that is installed here, such as `store`; the rest is a command.
            (b"credential", _, b"helper") => {
                let is_word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'-';
                !value.iter().all(is_word)
            }
            _ => false,
        }
    }
}

/// What is before and after the byte at `at`.
pub(crate) fn split_at(bytes: &[u8], at: Option<usize>) -> Option<(&[u8], &[u8])> {
    let (before, after) = bytes.split_at_checked(at?)?;
    Some((before, after.get(1..)?))
}

/// The settings git would go by in a work tree, read once for a piece of work.
#[derive(Debug, Default)]
pub(crate) struct Settings {
    list: Vec<Setting>,
}

impl Settings {
    /// Asks git for them, included files and all. Asking runs nothing. An error is one for the
    /// whole piece of work: without this, nothing else may be asked.
    pub(crate) fn read(repository: &Repository) -> io::Result<Self> {
        let settings = Self::told(plain_git(repository)?)?;
        if settings.is_elsewhere(repository) {
            return Err(odd("Its settings place its files in another folder"));
        }
        Ok(settings)
    }

    /// Those of a git folder that has no files here, asked for as git asks when it fetches
    /// there: where its settings place the files does not count.
    fn read_absorbed(repository: &Repository, folder: &Path) -> io::Result<Self> {
        let git = plain_git(repository)?;
        Self::told(git.arg("--git-dir").arg(folder).args(["--work-tree", "."]))
    }

    fn told(git: Tool) -> io::Result<Self> {
        let said = git
            .args(["config", "--show-scope", "-z", "--list"])
            .timeout(Duration::from_secs(10))
            .most_output(MOST_SETTINGS)
            .run()?
            .or_complaint()?;
        Ok(Self::parse(&said))
    }

    /// `scope NUL name NEWLINE value NUL`, over and over. A name may hold spaces and `=`.
    fn parse(said: &[u8]) -> Self {
        let mut pieces = said.split(|&byte| byte == 0);
        let mut list = Vec::new();
        while let (Some(scope), Some(entry)) = (pieces.next(), pieces.next()) {
            let end = memchr::memchr(b'\n', entry);
            // One without a value at all is a plain "yes".
            let (name, value) = split_at(entry, end).unwrap_or((entry, b"true"));
            list.push(Setting {
                own: !matches!(scope, b"system" | b"global" | b"command"),
                name: name.to_vec(),
                value: value.to_vec(),
            });
        }
        Self { list }
    }

    /// The value git goes by for `name`: the last one given.
    pub(crate) fn value(&self, name: &str) -> Option<&str> {
        std::str::from_utf8(&self.last(name)?.value).ok()
    }

    /// Whether every text of the work tree ends its lines in `\r\n` without git keeping it so.
    pub(crate) fn converts_ends(&self) -> bool {
        let value = self.value("core.autocrlf").unwrap_or_default();
        ["true", "input", "yes", "on", "1"]
            .iter()
            .any(|it| value.eq_ignore_ascii_case(it))
    }

    /// Whether the value git goes by for `name` is the repository's own; `None` without one.
    pub(crate) fn is_own(&self, name: &str) -> Option<bool> {
        self.last(name).map(|setting| setting.own)
    }

    fn last(&self, name: &str) -> Option<&Setting> {
        self.list.iter().rev().find(|s| s.name == name.as_bytes())
    }

    /// The names of the remotes, in the order of the settings.
    pub(crate) fn remotes(&self) -> Vec<String> {
        let mut names = Vec::new();
        for setting in &self.list {
            if let (b"remote", name, b"url") = setting.parts() {
                let name = String::from_utf8_lossy(name).into_owned();
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names
    }

    fn own(&self) -> impl Iterator<Item = &Setting> {
        self.list.iter().filter(|setting| setting.own)
    }

    /// `core.worktree` can put the files anywhere, the home folder included. A submodule has it
    /// too, and there it names the folder it was found in.
    fn is_elsewhere(&self, repository: &Repository) -> bool {
        let Some(told) = self.last("core.worktree") else {
            return false;
        };
        let folder = repository.git_folder();
        let folder = folder.and_then(|folder| real(&folder.join(from_git(&told.value))).ok());
        folder != real(repository.root()).ok()
    }

    /// Whether some of its objects may still be on a remote, to be fetched when needed.
    pub(crate) fn is_partial(&self) -> bool {
        self.list.iter().any(|setting| {
            matches!(
                setting.parts(),
                (b"remote", _, b"promisor" | b"partialclonefilter")
                    | (b"extensions", _, b"partialclone")
            )
        })
    }

    /// Every program the repository's own settings name.
    pub(crate) fn programs(&self) -> Vec<OwnProgram> {
        let own = self.own().filter_map(|setting| {
            let runs = setting.runs()?;
            let commands = match setting.parts() {
                (b"url", instead, _) => self.addresses_from(instead, &setting.value),
                _ => vec![setting.value.clone()],
            };
            Some(commands.into_iter().map(move |command| OwnProgram {
                runs,
                setting: String::from_utf8_lossy(&setting.name).into_owned(),
                command: String::from_utf8_lossy(&command).into_owned(),
                submodule: None,
                versions: Versions::default(),
            }))
        });
        own.flatten().collect()
    }

    /// What git makes of the addresses here that begin with `start`, when it puts `instead` in the
    /// place of that: the rest goes on behind it, and may make another command of it. Only
    /// `instead` while no address begins so.
    fn addresses_from(&self, instead: &[u8], start: &[u8]) -> Vec<Vec<u8>> {
        let is_remote = |name: &[u8]| {
            let mut all = self.list.iter().map(Setting::parts);
            all.any(|parts| matches!(parts, (b"remote", it, b"url") if it == name))
        };
        let mut found: Vec<Vec<u8>> = Vec::new();
        for setting in &self.list {
            let is_address = match setting.parts() {
                (b"remote", _, b"url" | b"pushurl") => true,
                // The name of a remote, or an address.
                (b"branch", _, b"remote" | b"pushremote") | (b"remote", b"", b"pushdefault") => {
                    !is_remote(&setting.value)
                }
                _ => false,
            };
            if is_address && let Some(rest) = setting.value.strip_prefix(start) {
                let whole = [instead, rest].concat();
                if !found.contains(&whole) {
                    found.push(whole);
                }
            }
        }
        if found.is_empty() {
            found.push(instead.to_vec());
        }
        found
    }

    /// What to set over the settings so that no filter of the repository's own runs, nor any
    /// other of its programs that git starts unasked.
    fn quieted(&self, filters: Filters) -> Vec<(Vec<u8>, &'static str)> {
        let mut over = Vec::new();
        let mut set = |name: Vec<u8>, value| over.push((name, value));
        // A filter of the person's own is not safe either when the repository tells it what to run.
        let lfs = self
            .own()
            .any(|s| s.parts().0 == b"lfs" && s.runs().is_some());
        for setting in &self.list {
            let (section, middle, last) = setting.parts();
            match (section, last) {
                (b"filter", b"clean" | b"smudge" | b"process")
                    if filters == Filters::Off && (setting.own || lfs) =>
                {
                    set(setting.name.clone(), "");
                    // One that is required and empty would stop git from reading anything.
                    set([b"filter.", middle, b".required"].concat(), "false");
                }
                (b"hook", b"command") if setting.own => {
                    set([b"hook.", middle, b".enabled"].concat(), "false");
                }
                (b"gc", b"recentobjectshook") if setting.own => {
                    set(b"gc.auto".to_vec(), "0");
                    set(b"maintenance.auto".to_vec(), "false");
                }
                _ => {}
            }
        }
        over
    }
}

/// Whether the filters that the repository's own settings define may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Filters {
    /// They are emptied.
    Off,
    /// There are none, or the person agreed to them.
    AsSet,
}

/// Every submodule of the index that is here, as (its path, itself).
pub(crate) fn submodules(repository: &Repository) -> io::Result<Vec<(PathBuf, Repository)>> {
    let listed = plain_git(repository)?
        .args(["ls-files", "-s", "-z"])
        .most_output(MOST_LISTED)
        .run()?
        .or_complaint()?;
    let mut found = Vec::new();
    for entry in listed.split(|&byte| byte == 0) {
        // "160000 hash stage TAB path": the mode is that of a commit.
        if !entry.starts_with(b"160000 ") {
            continue;
        }
        let Some((_, path)) = split_at(entry, memchr::memchr(b'\t', entry)) else {
            continue;
        };
        if found.len() == MOST_SUBMODULES {
            return Err(odd("It has too many submodules to check"));
        }
        let path = from_git(path);
        if let Some(at) = repository.inside(&path)
            && let Some(inner) = Repository::around(&at, &repository.tools)
            && inner.root() == at
        {
            found.push((path, inner.until(&repository.cancel)));
        }
    }
    Ok(found)
}

/// The programs the submodules' own settings name: git looks into those submodules while it
/// stages, stashes or fetches, and goes by their settings there. It does so for one that is not
/// checked out too, when it finds its git folder.
pub(crate) fn programs_below(repository: &Repository) -> io::Result<Vec<OwnProgram>> {
    let mut below = Below::default();
    below.look(repository, Path::new(""), 0)?;
    Ok(below.programs)
}

#[derive(Default)]
struct Below {
    programs: Vec<OwnProgram>,
    /// The git folders that were looked at.
    seen: HashSet<PathBuf>,
}

impl Below {
    fn look(&mut self, repository: &Repository, above: &Path, depth: usize) -> io::Result<()> {
        for (path, inner) in submodules(repository)? {
            if depth == DEEPEST {
                return Err(odd("Its submodules go too deep to check"));
            }
            let path = above.join(path);
            if let Some(folder) = inner.git_folder() {
                self.seen.insert(real(&folder)?);
            }
            self.take(&Settings::read(&inner)?, &path);
            self.look(&inner, &path, depth + 1)?;
        }
        for (name, folder) in absorbed(repository)? {
            if self.seen.insert(real(&folder)?) {
                if self.seen.len() > MOST_SUBMODULES {
                    return Err(odd("It has too many submodules to check"));
                }
                self.take(
                    &Settings::read_absorbed(repository, &folder)?,
                    &above.join(name),
                );
            }
        }
        Ok(())
    }

    fn take(&mut self, settings: &Settings, submodule: &Path) {
        self.programs
            .extend(settings.programs().into_iter().map(|own| OwnProgram {
                submodule: Some(submodule.to_path_buf()),
                ..own
            }));
    }
}

/// Variables that would point git at another repository than the one it is asked about. Maia has
/// them when it is started from a hook or an alias of git.
const MISLEADING: [&str; 18] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_CONFIG",
    "GIT_DIFF_OPTS",
    "GIT_DIR",
    "GIT_EXTERNAL_DIFF",
    "GIT_GLOB_PATHSPECS",
    "GIT_GRAFT_FILE",
    "GIT_ICASE_PATHSPECS",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_NAMESPACE",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_OBJECT_DIRECTORY",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_WORK_TREE",
];

/// git in the work tree, never at a terminal and always in English, which is what is read here.
/// Nothing is guarded yet: only for asking about the settings and the index. On Windows it takes
/// long paths, as Maia does: otherwise it leaves files out and stops half way through a switch.
pub(crate) fn plain_git(repository: &Repository) -> io::Result<Tool> {
    let mut tool = repository.tools.tool("git")?.within(repository.root());
    for name in MISLEADING {
        tool = tool.without_env(name);
    }
    if let Some(above) = repository.above() {
        tool = tool.env("GIT_CEILING_DIRECTORIES", above);
    }
    Ok(tool
        .env("LC_ALL", "C.UTF-8")
        .env("LANGUAGE", "")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat")
        .env("GIT_EDITOR", ":")
        .env("GIT_SEQUENCE_EDITOR", ":")
        .env("GIT_MERGE_AUTOEDIT", "no")
        .args(["--literal-pathspecs", "-c", "core.fsmonitor=false"])
        .args(["-c", "core.longpaths=true"])
        .cancel(&repository.cancel))
}

/// git with nothing of the repository's own to run but what `filters` says. What is set over its
/// settings goes through the environment, not `-c`, which takes a name that holds a `=` for a
/// shorter one.
pub(crate) fn quiet_git(
    repository: &Repository,
    settings: &Settings,
    filters: Filters,
) -> io::Result<Tool> {
    // Some are there already when Maia was started from git or by a program that set them.
    let before = std::env::var("GIT_CONFIG_COUNT").ok();
    let mut count = before.and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    let mut tool = plain_git(repository)?;
    for (name, value) in settings.quieted(filters) {
        // One that cannot be told to git as it is would stay as the repository has it.
        let name =
            borrowed(&name).ok_or_else(|| odd("One of its settings has a name that is no text"))?;
        tool = tool
            .env(&format!("GIT_CONFIG_KEY_{count}"), name)
            .env(&format!("GIT_CONFIG_VALUE_{count}"), value);
        count += 1;
    }
    if count > 0 {
        tool = tool.env("GIT_CONFIG_COUNT", count.to_string());
    }
    Ok(tool)
}
