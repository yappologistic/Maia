//! The colours of one line of code.

use std::cell::RefCell;
use std::path::Path;

use maia_text::language::language_for;
use maia_theme::Code;
use rune::{Color, Span};
use rune_highlights::{Highlighter, Lang, Token};

/// Tells the words of a line apart. Each line stands alone: what began on a line before it, a
/// long comment or a text, is not known.
#[derive(Default)]
pub(super) struct Pen(RefCell<Highlighter>);

impl Pen {
    /// Colours for `line` of the file at `path`.
    pub(super) fn spans(&self, code: &Code, path: &Path, line: &str) -> Vec<Span> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let Some(language) = language_for(&name, "").and_then(Lang::from_name) else {
            return Vec::new();
        };
        // Drawing is not begun again while it is under way; if it were, a line has no colours.
        let Ok(mut pen) = self.0.try_borrow_mut() else {
            return Vec::new();
        };
        let words = pen.highlight(language, line).into_iter();
        let painted = words.filter_map(|(range, token)| {
            let color = color_of(code, token)?;
            Some(Span::new(range.start, range.end).color(color))
        });
        painted.collect()
    }
}

/// The colour of a kind of word, by the first part of its name.
fn color_of(code: &Code, token: Token) -> Option<Color> {
    let name = token.name();
    let first = name.split('.').next().unwrap_or(name);
    Some(match first {
        "keyword" | "preproc" => code.keyword,
        "type" | "constructor" | "enum" | "namespace" => code.kind,
        "string" => code.string,
        "comment" => code.comment,
        "number" | "boolean" | "constant" => code.number,
        "function" => code.function,
        "property" | "tag" | "selector" => code.property,
        "attribute" | "label" => code.meta,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_a_line_are_told_apart() {
        let colors = maia_ui::Look::new(maia_theme::by_id("").colors()).colors;
        let line = "let name = \"x\"; // why";
        let spans = Pen::default().spans(&colors.code, Path::new("/a/main.rs"), line);
        let color = |word: &str| {
            let at = u32::try_from(line.find(word).unwrap()).unwrap();
            let span = spans.iter().find(|span| span.start <= at && at < span.end);
            span.and_then(|span| span.color)
        };
        assert_eq!(color("let"), Some(colors.code.keyword));
        assert_eq!(color("\"x\""), Some(colors.code.string));
        assert_eq!(color("why"), Some(colors.code.comment));
        let plain = Pen::default().spans(&colors.code, Path::new("/a/notes"), line);
        assert_eq!(plain, []);
    }
}
