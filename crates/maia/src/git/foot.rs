//! The branch at the foot of a panel, and what git is doing there.

use maia_base::say;
use maia_git::act::Doing;
use maia_git::status::Status;
use maia_ui::{icons, line, spinner, style};
use rune::{El, Tx};

use crate::app::App;
use crate::panel::Panel;
use crate::panels::Id;

/// Points a panel needs for the branch to be there beside the rest.
const LEAST: f32 = 300.0;

/// How far a branch and its remote are apart: "↑2 ↓1", or nothing.
pub fn apart(ahead: u32, behind: u32) -> String {
    let part = |sign: &str, count: u32| (count > 0).then(|| format!("{sign}{count}"));
    let parts = [part("\u{2191}", ahead), part("\u{2193}", behind)];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// The same in words: "2 commits to push, 1 commit to pull".
pub fn apart_in_words(ahead: u32, behind: u32) -> String {
    let part = |count: u32, what: &str| {
        let commits = say::count(count as usize, "commit", "commits");
        (count > 0).then(|| format!("{commits} to {what}"))
    };
    let parts = [part(ahead, "push"), part(behind, "pull")];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// What HEAD is on, for people.
pub fn branch_name(status: &Status) -> &str {
    match status.branch() {
        "HEAD" => "No branch",
        name => name,
    }
}

/// Whether the branch is at the foot of `panel`.
pub fn has_branch(panel: &Panel) -> bool {
    panel.wide >= LEAST && !panel.tab().hides_list()
}

/// The key of the branch at the foot of the panel `id`.
pub fn branch_key(id: Id) -> String {
    format!("branch/{id}")
}

/// The branch of what `panel` shows; nothing outside of a work tree or without the room.
pub fn branch(app: &App, panel: &Panel, wide: f32) -> Option<El> {
    let look = &app.look;
    let c = &look.colors;
    let status = panel.tab().status()?;
    if wide < LEAST {
        return None;
    }
    let doing = app.git.changes.doing(status.root());
    let counts = apart(status.ahead(), status.behind());
    let told = match apart_in_words(status.ahead(), status.behind()) {
        none if none.is_empty() => "Branches".to_owned(),
        some => some,
    };
    let is_busy = app.git.changes.is_busy(status.root());
    let sign = if is_busy {
        spinner(look, 12.0, c.quiet)
    } else {
        rune::icon(&icons::GIT_BRANCH, 13.0).color(c.quiet)
    };
    let name = branch_name(status);
    let shown = doing.unwrap_or(name).to_owned();
    let stopped = status.stopped().filter(|_| !is_busy).map(Doing::label);
    let id = panel.id;
    let chip = rune::row()
        .key(branch_key(id))
        .h(24.0)
        .px(6.0)
        .gap(6.0)
        .max_w((wide * 0.4).min(260.0))
        .items_center()
        .radius(look.corner(style::TINY))
        .role("button")
        .child(sign)
        .child(
            line(shown.clone(), style::META, c.quiet)
                .shrink()
                .min_w(0.0),
        )
        .children(stopped.map(|what| line(what, style::META, c.warn)))
        .children((!counts.is_empty()).then(|| line(counts.clone(), style::META, c.ink)));
    let said = [Some(shown.as_str()), stopped, Some(counts.as_str())];
    let said: Vec<&str> = said
        .into_iter()
        .flatten()
        .filter(|it| !it.is_empty())
        .collect();
    let label = format!("{}, {told}", said.join(" "));
    let chip = look.told(look.answers(chip, None), &told, &[]).label(label);
    Some(chip.on_press(move |app: &mut App, tx: &mut Tx| {
        app.panels.focus(id);
        app.branch_menu(Some(branch_key(id)), tx);
    }))
}
