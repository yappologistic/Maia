//! What the person did lately, month by month.

use maia_base::{say, time};
use maia_git::changed::Lines;
use maia_git::github::{Item, ItemKind, Profile};
use maia_git::people;
use maia_ui::{Button, Kind, icons, line, spinner, style};
use rune::{El, Tx};

use super::GitHubPage;
use crate::app::App;
use crate::git::naming::short;
use crate::git::reader::{counts, late};

pub const HIGH: f32 = 48.0;
/// Files of a commit that are named before the rest is only counted.
const MOST_FILES: usize = 8;

/// The month of the item `at` and those below it.
pub fn month(app: &App, profile: &Profile, at: usize) -> El {
    let when = profile.items.get(at).map_or(0, |item| item.time);
    let name = time::format(when, "%B %Y");
    line(name, style::HEAD, app.look.colors.quiet)
        .role("heading")
        .pt(20.0)
        .pb(6.0)
}

pub fn item(
    app: &App,
    page: &GitHubPage,
    profile: &Profile,
    at: usize,
    has_keys: bool,
    width: f32,
) -> El {
    let look = &app.look;
    let c = &look.colors;
    let Some(item) = profile.items.get(at) else {
        return rune::el();
    };
    let is_at = page.at == Some(at);
    let (sign, ink) = match item.kind {
        ItemKind::Commit => (&icons::GIT_COMMIT_HORIZONTAL, c.quiet),
        ItemKind::Release => (&icons::TAG, c.good),
        ItemKind::Created => (&icons::FOLDER_GIT_2, c.accent_text),
    };
    let ago = people::ago(item.time, time::now());
    let below = format!("{} \u{b7} {ago}", item.short_repository());
    let id = page.id.get();
    let row = rune::row()
        .key(format!("github/item/{at}"))
        .w_full()
        .h(HIGH)
        .px(12.0)
        .gap(12.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("option")
        .a11y_selected(is_at)
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .label(format!("{}, {below}", item.title))
        .child(rune::icon(sign, 16.0).color(ink))
        .child(
            rune::col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(line(item.title.clone(), style::TEXT, c.ink))
                .child(line(below, style::META, c.quiet)),
        );
    let row = match (is_at, has_keys) {
        (true, true) => row.fill(c.selected),
        (true, false) => row.fill(c.hover),
        _ => row.hover_fill(c.hover),
    };
    let row = row
        .on_press(move |app: &mut App| {
            if let Some(id) = id {
                app.panels.focus(id);
                app.in_page::<GitHubPage>(id, |page, _| {
                    page.go_to(at);
                    crate::dialog::News::Some
                });
            }
        })
        .on_double_press(move |app: &mut App, _: &mut Tx| open(app, at, false));
    rune::col()
        .w(width)
        .child(row)
        .children(is_at.then(|| about(app, page, profile, item, at)))
}

fn open(app: &mut App, at: usize, on_web: bool) {
    let id = app.panels.active();
    app.in_page::<GitHubPage>(id, |page, app| {
        page.go_to(at);
        page.open(app, on_web);
        crate::dialog::News::Some
    });
}

/// The files of a commit, where it is, and the ways to it.
fn about(app: &App, page: &GitHubPage, profile: &Profile, item: &Item, at: usize) -> El {
    let look = &app.look;
    let c = &look.colors;
    let here = profile.clone_of(&item.repository);
    let hash = item.hash.as_deref().map(|hash| short(hash).to_owned());
    let folder = here.map(|root| format!("On this computer at {}", app.short(root)));
    let place: Vec<String> = hash.into_iter().chain(folder).collect();
    let place = (!place.is_empty()).then(|| place.join(" \u{b7} "));
    let files = item.hash.is_some().then(|| match &page.files {
        None => late(look, spinner(look, 14.0, c.quiet)).h(24.0),
        Some(files) => {
            let rest = files.len().saturating_sub(MOST_FILES);
            let named = files.iter().take(MOST_FILES).map(|file| {
                let lines = Lines {
                    added: file.added,
                    removed: file.removed,
                };
                rune::row()
                    .w_full()
                    .h(24.0)
                    .gap(8.0)
                    .items_center()
                    .child(
                        line(file.path.clone(), style::META, c.ink)
                            .truncate_middle()
                            .grow(1.0)
                            .min_w(0.0),
                    )
                    .children(counts(look, lines))
            });
            let rest = (rest > 0).then(|| {
                let words = format!("and {} more", say::number(rest as u64));
                line(words, style::META, c.quiet).h(24.0)
            });
            rune::col().w_full().children(named).children(rest)
        }
    });
    let button = |on_web: bool, name: &str| {
        Button::new(look, format!("github/open/{at}/{on_web}"), name)
            .kind(Kind::Quiet)
            .help(name, vec![if on_web { "O" } else { "Enter" }.into()])
            .on_press(move |app: &mut App, _: &mut Tx| open(app, at, on_web))
            .el()
    };
    let to_here = here.map(|_| match item.kind {
        ItemKind::Commit => button(false, "Show in History"),
        _ => button(false, "Open the Folder"),
    });
    let to_web = (!item.address.is_empty()).then(|| button(true, "Open on GitHub"));
    rune::col()
        .w_full()
        // Under the words of the row.
        .pl(40.0)
        .pr(12.0)
        .pt(4.0)
        .pb(12.0)
        .gap(4.0)
        .children(files)
        .children(place.map(|it| line(it, style::META, c.quiet).truncate_middle()))
        .child(
            rune::row()
                .flex_wrap()
                .gap(8.0)
                .mt(4.0)
                .children(to_here)
                .children(to_web),
        )
}
