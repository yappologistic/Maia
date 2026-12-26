//! How the sheet of branches looks.

use maia_git::act::{Op, Pull};
use maia_ui::{Button, IconButton, Kind, TextField, dot, icons, line, spinner, style, words};
use rune::{El, Tx};

use super::{BranchSheet, FILTER, HIGH, Line, row_key};
use crate::app::App;
use crate::dialog;
use crate::git::foot::{apart, apart_in_words};

/// What a line shows: its sign, its name, what is said beside it, and a tooltip.
struct Shown {
    icon: &'static rune::Icon,
    name: String,
    note: String,
    told: String,
}

impl BranchSheet {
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
                name: format!("New branch “{name}”"),
                note: String::new(),
                told: "Create it here and switch to it".into(),
            },
        })
    }

    pub(super) fn row(&self, app: &App, at: usize) -> El {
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
                .px(20.0)
                .pt(8.0)
                .items_center()
                .child(line(*name, style::HEAD, c.quiet).role("heading"));
        }
        let Some(shown) = self.shown(of) else {
            return rune::el().h(HIGH);
        };
        let is_at = at == self.at;
        let current = matches!(of, Line::Local(at)
            if self.found().and_then(|found| found.local.get(*at)).is_some_and(|it| it.is_current));
        let has_menu = matches!(of, Line::Local(_) | Line::Remote(_) | Line::Stash(_));
        let more = has_menu.then(|| {
            IconButton::new(
                look,
                format!("{}/more", row_key(at)),
                &icons::ELLIPSIS,
                format!("More for {}", shown.name),
            )
            .size(24.0)
            .on_press(move |app: &mut App, tx: &mut Tx| app.branch_line_menu(at, tx))
            .el()
        });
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
            .pl(12.0)
            .pr(4.0)
            .gap(10.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("option")
            .focusable(true)
            .tab_index(-1)
            .no_focus_ring()
            .a11y_selected(is_at)
            .child(sign)
            .child(
                line(shown.name, style::TEXT, c.ink)
                    .truncate_middle()
                    .shrink()
                    .min_w(0.0),
            )
            .child(rune::el().grow(1.0))
            .child(line(shown.note.clone(), style::META, c.quiet))
            .children(more);
        let label = format!("{label}, {}, {}", shown.note, shown.told);
        let row = look.told(row, &shown.told, &[]).label(label);
        let row = if is_at {
            row.fill(c.selected)
        } else {
            row.hover_fill(c.hover)
        };
        let row = row
            .on_press(move |app: &mut App, tx: &mut Tx| app.branch_line_pressed(at, tx))
            .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
                app.branch_line_menu(at, tx);
            });
        rune::row().h(HIGH).w_full().px(8.0).child(row)
    }

    /// What HEAD is on, and the buttons that meet the remote.
    pub(super) fn top(&self, app: &App) -> El {
        let look = &app.look;
        let c = &look.colors;
        let root = self.repository.root();
        let doing = app.git.changes.doing(root);
        let is_busy = app.git.changes.is_busy(root);
        let current = self.current().cloned().unwrap_or_default();
        let remotes = self.found().is_some_and(|found| !found.remotes.is_empty());
        let on_branch = !current.name.is_empty();
        let change = |key: &str, name: String, icon, told: &str, op: Op, title: &'static str| {
            Button::new(look, format!("branches/{key}"), name)
                .kind(Kind::Quiet)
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
        let has_upstream = !current.upstream.is_empty();
        let mut buttons = Vec::new();
        if remotes && on_branch && has_upstream {
            buttons.push(change(
                "pull",
                count("Pull", current.behind),
                &icons::DOWNLOAD,
                "Get what is new on the remote's branch",
                Op::Pull(Pull::ForwardOnly),
                "Couldn't pull",
            ));
        }
        if remotes && on_branch {
            let (name, told) = if has_upstream {
                (count("Push", current.ahead), "Send commits to the remote")
            } else {
                (
                    "Publish Branch".to_owned(),
                    "Send this branch to the remote",
                )
            };
            let icon = &icons::UPLOAD;
            buttons.push(change("push", name, icon, told, Op::Push, "Couldn't push"));
        }
        if remotes {
            buttons.push(change(
                "fetch",
                "Fetch".into(),
                &icons::REFRESH_CW,
                "Look for what is new, without changing any branch here",
                Op::Fetch,
                "Couldn't fetch",
            ));
        }
        let progress = doing.map(|doing| {
            let stop = Button::new(look, "branches/stop", "Stop")
                .on_press(|app: &mut App, _: &mut Tx| {
                    if let Some(sheet) = app.dialog_as::<Self>() {
                        let root = sheet.repository.root().to_owned();
                        app.git.changes.stop(&root);
                    }
                })
                .el();
            rune::row()
                .gap(8.0)
                .items_center()
                .child(spinner(look, 13.0, c.quiet))
                .child(line(doing, style::META, c.quiet))
                .child(stop)
        });
        let new = Button::new(look, "branches/new", "New Branch\u{2026}")
            .kind(Kind::Quiet)
            .icon(&icons::PLUS)
            .on_press(|app: &mut App, tx: &mut Tx| app.new_branch_here(tx))
            .el();
        let filter = TextField::new(look, FILTER, &self.filter, "Find or create a branch")
            .icon(&icons::SEARCH)
            .el(
                |app: &mut App| match dialog::within::<Self>(&mut app.dialog) {
                    Some(sheet) => &mut sheet.filter,
                    None => &mut app.nowhere,
                },
                |app: &mut App, _: &mut Tx| {
                    if let Some(sheet) = app.dialog_as::<Self>() {
                        sheet.at = 0;
                        sheet.lay();
                    }
                },
                |app: &mut App, tx: &mut Tx| {
                    if let Some(at) = app.dialog_as::<Self>().map(|sheet| sheet.at) {
                        app.branch_line_pressed(at, tx);
                    }
                },
            );
        rune::col()
            .w_full()
            .px(20.0)
            .pb(8.0)
            .gap(12.0)
            .child(
                rune::row()
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .items_center()
                    .children(buttons)
                    .child(new)
                    .children(progress),
            )
            .child(filter)
    }

    pub(super) fn list(&self, app: &App) -> El {
        let look = &app.look;
        let c = &look.colors;
        match &self.known {
            None => rune::col()
                .grow(1.0)
                .w_full()
                .center()
                .child(spinner(look, 20.0, c.faint)),
            Some(Err(why)) => rune::col()
                .grow(1.0)
                .w_full()
                .px(20.0)
                .center()
                .child(words(why.clone(), style::TEXT, c.quiet)),
            Some(Ok(_)) => rune::col()
                .key("rows")
                .w_full()
                .growth(rune::GrowthSpec::default())
                .virtual_rows(
                    self.lines.len(),
                    HIGH,
                    |_: &App, at| row_key(at).into(),
                    |app: &App, at| {
                        let dialog = app.dialog.as_deref();
                        let sheet = dialog.and_then(|dialog| dialog::seen::<Self>(dialog));
                        sheet.map_or_else(|| rune::el().h(HIGH), |sheet| sheet.row(app, at))
                    },
                )
                .role("listbox")
                .label("Branches"),
        }
    }
}
