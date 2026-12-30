//! What is asked about repositories: before something is lost, before a repository's own
//! programs run, and when git needs to know which way to go.

use std::path::Path;

use maia_base::names::shown;
use maia_base::say;
use maia_git::act::{Finished, Op, Pull, Refused};
use maia_git::{OwnProgram, Repository, Runs};
use maia_ui::{Button, Dialog as Sheet, Kind, icons, line, mono, style, words};
use rune::{Cx, El, Icon, Tx};

use crate::app::App;
use crate::dialog::Dialog;
use crate::git::branches::BranchMenu;
use crate::git::naming::short;

/// The longest trouble that is said in passing. What is longer is shown until it was read.
const PASSING: usize = 90;

/// A change that waits for the person's word.
pub struct Confirm {
    /// The work tree.
    pub repository: Repository,
    /// What is asked.
    pub question: String,
    /// What comes of it.
    pub about: String,
    /// What the button says.
    pub label: &'static str,
    /// Its sign.
    pub icon: &'static Icon,
    /// What is done then.
    pub op: Op,
    /// What heads the trouble, should there be any.
    pub title: String,
}

fn cancel(app: &App, key: &str) -> El {
    Button::new(&app.look, format!("{key}/no"), "Cancel")
        .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
        .el()
}

fn close(app: &mut App, _: &mut Tx) {
    app.close_dialog();
}

impl Dialog for Confirm {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        Sheet::new(look, "confirm", self.question.clone())
            .icon(self.icon)
            .about(self.about.clone())
            .width(440.0)
            .alert()
            .foot([
                cancel(app, "confirm").autofocus(),
                Button::new(look, "confirm/yes", self.label)
                    .kind(Kind::Danger)
                    .on_press(|app: &mut App, _: &mut Tx| {
                        let Some(it) = app.dialog_as::<Self>() else {
                            return;
                        };
                        let (repository, op) = (it.repository.clone(), it.op.clone());
                        let title = it.title.clone();
                        app.close_dialog();
                        app.change_repository(&repository, op, title);
                    })
                    .el(),
            ])
            .el(close)
    }
}

/// What went wrong, in git's own words.
struct Said {
    title: String,
    what: String,
}

impl Dialog for Said {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        Sheet::new(look, "said", self.title.clone())
            .icon(&icons::CIRCLE_ALERT)
            .width(520.0)
            .body([mono(look, self.what.clone())])
            .foot([Button::new(look, "said/ok", "Close")
                .kind(Kind::Main)
                .on_press(close)
                .el()
                .autofocus()])
            .el(close)
    }
}

/// A change that git refused for now, and what it takes to go on.
struct Refusal(Finished);

/// When a program would run.
fn when(runs: Runs) -> &'static str {
    match runs {
        Runs::OnFiles => "when files are read or written",
        Runs::OnMerge => "when files are merged",
        Runs::OnNetwork => "when the remote is reached",
        Runs::OnSigning => "when commits are signed",
        Runs::OnGoingOn => "as the next step",
        Runs::OnHook => "a hook of this repository",
    }
}

fn program(app: &App, root: &Path, program: &OwnProgram) -> El {
    let look = &app.look;
    let c = &look.colors;
    let mut about = format!("{}, {}", program.setting, when(program.runs));
    if let Some(submodule) = &program.submodule {
        about = format!("{about}, in {}", shown(submodule));
    }
    if app.git.agreed_before(root, program) {
        about.push_str(". It changed since you agreed to it");
    }
    rune::col()
        .w_full()
        .gap(2.0)
        .child(mono(look, program.command.clone()).wrap_anywhere())
        .child(words(about, style::META, c.quiet))
}

/// Programs that are named. A repository that is up to something may name any number.
const MOST_NAMED: usize = 20;

/// A button of a question: its key, its name, how it looks, and what is done.
type Way = (&'static str, String, Kind, Op);

impl Refusal {
    /// The title, what it means, and what can be done: a key, a name, how it looks and what is
    /// done instead.
    fn ways(&self) -> (String, String, Vec<Way>) {
        let op = self.0.op.clone();
        match &self.0.result {
            Err(Refused::OwnPrograms(_)) => (
                "Run this repository's own programs?".into(),
                "They came with it, not with your settings. Go on only if you trust where it came \
                 from."
                    .into(),
                vec![("run", "Run Them".into(), Kind::Danger, op)],
            ),
            Err(Refused::Diverged) => (
                "This branch and its remote have both moved on".into(),
                "Merging joins the two with a commit. Rebasing puts your commits after the \
                 remote's, with new names."
                    .into(),
                vec![
                    (
                        "rebase",
                        "Rebase".into(),
                        Kind::Quiet,
                        Op::Pull(Pull::Rebase),
                    ),
                    ("merge", "Merge".into(), Kind::Main, Op::Pull(Pull::Merge)),
                ],
            ),
            Err(Refused::Behind(replace)) => (
                "The remote has commits this branch doesn't".into(),
                format!(
                    "Pull them first, or replace what {} has with this branch. Commits that \
                     only it has are lost there.",
                    replace.upstream()
                ),
                vec![
                    (
                        "replace",
                        "Replace the Remote's".into(),
                        Kind::Danger,
                        Op::PushReplacing(replace.clone()),
                    ),
                    (
                        "pull",
                        "Pull First".into(),
                        Kind::Main,
                        Op::Pull(Pull::ForwardOnly),
                    ),
                ],
            ),
            Err(Refused::Unmerged(branch)) => (
                format!("Delete {} all the same?", branch.name()),
                format!(
                    "It has commits no other branch has. Its last one is {}.",
                    short(branch.at())
                ),
                vec![(
                    "delete",
                    "Delete Anyway".into(),
                    Kind::Danger,
                    Op::DeleteUnmerged(branch.clone()),
                )],
            ),
            _ => (String::new(), String::new(), Vec::new()),
        }
    }
}

impl Dialog for Refusal {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let (title, about, ways) = self.ways();
        let programs = match &self.0.result {
            Err(Refused::OwnPrograms(programs)) => programs.as_slice(),
            _ => &[],
        };
        let rest = programs.len().saturating_sub(MOST_NAMED);
        let more = (rest > 0).then(|| {
            let more = format!("and {} more", say::number(rest as u64));
            line(more, style::META, look.colors.quiet)
        });
        let buttons = ways.into_iter().map(|(key, name, kind, op)| {
            Button::new(look, format!("refusal/{key}"), name)
                .kind(kind)
                .on_press(move |app: &mut App, _: &mut Tx| app.go_on_with(op.clone()))
                .el()
        });
        Sheet::new(look, "refusal", title)
            .icon(if programs.is_empty() {
                &icons::GIT_BRANCH
            } else {
                &icons::SHIELD
            })
            .about(about)
            .width(500.0)
            .alert()
            .body(
                programs
                    .iter()
                    .take(MOST_NAMED)
                    .map(|one| program(app, self.0.repository.root(), one))
                    .chain(more),
            )
            // It comes when git has answered, maybe while something else is typed.
            .foot(std::iter::once(cancel(app, "refusal").autofocus()).chain(buttons))
            .el(close)
    }
}

impl App {
    /// Says what went wrong with a change.
    pub(super) fn say_trouble(&mut self, finished: &Finished) {
        let Err(why) = &finished.result else { return };
        let what = why.to_string();
        let title = finished.title.clone();
        if what.len() <= PASSING && !what.contains('\n') || self.over.dialog.is_some() {
            self.notices.complain(format!("{title}. {what}"));
        } else {
            self.show(Said { title, what });
        }
    }

    /// Asks what it takes to go on with a change that git refused.
    pub(super) fn ask_about(&mut self, finished: Finished) {
        // The menu of branches stays open while it changes them. What is typed there only
        // narrows it down.
        if self.dialog_ref::<BranchMenu>().is_some() {
            self.show(Refusal(finished));
        } else {
            self.show_next(Refusal(finished));
        }
    }

    fn go_on_with(&mut self, op: Op) {
        let Some(Refusal(refused)) = self.dialog_as::<Refusal>() else {
            return;
        };
        let (repository, title) = (refused.repository.clone(), refused.title.clone());
        let programs = match &refused.result {
            Err(Refused::OwnPrograms(programs)) => programs.clone(),
            _ => Vec::new(),
        };
        self.close_dialog();
        self.git.agree(repository.root(), programs);
        self.change_repository(&repository, op, title);
    }
}
