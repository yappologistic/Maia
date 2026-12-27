//! Everything about git in the window. It keeps what is known of the repositories on screen, has
//! changes made in them, and says what came of those.

mod branches;
mod changes;
mod code;
#[cfg(any(test, feature = "pictures"))]
pub mod demo;
mod diff;
mod faces;
mod foot;
mod github;
mod graph;
mod history;
mod marks;
mod menus;
mod naming;
mod page;
mod parts;
mod pills;
mod questions;
mod reader;
#[cfg(any(test, feature = "pictures"))]
pub mod scenes;
mod share;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_base::names::shown;
use maia_config::Command;
use maia_config::settings::IgnoredFiles;
use maia_git::OwnProgram;
use maia_git::Repository;
use maia_git::act::{Changes, Finished, Op, Refused};
use maia_git::branches::Branches;
use maia_git::status::{Ignored, Statuses};
use rune::Tx;

use crate::app::App;
use crate::engines::Engines;
use crate::panel::Panel;

#[cfg(test)]
pub use changes::Changes as ChangesPart;
pub use faces::{Faces, pixels};
pub use foot::{branch as foot_branch, changes as foot_changes};
pub use github::page_of_place;
use page::{GitPage, Part};

#[cfg(test)]
pub use marks::sign_of_mark;
pub use marks::{at_corner, at_end, in_words};
#[cfg(test)]
pub use page::{changes_of as changes_in, reader_of as reader_in};

/// Repositories whose own programs were agreed to. After more than this the first is asked about
/// again.
const MOST_AGREED: usize = 64;

/// Messages of commits that are kept while their page is closed.
const MOST_DRAFTS: usize = 16;

/// What came of work for a list: something to say, or to do.
enum Made {
    /// There is nothing to say.
    Nothing,
    /// It went well.
    Note(String),
    /// It did not.
    Complaint(String),
    /// Text for the clipboard, and what is said of it.
    Copy(String, String),
    /// Files of the work tree at the path have changed.
    Changed(PathBuf, String),
}

/// What the window knows of git.
pub struct Git {
    /// The marks of files, by the folder that shows them.
    pub statuses: Statuses,
    /// Changes that are being made.
    pub changes: Changes,
    /// The pictures of people.
    pub faces: Faces,
    /// Folders on screen, as they were last visited.
    seen: Vec<PathBuf>,
    /// The folders of repositories that are watched for them.
    watched: Vec<PathBuf>,
    errands: Vec<Receiver<Made>>,
    made: Vec<Made>,
    /// The programs of repositories that the person agreed to run, for as long as the window is
    /// open. One that is changed is another one.
    agreed: Vec<(PathBuf, Vec<OwnProgram>)>,
    /// Messages of commits that were typed and not yet used, by work tree.
    drafts: Vec<(PathBuf, [String; 2])>,
    /// The branches as the menu had them last, to show while they are read again.
    branches: Option<(PathBuf, Branches)>,
    github: github::GitHub,
    /// A commit to show once the repository at the path is known.
    wanted: Option<(PathBuf, String)>,
}

impl Git {
    /// Nothing is known yet.
    pub fn new(engines: &Engines) -> Self {
        let (tools, wake) = (&engines.around.tools, || engines.bell.wake());
        let bin = engines.around.bin.clone();
        Self {
            statuses: Statuses::new(tools, Ignored::Listed, wake()),
            changes: Changes::new(move |path| bin.put(path).map(drop), wake()),
            faces: Faces::new(engines),
            seen: Vec::new(),
            watched: Vec::new(),
            errands: Vec::new(),
            made: Vec::new(),
            agreed: Vec::new(),
            drafts: Vec::new(),
            branches: None,
            github: github::GitHub::default(),
            wanted: None,
        }
    }

    /// The folders of repositories to watch, where commits and stagings are seen.
    pub fn watched(&self) -> &[PathBuf] {
        &self.watched
    }

    /// The person agreed that the repository at `root` runs these.
    fn agree(&mut self, root: &Path, programs: Vec<OwnProgram>) {
        if programs.is_empty() {
            return;
        }
        if let Some((_, known)) = self.agreed.iter_mut().find(|(at, _)| at == root) {
            known.retain(|known| !programs.iter().any(|now| now.is_same(known)));
            known.extend(programs);
            return;
        }
        if self.agreed.len() >= MOST_AGREED {
            self.agreed.remove(0);
        }
        self.agreed.push((root.to_owned(), programs));
    }

    /// What the person agreed that the repository at `root` runs.
    fn agreed_to(&self, root: &Path) -> &[OwnProgram] {
        let known = self.agreed.iter().find(|(at, _)| at == root);
        known.map_or(&[], |(_, programs)| programs)
    }

    /// Whether the person agreed that the repository at `root` runs `program` as it was before.
    fn agreed_before(&self, root: &Path, program: &OwnProgram) -> bool {
        let mut known = self.agreed_to(root).iter();
        known.any(|known| known.is_same(program) && known != program)
    }

    /// The message that was typed for the next commit in the work tree at `root`.
    fn draft(&self, root: &Path) -> Option<[String; 2]> {
        let draft = self.drafts.iter().find(|(at, _)| at == root);
        draft.map(|(_, draft)| draft.clone())
    }

    /// Keeps it for as long as the window is open. An empty one is forgotten.
    fn keep_draft(&mut self, root: PathBuf, draft: [String; 2]) {
        self.drafts.retain(|(at, _)| *at != root);
        if draft.iter().any(|text| !text.trim().is_empty()) {
            if self.drafts.len() >= MOST_DRAFTS {
                self.drafts.remove(0);
            }
            self.drafts.push((root, draft));
        }
    }

    fn errand(&mut self, engines: &Engines, work: impl FnOnce() -> Made + Send + 'static) {
        self.errands.push(engines.long_errand(work));
    }

    fn take_in(&mut self) {
        let made = &mut self.made;
        self.errands.retain(|answer| match answer.try_recv() {
            Ok(new) => {
                made.push(new);
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => false,
        });
    }

    /// Whether something is on its way that will change what is on screen.
    #[cfg(any(test, feature = "pictures"))]
    pub fn is_busy(&self) -> bool {
        self.statuses.is_busy() || !self.errands.is_empty()
    }

    /// Whether a change is being made; what comes of it is taken in with the next frame.
    #[cfg(test)]
    pub fn is_changing(&self) -> bool {
        self.changes.busy().next().is_some()
    }
}

impl App {
    pub(crate) fn run_git(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::GitBranches => self.branch_menu(None, tx),
            Command::GitHistory => self.toggle_git_page(Part::History),
            Command::GitChanges => self.toggle_git_page(Part::Changes),
            Command::GitSearch => self.search_history(tx),
            Command::GitHubProfile => self.show_github(),
            Command::OnlyChanged => self.toggle_only_changed(),
            Command::CopyCodeBlocks => self.copy_code_blocks(),
            Command::CopyWebLink => self.web_links(false),
            Command::OpenWebLink => self.web_links(true),
            Command::GitIgnore => self.ignore(false),
            Command::GitIgnoreExt => self.ignore(true),
            _ => return false,
        }
        true
    }

    /// Whether a command of git's has something to do; `None` for all others. Run all the same, it
    /// says what is missing.
    pub(crate) fn fits_git(&self, command: Command) -> Option<bool> {
        let tab = self.tab();
        match command {
            Command::GitHistory
            | Command::GitChanges
            | Command::GitBranches
            | Command::GitSearch
            | Command::OnlyChanged
            | Command::CopyWebLink
            | Command::OpenWebLink => Some(tab.status().is_some()),
            Command::GitIgnore | Command::GitIgnoreExt => {
                Some(tab.status().is_some() && self.has_targets())
            }
            Command::CopyCodeBlocks => Some(tab.is_real()),
            _ => None,
        }
    }

    /// Whether what a command of git's turns on is on.
    pub(crate) fn on_git(&self, command: Command) -> Option<bool> {
        match command {
            Command::OnlyChanged => Some(self.tab().only_changed),
            Command::GitHistory => Some(self.shows_git_page(Part::History)),
            Command::GitChanges => Some(self.shows_git_page(Part::Changes)),
            _ => None,
        }
    }

    fn toggle_only_changed(&mut self) {
        if self.tab().status().is_none() {
            return self.not_in_a_repository();
        }
        let on = !self.tab().only_changed;
        self.tab_mut().show_only_changed(on);
        self.notices.say(if on {
            "Showing only changed files"
        } else {
            "Showing every file"
        });
    }

    /// Has a change made in `repository`. `title` heads what is said if it goes wrong.
    pub(crate) fn change_repository(
        &mut self,
        repository: &Repository,
        op: Op,
        title: impl Into<String>,
    ) {
        let agreed = self.git.agreed_to(repository.root()).to_vec();
        let writes = &self.engines.writes;
        let held = if let Some(doing) = op.doing() {
            writes.begin_long(doing.trim_end_matches('\u{2026}').to_owned())
        } else {
            let folder = repository.root().file_name().unwrap_or_default();
            writes.begin(format!("Changing “{}”", shown(folder)))
        };
        let changes = &mut self.git.changes;
        if !changes.ask(repository, op, title, agreed, held) {
            let why = "git is still busy with what was asked before";
            self.notices.complain(why);
        }
    }

    /// Something changed at `path`, which a watcher saw or Maia did.
    pub(crate) fn repository_changed(&self, path: &Path) {
        self.git.statuses.changed(path);
    }

    /// Takes in what git said, without what needs the window.
    pub(crate) fn poll_statuses(&mut self) -> bool {
        let shown = self.settings.git_ignored;
        self.git.statuses.list_ignored(match shown {
            IgnoredFiles::Show => Ignored::LeftOut,
            IgnoredFiles::Dim | IgnoredFiles::Hide => Ignored::Listed,
        });
        let mut front = Vec::new();
        let (mut changed, mut watched) = (false, Vec::new());
        for panel in self.panels.iter_mut() {
            let tab = panel.tab_mut();
            if !tab.is_real() || tab.smart.is_some() {
                changed |= tab.set_status(None, false);
                continue;
            }
            if !self.git.seen.contains(&tab.path) {
                self.git.statuses.visit(&tab.path);
            }
            front.push(tab.path.clone());
            // While a folder is looked up, what holds above it is shown.
            let status = self.git.statuses.of(&tab.path);
            if status.is_some() || self.git.statuses.is_known(&tab.path) {
                changed |= tab.set_status(status, shown == IgnoredFiles::Hide);
            }
            watched.extend(self.git.statuses.git_folder(&tab.path));
        }
        self.git.seen = front;
        if watched != self.git.watched {
            self.git.watched = watched;
            self.rewatch();
        }
        self.git.take_in();
        changed
    }

    /// Asks everything about git for what is new. True when something on screen has changed.
    pub(crate) fn poll_git(&mut self, tx: &mut Tx) -> bool {
        let mut changed = self.poll_statuses();
        self.show_wanted_commit(tx);
        changed |= self.git.faces.poll(self.settings.github_pictures);
        for finished in self.git.changes.finished() {
            self.repository_changed(finished.repository.root());
            self.reread_branches();
            self.tell_git_pages(&finished);
            self.change_is_over(finished);
            changed = true;
        }
        for made in std::mem::take(&mut self.git.made) {
            changed = true;
            match made {
                Made::Nothing => {}
                Made::Note(note) => self.notices.say(note),
                Made::Complaint(why) => self.notices.complain(why),
                Made::Copy(text, note) => {
                    tx.copy(text);
                    self.notices.say(note);
                }
                Made::Changed(root, note) => {
                    self.repository_changed(&root);
                    self.notices.say(note);
                }
            }
        }
        changed
    }

    /// Pages show what a change has made of their repository, those behind others too.
    fn tell_git_pages(&mut self, finished: &Finished) {
        let is_commit = matches!(finished.op, Op::Commit { .. });
        if is_commit && finished.result.is_ok() {
            let root = finished.repository.root().to_owned();
            self.git.keep_draft(root, Default::default());
        }
        let tabs = self.panels.iter_mut().flat_map(Panel::tabs_mut);
        for page in tabs.filter_map(|tab| tab.page.as_deref_mut()) {
            let page: &mut dyn std::any::Any = page;
            if let Some(page) = page.downcast_mut::<GitPage>() {
                page.finished(finished);
            }
        }
    }

    /// Says what came of a change, or asks what it takes to go on.
    fn change_is_over(&mut self, finished: Finished) {
        if finished.result.is_err() {
            self.stay();
        }
        match &finished.result {
            Ok(said) if said.is_empty() => {}
            // The lists show that.
            Ok(_) if finished.op.is_staging() && self.shows_git_page(Part::Changes) => {}
            Ok(said) => self.notices.say(said.clone()),
            Err(Refused::Conflicts) => {
                let root = finished.repository.root();
                if self.tab().status().is_some_and(|it| it.root() == root) {
                    self.open_changes();
                }
                self.notices
                    .say("Stopped at conflicts. Settle them in Changes");
            }
            Err(Refused::Because(_)) => self.say_trouble(&finished),
            Err(_) => self.ask_about(finished),
        }
    }
}
