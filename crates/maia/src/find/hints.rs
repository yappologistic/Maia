//! The language of the filter: its colours, what it knows, and what is wrong with what was typed.

use std::path::Path;

use maia_base::say;
use maia_fs::people;
use maia_fs::query::{Filter, parse};
use maia_ui::{IconButton, Item, Look, icons, line, style, words};
use rune::{El, Span, TextEdit, Tx};

use crate::app::App;
use crate::chrome::filter_key;
use crate::panel::Panel;
use crate::panels::Id;
use crate::popup::Lines;
use crate::tab::Tab;

/// What the filter knows besides words: what it says, and what stands in the filter for it.
const KNOWN: [(&str, &[(&str, &str)]); 3] = [
    (
        "Only",
        &[
            ("Bigger than", "size>100M"),
            ("Changed in the last", "modified<7d"),
            ("Made on", "created:today"),
            ("Not opened for", "accessed>1y"),
            ("Of a kind", "type:pictures,videos"),
            ("Ending in", "ext:jpg,png"),
            ("With the tag", "tag:red"),
            ("Owned by", "owner:root"),
        ],
    ),
    (
        "Names like",
        &[
            ("A pattern", "name:IMG_*"),
            ("Exactly this", "\"last year\""),
            ("An expression", "/^img_[0-9]+/"),
        ],
    ),
    (
        "Together",
        &[("Either", "jpg | png"), ("Without", "-draft")],
    ),
];

/// The colours of a text in the filter's language: the accent for what it understood as a
/// condition, and red for what it could not.
pub(super) fn conditions(look: &Look, filter: &Filter) -> Vec<Span> {
    let c = &look.colors;
    let colored = |ranges: &[std::ops::Range<usize>], color| {
        let spans = ranges
            .iter()
            .map(move |at| Span::new(at.start, at.end).color(color));
        spans.collect::<Vec<_>>()
    };
    let mut spans = colored(&filter.conditions_at, c.accent_text);
    spans.extend(colored(&filter.mistakes_at, c.danger));
    spans
}

/// The colours of the filter of `tab`. What it means was read without the blanks around it.
pub fn filter_spans(look: &Look, tab: &Tab) -> Vec<Span> {
    let text = &tab.filter.text;
    let blank = text.len() - text.trim_start().len();
    let by = u32::try_from(blank).unwrap_or(0);
    let mut spans = conditions(look, tab.wanted());
    for span in &mut spans {
        span.start += by;
        span.end += by;
    }
    spans
}

/// What `text` means now.
pub(super) fn read(text: &str) -> Filter {
    parse(text, maia_base::time::now(), &people::numbers)
}

/// What is wrong with `text`, whose meaning is `filter`.
pub(super) fn mistake(text: &str, filter: &Filter) -> Option<String> {
    let at = filter.mistakes_at.first()?;
    let part = text.get(at.clone()).unwrap_or(text);
    Some(format!("“{part}” is not a regular expression"))
}

/// What is wrong with the filter of `panel`, just below it.
pub fn filter_note(app: &App, panel: &Panel) -> Option<El> {
    let (look, tab) = (&app.look, panel.tab());
    let wrong = mistake(tab.filter.text.trim(), tab.wanted())?;
    let c = &look.colors;
    let note = rune::row()
        .key(format!("{}/note", panel.id))
        // As wide as the field at its narrowest, so that the panel never cuts it.
        .max_w(240.0)
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .role("status")
        .child(rune::icon(&icons::TRIANGLE_ALERT, 14.0).color(c.danger))
        .child(words(wrong, style::TEXT, c.ink).shrink().min_w(0.0));
    let note = look.float(note, style::CONTROL);
    Some(note.anchored_fit(
        format!("{}/field", filter_key(panel.id)),
        rune::Side::Bottom,
        rune::Align::End,
        6.0,
    ))
}

/// What is in the filter of `panel` while it is used: how much it found, where the words are
/// looked for, and what else it knows.
pub fn filter_buttons(app: &App, panel: &Panel) -> Vec<El> {
    let (look, tab, id) = (&app.look, panel.tab(), panel.id);
    let found = tab.view.shown.folders + tab.view.shown.files;
    let found = (!tab.filter.text.trim().is_empty()).then(|| {
        let ink = if found == 0 {
            look.colors.danger
        } else {
            look.colors.quiet
        };
        line(say::number(found as u64), style::META, ink)
            .key(format!("{id}/found"))
            .label(say::count(found, "item fits", "items fit"))
            .px(4.0)
    });
    let inside = (tab.is_real() && tab.smart.is_none()).then(|| {
        IconButton::new(
            look,
            format!("{id}/inside"),
            &icons::TEXT_SEARCH,
            "Search in Files",
        )
        .keys(crate::keys::caps(
            &app.keymap,
            maia_config::Command::ContentSearch,
        ))
        .on(tab.searches_contents())
        .size(24.0)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.run(maia_config::Command::ContentSearch, tx);
        })
        .el()
    });
    let known = IconButton::new(look, format!("{id}/known"), &icons::PLUS, "Add a Condition")
        .size(24.0)
        .on_press(move |app: &mut App, tx: &mut Tx| app.conditions_menu(id, tx))
        .el();
    found.into_iter().chain(inside).chain([known]).collect()
}

impl App {
    /// The menu of what the filter knows; what is chosen is put behind what is typed.
    fn conditions_menu(&mut self, panel: Id, tx: &mut Tx) {
        let mut lines = Lines::new();
        for (head, known) in KNOWN {
            lines.rule().head(head);
            for (says, stands) in known {
                let mut item = Item::act(*says);
                if let Item::Act { note, .. } = &mut item {
                    (*stands).clone_into(note);
                }
                lines.line(item, move |app, tx| app.add_condition(panel, stands, tx));
            }
        }
        self.open_menu(lines, None, tx);
    }

    /// Puts `condition` behind what is in the filter, with the part that is only an example
    /// selected, to be typed over.
    fn add_condition(&mut self, panel: Id, condition: &str, tx: &mut Tx) {
        let Some(tab) = self.tab_of_mut(panel) else {
            return;
        };
        let typed = tab.filter.text.trim_end();
        let gap = if typed.is_empty() { "" } else { " " };
        let text = format!("{typed}{gap}{condition}");
        let start = text.len() - condition.len();
        let sign = condition.find([':', '<', '>']).map_or(0, |at| at + 1);
        let mut edit = TextEdit::new(&text);
        edit.anchor = start + sign;
        edit.focus = text.len();
        tab.filter = edit;
        tab.filter_changed();
        self.filtering = Some(panel);
        tx.focus_when_shown(filter_key(panel), false);
    }

    /// The folder that is typed as `text`: from the home folder on, with `~`, or whole.
    pub(super) fn folder_typed(&self, text: &str) -> std::path::PathBuf {
        let (text, home) = (text.trim(), &self.engines.around.folders.home);
        match text.strip_prefix('~') {
            Some("") => home.clone(),
            Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
            // Taken from the home folder unless it is whole.
            _ => home.join(Path::new(text)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_the_menu_offers_is_understood() {
        for (_, known) in KNOWN {
            for (_, stands) in known {
                let filter = read(stands);
                assert!(filter.has_conditions(), "{stands}");
                assert!(filter.mistakes_at.is_empty(), "{stands}");
            }
        }
    }

    #[test]
    fn what_is_no_expression_is_named() {
        let text = "size>1M /a(/";
        let wrong = mistake(text, &read(text));
        assert_eq!(wrong.as_deref(), Some("“/a(/” is not a regular expression"));
        assert_eq!(mistake("a(", &read("a(")), None);
    }
}
