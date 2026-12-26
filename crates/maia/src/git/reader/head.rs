//! What stands above the files: the message of a commit and whose it is, or what a comparison
//! compares.

use maia_base::time;
use maia_git::compare::Since;
use maia_git::people;
use maia_ui::{Segments, line, spinner, style, words};
use rune::{El, Tx};

use super::{About, Reader, Told, Two};
use crate::app::App;
use crate::git::faces::disc;
use crate::git::naming::short;
use crate::git::page::reader_mut;
use crate::git::pills::pills;
use crate::panels::Id;

/// Names shown on a commit; the rest are counted.
const MOST_NAMES: usize = 12;
/// Parents of a merge that are named. More are read with other tools.
const MOST_PARENTS: usize = 8;

impl Reader {
    pub(super) fn head(&self, app: &App, id: Id) -> El {
        let head = rune::col().w_full().px(20.0).pt(16.0).pb(12.0).gap(12.0);
        let head = match &self.about {
            About::One(told) => self.commit_head(app, id, told, head),
            About::Two(two) => self.two_head(app, id, two, head),
        };
        let trouble = match &self.about {
            About::Two(two) => two.known.as_ref().and_then(|known| known.as_ref().err()),
            About::One(_) => None,
        };
        let trouble = trouble.or(self.details.as_ref().and_then(|it| it.as_ref().err()));
        let look = &app.look;
        let trouble = trouble.map(|why| {
            let icon = &maia_ui::icons::CIRCLE_ALERT;
            maia_ui::notice(look, icon, look.colors.danger, why.clone())
        });
        let is_coming = trouble.is_none() && self.details.is_none();
        let wait = is_coming.then(|| late(look, spinner(look, 16.0, look.colors.quiet)));
        head.children(trouble).children(wait)
    }

    fn commit_head(&self, app: &App, id: Id, told: &Told, head: El) -> El {
        let look = &app.look;
        let c = &look.colors;
        let now = time::now();
        let when = format!(
            "{} \u{b7} {}",
            people::ago(told.time, now),
            time::format(told.time, "%-d %b %Y %H:%M")
        );
        let picture = app
            .git
            .faces
            .of_author(&told.email, &told.hash, &self.repository);
        let who = (told.email.as_str(), told.author.as_str());
        let author = rune::row()
            .gap(10.0)
            .items_center()
            .child(disc(look, picture.as_ref(), who, 32.0))
            .child(
                rune::col()
                    .min_w(0.0)
                    .shrink()
                    .child(look.told(
                        line(told.author.clone(), style::LABEL, c.ink),
                        &format!("{} <{}>", told.author, told.email),
                        &[],
                    ))
                    .child(line(when, style::META, c.quiet)),
            );
        let names = (!told.refs.is_empty()).then(|| {
            rune::row()
                .gap(6.0)
                .flex_wrap()
                .children(pills(look, &told.refs, MOST_NAMES))
        });
        let body = self.found().map(|it| it.body.as_str()).unwrap_or_default();
        let body = (!body.is_empty()).then(|| {
            words(body.to_owned(), style::TEXT, c.ink)
                .selectable(true)
                .wrap_anywhere()
        });
        let subject = if told.subject.is_empty() {
            words("No message", style::TITLE, c.quiet)
        } else {
            words(told.subject.clone(), style::TITLE, c.ink)
                .selectable(true)
                .wrap_anywhere()
        };
        head.child(subject.role("heading"))
            .children(names)
            .child(author)
            .children(body)
            .children(parents(app, id, told))
    }

    fn two_head(&self, app: &App, id: Id, two: &Two, head: El) -> El {
        let look = &app.look;
        let c = &look.colors;
        let [old, new] = &two.names;
        let head = head.child(
            rune::col()
                .gap(4.0)
                .child(
                    words(new.clone(), style::TITLE, c.ink)
                        .wrap_anywhere()
                        .role("heading"),
                )
                .child(words(format!("Compared with {old}"), style::TEXT, c.quiet)),
        );
        let Some(known) = self.comparison() else {
            return head;
        };
        let split = match known.split() {
            Some(hash) => rune::row()
                .gap(6.0)
                .items_center()
                .child(line("They split at", style::TEXT, c.quiet))
                .child(commit_link(app, id, hash)),
            None => line("They have no history in common", style::TEXT, c.quiet),
        };
        let choice = known.has_split().then(|| {
            let at = usize::from(two.since == Since::TheOldSide);
            let names = [format!("What {} adds", cut(new)), "Every difference".into()];
            let key = format!("git/{id}/since");
            let choice = Segments::new(look, key, "What is compared", names, at);
            let choice = choice.el(move |app: &mut App, at, _: &mut Tx| {
                let since = if at == 0 {
                    Since::TheSplit
                } else {
                    Since::TheOldSide
                };
                if let Some(reader) = reader_mut(app, id) {
                    reader.show_since(since);
                }
            });
            rune::row().child(choice)
        });
        head.child(split).children(choice)
    }
}

/// A name as a button has room for it.
fn cut(name: &str) -> String {
    const LONGEST: usize = 24;
    if name.chars().count() <= LONGEST {
        return name.to_owned();
    }
    let start: String = name.chars().take(LONGEST - 1).collect();
    start + "\u{2026}"
}

/// The short name of a commit, which leads to it.
pub(super) fn commit_link(app: &App, id: Id, hash: &str) -> El {
    let look = &app.look;
    let whole = hash.to_owned();
    let link = rune::row()
        .key(format!("git/{id}/to/{hash}"))
        .h(24.0)
        .px(6.0)
        .items_center()
        .radius(look.corner(style::TINY))
        .role("link")
        .label(format!("Go to the commit {}", short(hash)))
        .child(line(
            short(hash).to_owned(),
            style::CODE,
            look.colors.accent_text,
        ));
    look.answers(link, None)
        .on_press(move |app: &mut App, tx: &mut Tx| app.go_to_commit(id, &whole, tx))
}

fn parents(app: &App, id: Id, told: &Told) -> Option<El> {
    if told.parents.is_empty() {
        return None;
    }
    let name = if told.parents.len() == 1 {
        "Parent"
    } else {
        "Parents"
    };
    let links = told.parents.iter().take(MOST_PARENTS);
    Some(
        rune::row()
            .gap(4.0)
            .items_center()
            .child(line(name, style::META, app.look.colors.quiet))
            .children(links.map(|hash| commit_link(app, id, hash))),
    )
}

/// `el`, but only once it has been waited for a while: what is quick needs no sign.
pub fn late(look: &maia_ui::Look, el: El) -> El {
    if look.still {
        return el;
    }
    el.transition(rune::Transition::opacity())
        .enter_delay(0.2)
        .enter_in_instant()
}
