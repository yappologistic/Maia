//! git itself, asked about one work tree with its settings known: see [`crate::guard`] for what
//! that keeps out.

mod beginning;
mod stream;

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::names::shown;
use maia_base::tool::{Answer, Tool};

pub(crate) use beginning::beginning;
pub(crate) use stream::{Heard, Stream};

use crate::act::Refused;
use crate::guard::{Filters, OwnProgram, Runs, Settings, programs_below, quiet_git};
use crate::repository::{Repository, odd};
use crate::versions::Versions;

/// A question about a big tree on a slow disk still gets its answer.
const PATIENCE: Duration = Duration::from_secs(60);
/// Time git has to take its lock files away when it is stopped in the middle of a change.
const TIDYING: Duration = Duration::from_secs(5);
/// No transport has this name, so nothing is sent or fetched.
const NO_TRANSPORT: &str = "none";
/// The transports that are no commands themselves.
const PLAIN_TRANSPORTS: &str = "https:http:ssh:git:file";

/// One piece of work with git: the settings are read once, at its start.
#[derive(Debug)]
pub(crate) struct Git {
    pub(crate) repository: Repository,
    pub(crate) settings: Settings,
}

impl Git {
    pub(crate) fn open(repository: &Repository) -> io::Result<Self> {
        Ok(Self {
            repository: repository.clone(),
            settings: Settings::read(repository)?,
        })
    }

    /// git for a question. It writes nothing, not even the index, so asking never looks like a
    /// change; and it runs nothing and fetches nothing.
    pub(crate) fn read(&self) -> io::Result<Tool> {
        let tool = quiet_git(&self.repository, &self.settings, Filters::Off)?
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", NO_TRANSPORT)
            .timeout(PATIENCE);
        Ok(without_hooks(&self.repository, tool)?.args([
            "--no-optional-locks",
            "-c",
            "core.quotePath=false",
            "-c",
            "log.showSignature=false",
        ]))
    }

    /// git for something the person opened to look at. As [`Self::read`], but what a partial
    /// clone left on its remote is fetched, unless the repository says with what program.
    pub(crate) fn look(&self) -> io::Result<Tool> {
        let tool = self.read()?;
        let own = self.settings.programs();
        if !self.settings.is_partial() || own.iter().any(|own| own.runs == Runs::OnNetwork) {
            return Ok(tool);
        }
        Ok(tool
            .without_env("GIT_NO_LAZY_FETCH")
            .env("GIT_ALLOW_PROTOCOL", PLAIN_TRANSPORTS))
    }

    /// The bytes git answers a question with, or its complaint in plain words.
    pub(crate) fn ask<A: AsRef<OsStr>>(
        &self,
        args: impl IntoIterator<Item = A>,
    ) -> io::Result<Vec<u8>> {
        settled(self.read()?.args(args).run()?)
    }

    /// The first line of git's answer; `None` when git says no or nothing.
    pub(crate) fn line<A: AsRef<OsStr>>(
        &self,
        args: impl IntoIterator<Item = A>,
    ) -> io::Result<Option<String>> {
        let answer = self.read()?.args(args).run()?;
        let text = answer.text();
        let line = text.lines().next().unwrap_or_default().trim();
        Ok((answer.ok() && !line.is_empty()).then(|| line.to_owned()))
    }

    /// The commit `name` stands for.
    pub(crate) fn commit(&self, name: &str) -> io::Result<Option<String>> {
        let name = format!("{name}^{{commit}}");
        self.line(["rev-parse", "--verify", "-q", "--end-of-options", &name])
    }

    /// The branch HEAD is on; `None` when it is on a commit of its own.
    pub(crate) fn branch(&self) -> io::Result<Option<String>> {
        self.line(["symbolic-ref", "-q", "--short", "HEAD"])
    }

    /// Whether some file is still in conflict.
    pub(crate) fn has_conflicts(&self) -> io::Result<bool> {
        Ok(!self.ask(["ls-files", "-u", "-z"])?.is_empty())
    }

    /// The commit HEAD is on, or the empty tree before the first one: what the index is
    /// compared with.
    pub(crate) fn base(&self) -> io::Result<String> {
        match self.commit("HEAD")? {
            Some(head) => Ok(head),
            None => self.empty_tree(),
        }
    }

    /// The tree without any files.
    pub(crate) fn empty_tree(&self) -> io::Result<String> {
        self.line(["hash-object", "-t", "tree", "--stdin"])?
            .ok_or_else(|| odd("git couldn't read this repository"))
    }

    /// git for a change that would run programs of the kinds in `may_run` and the hooks called
    /// `hooks`. Refused when the repository's own settings name such programs, or it has such
    /// hooks, and `agreed` does not hold every one of them, with their files as they are now.
    /// Refused for good when it would reach a remote and those settings can make commands of
    /// addresses.
    pub(crate) fn change(
        &self,
        may_run: &[Runs],
        hooks: &[&str],
        agreed: &[OwnProgram],
    ) -> Result<Change<'_>, Refused> {
        // Files of a partial clone are fetched when they are written, or a commit is applied.
        let fetches = self.settings.is_partial() && may_run.contains(&Runs::OnFiles);
        let network = fetches || may_run.contains(&Runs::OnNetwork);
        let mut own = self.settings.programs();
        if !may_run.is_empty() {
            // git looks into submodules while it stages, stashes and fetches.
            own.extend(programs_below(&self.repository)?);
        }
        own.retain(|own| may_run.contains(&own.runs) || network && own.runs == Runs::OnNetwork);
        if let Some(own) = own.iter().find(|own| own.is_put_into_addresses()) {
            let why = format!(
                "Its own setting “{}” can turn the address of a remote into a command, so Maia \
                 doesn't reach its remotes",
                shown(&own.setting)
            );
            return Err(odd(why).into());
        }
        if may_run.contains(&Runs::OnGoingOn) {
            own.extend(crate::act::next_steps(&self.repository)?);
        }
        for own in &mut own {
            let within = own.submodule.as_deref().unwrap_or(Path::new(""));
            let folder = self.repository.root().join(within);
            own.versions = Versions::of_command(&folder, &own.command);
        }
        own.extend(crate::hooks::own(&self.repository, &self.settings, hooks)?);
        if !own.iter().all(|own| agreed.contains(own)) {
            return Err(Refused::OwnPrograms(own));
        }
        Ok(Change {
            git: self,
            filters: if may_run.contains(&Runs::OnFiles) {
                Filters::AsSet
            } else {
                Filters::Off
            },
            network,
        })
    }

    /// The file `relative` on the disk, when that cannot lead out of the work tree.
    pub(crate) fn file(&self, relative: &Path) -> io::Result<PathBuf> {
        self.repository
            .inside(relative)
            .ok_or_else(|| odd("That path leads out of the work tree"))
    }
}

/// git with leave to change the work tree.
#[derive(Debug)]
pub(crate) struct Change<'a> {
    git: &'a Git,
    filters: Filters,
    network: bool,
}

/// Whether hooks run. They do where they do at a terminal, once the person has agreed to those of
/// the repository, but nobody expects one from staging a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hooks {
    Off,
    On,
}

impl Change<'_> {
    /// git, ready for the arguments of one step of the change.
    pub(crate) fn tool(&self, hooks: Hooks) -> io::Result<Tool> {
        let mut tool = quiet_git(&self.git.repository, &self.git.settings, self.filters)?
            .timeout(PATIENCE * 2)
            .gently(TIDYING);
        if !self.network {
            tool = tool
                .env("GIT_NO_LAZY_FETCH", "1")
                .env("GIT_ALLOW_PROTOCOL", NO_TRANSPORT);
        }
        if hooks == Hooks::Off {
            tool = without_hooks(&self.git.repository, tool)?;
        }
        Ok(tool.args([
            "-c",
            "core.quotePath=false",
            "-c",
            "advice.detachedHead=false",
        ]))
    }

    /// Runs one quick step without hooks.
    pub(crate) fn run<A: AsRef<OsStr>>(
        &self,
        args: impl IntoIterator<Item = A>,
    ) -> io::Result<String> {
        said(&self.tool(Hooks::Off)?.args(args).run()?)
    }
}

/// Has git look for hooks where there are none on any system: below a file, which it is itself.
fn without_hooks(repository: &Repository, git: Tool) -> io::Result<Tool> {
    let itself = repository.tools.find("git");
    let mut setting = OsString::from("core.hooksPath=");
    setting.push(itself.ok_or_else(|| odd("git is gone"))?);
    Ok(git.arg("-c").arg(setting))
}

/// The answer, or the complaint in plain words.
pub(crate) fn settled(answer: Answer) -> io::Result<Vec<u8>> {
    if answer.ok() {
        Ok(answer.out)
    } else {
        Err(io::Error::other(crate::words::explain(&answer.complaint)))
    }
}

/// What git said after a change. A hook may say why it refused on either stream.
pub(crate) fn said(answer: &Answer) -> io::Result<String> {
    let text = answer.text().trim().to_owned();
    if answer.ok() {
        return Ok(text);
    }
    let all = format!("{}\n{text}", answer.complaint);
    Err(io::Error::other(crate::words::plain(&all)))
}

#[cfg(test)]
mod tests;
