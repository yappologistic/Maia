//! The framework's own parts for documents and for editing, in the colours of the window.

use maia_ui::Look;
use rune::{Color, TextStyle};
use rune_kit::syntax::Syntax;
use rune_kit::{Kit, MarkdownStyle};

use super::paper::Letters;

/// The kit with the colours of `look`.
pub fn kit(look: &Look, letters: &Letters) -> Kit {
    let c = &look.colors;
    let mut kit = Kit::neutral(c.dark);
    let p = &mut kit.c;
    p.page = c.sheet;
    p.bg_base = c.sheet;
    p.bg_deep = c.desk;
    p.layer_01 = c.sheet;
    p.layer_02 = c.field;
    p.layer_03 = c.edge;
    p.text_base = c.ink;
    p.text_muted = c.quiet;
    p.text_faint = c.faint;
    p.text_strong = c.ink;
    p.text_weak = c.quiet;
    p.text_accent = c.accent_text;
    p.icon_base = c.ink;
    p.icon_muted = c.quiet;
    p.border_muted = c.line;
    p.border_base = c.line;
    p.border_strong = c.edge;
    p.border_focus = c.accent;
    p.hover = c.hover;
    p.pressed = c.press;
    kit.roles.link = Some(c.accent_text);
    kit.roles.added = Some(c.good);
    kit.roles.removed = Some(c.danger);
    kit.ty.mono = letters.font;
    kit
}

/// What the kit calls the parts of code, with their colours.
fn colours(code: &maia_theme::Code, ink: Color, quiet: Color) -> [(Syntax, Color); 13] {
    [
        (Syntax::Keyword, code.keyword),
        (Syntax::String, code.string),
        (Syntax::Regex, code.string),
        (Syntax::Number, code.number),
        (Syntax::Comment, code.comment),
        (Syntax::Type, code.kind),
        (Syntax::Function, code.function),
        (Syntax::Property, code.property),
        (Syntax::Attribute, code.meta),
        (Syntax::Punctuation, quiet),
        (Syntax::Operator, quiet),
        (Syntax::Parameter, ink),
        (Syntax::Variable, ink),
    ]
}

/// How a document looks whose text is `size` points high, in a column `wide` points wide.
pub fn page(look: &Look, letters: &Letters, size: f32, wide: f32) -> MarkdownStyle {
    let c = &look.colors;
    let kit = kit(look, letters);
    let body = TextStyle::new(size, 400.0).lh((size * 1.55).round());
    let head = |times: f32, weight: f32| {
        TextStyle::new((size * times).round(), weight).lh((size * times * 1.35).round())
    };
    let small = TextStyle {
        size: size * 0.92,
        line_height: (size * 1.45).round(),
        ..letters.font
    };
    let mut style = MarkdownStyle::from_kit(&kit)
        .body_font(body)
        .code_block_font(small)
        .code_block(c.ink.alpha(0.05), Color::TRANSPARENT)
        .code_block_padding(12.0, 10.0)
        .code_block_radius(look.corner(maia_ui::style::CONTROL))
        .table_radius(look.corner(maia_ui::style::CONTROL))
        .text_width(wide)
        .task_checkbox(
            (size + 1.0).round(),
            look.corner(4.0),
            5.0,
            None,
            c.accent,
            c.on_accent,
            Color::TRANSPARENT,
            c.faint,
        )
        .heading_font(1, head(1.6, 650.0))
        .heading_font(2, head(1.3, 650.0))
        .heading_font(3, head(1.1, 650.0));
    for (kind, color) in colours(&c.code, c.ink, c.quiet) {
        style = style.syntax(kind, color);
    }
    style
}
