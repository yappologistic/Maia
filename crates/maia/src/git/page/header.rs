//! What stands above both parts: the branch, the parts, and what a remote is asked.

use maia_git::act::{Op, Pull};
use maia_ui::{Button, IconButton, Kind, Segments, icons, line, live_text, spinner, style};
use rune::{El, Icon, Tx};

use super::{GitPage, Part, page_mut};
use crate::app::App;
use crate::git::foot::{apart, apart_in_words, branch_name};
use crate::page::buttons;
use crate::panels::Id;

/// Below this width the remote is asked from the menu of branches only.
const ROOMY: f32 = 560.0;
/// Below this one the branch is a sign without its name, which the foot of the list has too.
const TIGHT: f32 = 440.0;
/// Below this one so are the parts.
const NARROW: f32 = 340.0;

const PARTS: [Part; 2] = [Part::History, Part::Changes];

/// The key of the branch at the head of the page of the panel `id`.
pub(in crate::git) fn branch_key(id: Id) -> String {
    format!("git/{id}/branch")
}

impl GitPage {
    pub(super) fn header(&self, app: &App, id: Id, width: f32) -> El {
        let look = &app.look;
        let is_roomy = width >= ROOMY;
        let many = self
            .status
            .as_ref()
            .map_or(0, |status| status.counts().paths);
        let changes = match many {
            0 => "Changes".to_owned(),
            many => format!("Changes {}", maia_base::say::number(many as u64)),
        };
        let names = ["History".to_owned(), changes];
        let parts = if width < NARROW {
            self.signs_of_parts(app, id, names)
        } else {
            let at = usize::from(self.part == Part::Changes);
            let key = format!("git/{id}/part");
            Segments::new(look, key, "Part", names, at).el(move |app: &mut App, at, _: &mut Tx| {
                let part = PARTS.get(at).copied().unwrap_or(Part::History);
                app.turn_git_page(id, part);
            })
        };
        let search = (self.part == Part::History).then(|| {
            IconButton::new(
                look,
                format!("git/{id}/look"),
                &icons::SEARCH,
                "Search the History",
            )
            .keys(vec!["Ctrl".into(), "F".into()])
            .on_press(move |app: &mut App, tx: &mut Tx| app.look_in_history(id, tx))
            .el()
        });
        rune::row()
            .w(width)
            .h(style::TOOLS)
            .px(12.0)
            .gap(if width < TIGHT { 4.0 } else { 8.0 })
            .items_center()
            .children(self.branch(app, id, width))
            .child(parts)
            .child(rune::el().grow(1.0))
            .children(self.remote(app, id, is_roomy))
            .children(search)
            .children(buttons(app, id))
    }

    fn signs_of_parts(&self, app: &App, id: Id, names: [String; 2]) -> El {
        let signs = [&icons::HISTORY, &icons::GIT_COMMIT_HORIZONTAL];
        let each = PARTS.into_iter().zip(names).zip(signs).enumerate();
        rune::row().children(each.map(|(at, ((part, name), sign))| {
            IconButton::new(&app.look, format!("git/{id}/part/{at}"), sign, name)
                .on(self.part == part)
                .on_press(move |app: &mut App, _: &mut Tx| app.turn_git_page(id, part))
                .el()
        }))
    }

    /// The branch, which opens the menu of all of them.
    fn branch(&self, app: &App, id: Id, width: f32) -> Option<El> {
        let look = &app.look;
        let c = &look.colors;
        let status = self.status.as_ref()?;
        let name = branch_name(status);
        let counts = apart(status.ahead(), status.behind());
        let told = match apart_in_words(status.ahead(), status.behind()) {
            none if none.is_empty() => "Branches".to_owned(),
            some => format!("Branches, {some}"),
        };
        let chip = rune::row()
            .key(branch_key(id))
            .h(28.0)
            .px(8.0)
            .gap(6.0)
            .max_w((width * 0.28).clamp(44.0, 240.0))
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("button")
            .child(rune::icon(&icons::GIT_BRANCH, 15.0).color(c.quiet))
            .children((width >= TIGHT).then(|| {
                line(name.to_owned(), style::LABEL, c.ink)
                    .truncate_middle()
                    .shrink()
                    .min_w(0.0)
            }))
            .children(
                (!counts.is_empty() && width >= ROOMY)
                    .then(|| line(counts.clone(), style::META, c.quiet)),
            )
            .child(rune::icon(&icons::CHEVRON_DOWN, 12.0).color(c.quiet));
        let label = format!("{name} {counts}, {told}");
        let chip = look.answers(look.told(chip, &told, &[]).label(label), None);
        Some(chip.on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.branch_menu(Some(branch_key(id)), tx);
        }))
    }

    /// Fetch, pull and push, or what is under way.
    fn remote(&self, app: &App, id: Id, is_roomy: bool) -> Vec<El> {
        let look = &app.look;
        let c = &look.colors;
        let root = self.repository.root();
        if let Some(doing) = app.git.changes.doing(root) {
            let stop = Button::new(look, format!("git/{id}/stop"), "Stop")
                .kind(Kind::Plain)
                .on_press(move |app: &mut App, _: &mut Tx| {
                    if let Some(page) = page_mut(app, id) {
                        let root = page.repository.root().to_owned();
                        app.git.changes.stop(&root);
                    }
                })
                .el();
            let words = live_text(doing.to_owned(), style::META, c.quiet);
            return [spinner(look, 14.0, c.quiet)]
                .into_iter()
                .chain(is_roomy.then_some(words))
                .chain([stop])
                .collect();
        }
        let has_remote = self.status.as_ref().is_some_and(|it| it.branch() != "HEAD");
        if !is_roomy || !has_remote {
            return Vec::new();
        }
        let ask = |key: &str, icon: &'static Icon, name: &str, op: Op, title: &'static str| {
            IconButton::new(look, format!("git/{id}/{key}"), icon, name)
                .on_press(move |app: &mut App| {
                    if let Some(page) = page_mut(app, id) {
                        let repository = page.repository.clone();
                        app.change_repository(&repository, op.clone(), title);
                    }
                })
                .el()
        };
        let pull = Op::Pull(Pull::ForwardOnly);
        vec![
            ask(
                "fetch",
                &icons::REFRESH_CW,
                "Fetch",
                Op::Fetch,
                "Couldn't fetch",
            ),
            ask("pull", &icons::DOWNLOAD, "Pull", pull, "Couldn't pull"),
            ask("push", &icons::UPLOAD, "Push", Op::Push, "Couldn't push"),
        ]
    }
}
