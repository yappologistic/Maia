//! The tags of what is chosen: put on and taken off from its menu.

use maia_fs::tags::LABELS;
use maia_ui::{Item, icons};

use super::Where;
use crate::app::App;
use crate::ask::Name;
use crate::files::tag_trouble;
use crate::list::label_color;
use crate::popup::Lines;

/// Tags offered beside the seven colours. The others are typed.
const OTHERS: usize = 20;
/// Files whose tags are asked for to say which all of them have.
const LOOKED: usize = 200;

impl App {
    /// The menu that puts tags on what is chosen and takes them off.
    pub(super) fn tag_lines(&self) -> Lines {
        let mut lines = Lines::new();
        if self.place() != Where::Folder || !self.has_targets() {
            return lines;
        }
        let tags = &self.engines.tags;
        let tab = self.tab();
        let ids = tab.choice.targets(&tab.view);
        let paths = tab.paths(ids.into_iter().take(LOOKED));
        let on = |tag: &str| paths.iter().all(|path| tags.has(path, tag));
        let mut offer = |tag: &str| {
            let (name, is_on) = (tag.to_owned(), on(tag));
            let mut item = Item::act(tag).turned(is_on);
            if let Item::Act { dot, .. } = &mut item {
                *dot = label_color(&self.look, tag);
            }
            lines.known(&format!("tag:{tag}"), item, move |app, _| {
                let paths = app.tab().targets();
                if is_on {
                    app.untag(paths, &name);
                } else {
                    app.tag(paths, &name);
                }
            });
        };
        LABELS.into_iter().for_each(&mut offer);
        let mut known = tags.known();
        for tag in &self.saved.tags {
            if !known.iter().any(|one| one.eq_ignore_ascii_case(tag)) {
                known.push(tag.clone());
            }
        }
        let others = known
            .iter()
            .filter(|tag| maia_fs::tags::label(tag).is_none())
            .take(OTHERS);
        others.for_each(|tag| offer(tag));
        let item = Item::act("New Tag…").signed(Some(&icons::PLUS));
        lines.rule().known("new_tag", item, |app, tx| {
            let ask = Name::new("New tag", "", "Add", |app, typed, _| {
                let name = typed.trim();
                if name.is_empty() {
                    return Err("A tag needs a word".into());
                }
                if let Some(trouble) = tag_trouble(name) {
                    return Err(trouble.into());
                }
                app.tag(app.tab().targets(), name);
                Ok(())
            });
            ask.open(app, tx);
        });
        lines
    }
}
