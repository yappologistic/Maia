//! How the menu of branches looks.

use maia_config::Command;
use maia_git::act::{Op, Pull};
use maia_ui::{
    Button, IconButton, Kind, TextField, dot, hairline, icons, line, spinner, style, words,
};
use rune::{Align, El, ScrollSpec, Side, Tx};

use super::{BranchMenu, FILTER, LIST, Line, row_key};
use crate::app::App;
use crate::dialog;
use crate::git::foot::{apart, apart_in_words};
use crate::git::reader::late;

const WIDE: f32 = 348.0;
/// As high as this it still is a menu; more branches than that are scrolled through or typed for.
const TALLEST: f32 = 520.0;
/// The height of a line, as in every menu.
const HIGH: f32 = 28.0;
/// Room around what is in it.
const EDGE: f32 = 4.0;

/// What a line shows: its sign, its name, what is said beside it, and a tooltip.
struct Shown {
    icon: &'static rune::Icon,
    name: String,
    note: String,
    told: String,
}

impl BranchMenu {
    fn shown(&self, of: &Line) -> Option<Shown> {
        let found = self.found()?;
        Some(match of {
            Line::Head(_) => return None,
            Line::Local(at) => {
                let branch = found.local.get(*at)?;
                let follows = match branch.upstream.as_str() {
                    "" => "Not published".to_owned(),
                    upstream => format!("Tracks {upstream}"),
                };
                let words = apart_in_words(branch.ahead, branch.behind);
                Shown {
                    icon: &icons::GIT_BRANCH,
                    name: branch.name.clone(),
                    note: apart(branch.ahead, branch.behind),
                    told: if words.is_empty() {
                        follows
                    } else {
                        format!("{follows}, {words}")
                    },
                }
            }
            Line::Remote(at) => {
                let name = found.remote.get(*at)?;
                Shown {
                    icon: &icons::CLOUD,
                    name: name.clone(),
                    note: String::new(),
                    told: "Check out as a branch here".into(),
                }
            }
            Line::Stash(at) => {
                let stash = found.stashes.get(*at)?;
                Shown {
                    icon: &icons::ARCHIVE,
                    name: stash.subject.clone(),
                    note: stash.name.clone(),
                    told: stash.subject.clone(),
                }
            }
            Line::Tree(at) => {
                let tree = found.work_trees.get(*at)?;
                Shown {
                    icon: &icons::FOLDER_GIT_2,
                    name: maia_base::paths::short(&tree.path),
                    note: tree.branch.clone(),
                    told: format!("Open {} in a new tab", tree.path.display()),
                }
            }
            Line::New(name) => Shown {
                icon: &icons::PLUS,
                name: if name.is_empty() {
                    "New Branch\u{2026}".into()
                } else {
                    format!("New branch “{name}”")
                },
                note: String::new(),
                told: "Create it here and switch to it".into(),
            },
        })
    }

    /// The menu, over the whole window.
    pub(super) fn draw(&self, app: &App) -> El {
        let look = &app.look;
        let menu = if self.known.is_some() {
            let menu = rune::col()
                .key("branches")
                .w(WIDE)
                .max_h(TALLEST)
                .role("dialog")
                .label("Branches")
                .child(self.field(app))
                .child(hairline(look))
                .child(self.list(app))
                .child(hairline(look))
                .child(self.foot(app));
            look.float(menu, style::MENU).clip_soft(0.0)
        } else {
            // They are there in an instant. A menu that grows twice is worse than one that is late.
            late(look, self.waits(app))
        };
        rune::el()
            .key("branches/over")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .modal_tx(true, |app: &mut App, _: &mut Tx| app.close_dialog())
            .child(menu.anchored_fit(self.hook.clone(), Side::Top, Align::Start, EDGE))
    }

    fn waits(&self, app: &App) -> El {
        let look = &app.look;
        let c = &look.colors;
        let row = rune::row()
            .h(40.0)
            .px(12.0)
            .gap(10.0)
            .items_center()
            .child(spinner(look, 13.0, c.quiet))
            .child(line("Reading the branches", style::TEXT, c.quiet));
        look.float(row, style::MENU)
    }

    fn list(&self, app: &App) -> El {
        let look = &app.look;
        if let Some(Err(why)) = &self.known {
            return words(why.clone(), style::TEXT, look.colors.quiet)
                .w_full()
                .px(12.0)
                .py(16.0)
                .wrap_anywhere();
        }
        let rows = rune::col()
            .key("rows")
            .w_full()
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                self.lines.len(),
                HIGH,
                |_: &App, at| row_key(at).into(),
                |app: &App, at| {
                    let menu = app.dialog_ref::<Self>();
                    menu.map_or_else(|| rune::el().h(HIGH), |menu| menu.row(app, at))
                },
            )
            .role("listbox")
            .label("Branches");
        rune::col()
            .key(LIST)
            .w_full()
            .shrink()
            .min_h(0.0)
            .padding(EDGE)
            .scroll_margin(EDGE)
            .scroll(ScrollSpec::default())
            .child(rows)
    }

    fn row(&self, app: &App, at: usize) -> El {
        let look = &app.look;
        let c = &look.colors;
        let Some(of) = self.lines.get(at) else {
            return rune::el().h(HIGH);
        };
        if let Line::Head(name) = of {
            return rune::row()
                .key(row_key(at))
                .h(HIGH)
                .w_full()
                .px(8.0)
                .items_center()
                .child(line(*name, style::SMALL, c.quiet).role("heading"));
        }
        let Some(shown) = self.shown(of) else {
            return rune::el().h(HIGH);
        };
        let is_at = at == self.at;
        let current = matches!(of, Line::Local(at)
            if self.found().and_then(|found| found.local.get(*at)).is_some_and(|it| it.is_current));
        let has_menu = matches!(of, Line::Local(_) | Line::Remote(_) | Line::Stash(_));
        let more = if has_menu {
            IconButton::new(
                look,
                format!("{}/more", row_key(at)),
                &icons::ELLIPSIS,
                format!("More for {}", shown.name),
            )
            .size(22.0)
            .on_press(move |app: &mut App, tx: &mut Tx| app.branch_line_menu(at, tx))
            .el()
            .group_opacity(if is_at { 1.0 } else { 0.0 }, 1.0)
        } else {
            rune::el().size(22.0, 22.0)
        };
        let name = line(shown.name.clone(), style::TEXT, c.ink);
        // The end of a branch tells it from its neighbours; what a stash is about comes first.
        let name = if matches!(of, Line::Stash(_)) {
            name.truncate()
        } else {
            name.truncate_middle()
        };
        let sign = if current {
            rune::row()
                .size(15.0, 15.0)
                .center()
                .child(dot(c.accent, 8.0))
        } else {
            rune::icon(shown.icon, 15.0).color(c.quiet)
        };
        let label = if current {
            format!("{}, current branch", shown.name)
        } else {
            shown.name.clone()
        };
        let row = rune::row()
            .key(row_key(at))
            .h(HIGH)
            .w_full()
            .pl(8.0)
            .pr(3.0)
            .gap(9.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("option")
            .focusable(true)
            .tab_index(-1)
            .no_focus_ring()
            .hover_group()
            .a11y_selected(is_at)
            .child(sign)
            .child(name.grow(1.0).flex_basis(0.0).min_w(0.0))
            .child(line(shown.note.clone(), style::META, c.quiet).max_w(WIDE * 0.4))
            .child(more);
        let label = format!("{label}, {}, {}", shown.note, shown.told);
        let row = look.told(row, &shown.told, &[]).label(label);
        let row = if is_at {
            row.fill(c.hover)
        } else {
            row.hover_fill(c.hover)
        };
        row.on_press(move |app: &mut App, tx: &mut Tx| app.branch_line_pressed(at, tx))
            .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
                app.branch_line_menu(at, tx);
            })
    }

    fn field(&self, app: &App) -> El {
        let marked = row_key(self.at);
        TextField::new(&app.look, FILTER, &self.filter, "Find or create a branch")
            .icon(&icons::SEARCH)
            .bare()
            .follows(marked)
            .el(
                |app: &mut App| match dialog::within::<Self>(&mut app.dialog) {
                    Some(menu) => &mut menu.filter,
                    None => &mut app.nowhere,
                },
                |app: &mut App, _: &mut Tx| {
                    if let Some(menu) = app.dialog_as::<Self>() {
                        menu.typed();
                    }
                },
                |app: &mut App, tx: &mut Tx| {
                    if let Some(at) = app.dialog_as::<Self>().map(|menu| menu.at) {
                        app.branch_line_pressed(at, tx);
                    }
                },
            )
            .px(12.0)
    }

    /// What the remote is asked for and the way to the history, or what is under way, or a
    /// question.
    fn foot(&self, app: &App) -> El {
        let look = &app.look;
        let foot = rune::row()
            .w_full()
            .min_h(44.0)
            .padding(6.0)
            .gap(2.0)
            .items_center();
        if let Some(question) = self.question(look) {
            return foot.padding(12.0).children(question);
        }
        let to = |key: &str, name: &str, icon, command| {
            IconButton::new(look, format!("branches/{key}"), icon, name)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    app.close_dialog();
                    app.run(command, tx);
                })
                .el()
        };
        let asks = match app.git.changes.doing(self.repository.root()) {
            Some(doing) => self.under_way(app, doing),
            None => rune::row().children(self.asks(app)),
        };
        foot.child(asks.grow(1.0).min_w(0.0))
            .child(to(
                "history",
                "History",
                &icons::HISTORY,
                Command::GitHistory,
            ))
            .child(to(
                "changes",
                "Changes",
                &icons::GIT_COMMIT_HORIZONTAL,
                Command::GitChanges,
            ))
    }

    fn under_way(&self, app: &App, doing: &str) -> El {
        let look = &app.look;
        let c = &look.colors;
        let root = self.repository.root().to_owned();
        let stop = Button::new(look, "branches/stop", "Stop")
            .kind(Kind::Plain)
            .on_press(move |app: &mut App, _: &mut Tx| app.git.changes.stop(&root))
            .el();
        rune::row()
            .pl(8.0)
            .gap(8.0)
            .items_center()
            .child(spinner(look, 13.0, c.quiet))
            .child(
                line(doing.to_owned(), style::META, c.quiet)
                    .shrink()
                    .min_w(0.0),
            )
            .child(stop)
    }

    /// Pull, push and fetch, as far as there is a remote for them.
    fn asks(&self, app: &App) -> Vec<El> {
        let look = &app.look;
        let is_busy = app.git.changes.is_busy(self.repository.root());
        if self.found().is_none_or(|found| found.remotes.is_empty()) {
            return Vec::new();
        }
        let ask = |key: &str, name: String, icon, told: &str, op: Op, title: &'static str| {
            Button::new(look, format!("branches/{key}"), name)
                .kind(Kind::Plain)
                .icon(icon)
                .help(told, Vec::new())
                .off(is_busy)
                .on_press(move |app: &mut App, _: &mut Tx| app.change_here(op.clone(), title))
                .el()
        };
        let count = |name: &str, count: u32| match count {
            0 => name.to_owned(),
            count => format!("{name} {count}"),
        };
        let pull = |behind| {
            ask(
                "pull",
                count("Pull", behind),
                &icons::DOWNLOAD,
                "Get what is new on the remote's branch",
                Op::Pull(Pull::ForwardOnly),
                "Couldn't pull",
            )
        };
        let push = |name, told| {
            let icon = &icons::UPLOAD;
            ask("push", name, icon, told, Op::Push, "Couldn't push")
        };
        let mut asks = match self.current() {
            None => Vec::new(),
            Some(branch) if branch.upstream.is_empty() => {
                vec![push("Publish".into(), "Send this branch to the remote")]
            }
            Some(branch) => vec![
                pull(branch.behind),
                push(count("Push", branch.ahead), "Send commits to the remote"),
            ],
        };
        asks.push(ask(
            "fetch",
            "Fetch".into(),
            &icons::REFRESH_CW,
            "Look for what is new, without changing any branch here",
            Op::Fetch,
            "Couldn't fetch",
        ));
        asks
    }
}
