//! The Open Document formats, of LibreOffice and others: text, sheets and slides are all in one
//! part, and written alike.

use std::collections::HashSet;

use super::super::epub::MOST_TEXT;
use super::super::xml::{Piece, Tag, plain};
use super::Reading;
use super::microsoft::add_slide;
use super::writer::{Hidden, MOST_COLUMNS, Writer};

/// A slide that is being read.
#[derive(Default)]
struct Slide {
    title: String,
    /// Whether the frame that the words are in is the one of the title.
    is_title: bool,
    page: Writer,
}

/// How often what `tag` begins is there.
fn times(tag: &Tag<'_>, name: &str) -> usize {
    let times = tag.attribute(name).and_then(|times| times.parse().ok());
    times.unwrap_or(1)
}

/// The styles of tables that are not shown.
fn hidden_styles(document: &Reading<'_>, text: &str) -> HashSet<String> {
    let mut found = HashSet::new();
    let mut open = None;
    for piece in document.pieces(text) {
        let Piece::Tag(tag) = piece else { continue };
        match tag.name {
            "style" => open = tag.attribute("name").filter(|_| !tag.closes),
            "table-properties" if tag.attribute("display").is_some_and(|it| it == "false") => {
                found.extend(open.take());
            }
            // The styles come first.
            "body" => break,
            _ => {}
        }
    }
    found
}

/// The words of `content.xml`.
pub(super) fn content(document: &Reading<'_>, text: &str) -> String {
    let mut out = String::new();
    let mut page = Writer::default();
    let mut slide: Option<Slide> = None;
    let mut slides = 0;
    let hidden_styles = hidden_styles(document, text);
    let mut hidden = Hidden::default();
    // Paragraphs that are open: a note is in the one it belongs to.
    let mut open = 0_usize;
    let mut lists = 0_usize;
    // How often the open row and the open cell are there, for each table that is open.
    let mut tables: Vec<[usize; 2]> = Vec::new();
    let mut is_sheet = false;
    let mut hidden_tables = 0_usize;
    for piece in document.pieces(text) {
        let now = slide.as_mut().map_or(&mut page, |slide| &mut slide.page);
        let tag = match piece {
            Piece::Text(text) => {
                if open > 0 && !hidden.is() && hidden_tables == 0 {
                    now.add(&plain(text));
                }
                continue;
            }
            Piece::Tag(tag) => tag,
        };
        // Remarks, notes, what was taken out, what the speaker says, and what pictures are of.
        let is_beside = matches!(
            tag.name,
            "annotation" | "note" | "tracked-changes" | "notes"
        );
        if is_beside || matches!(tag.written, "svg:title" | "svg:desc") {
            hidden.tag(&tag);
        }
        // A table is hidden to its end, with those in it.
        if tag.name == "table" {
            if tag.closes && hidden_tables > 0 {
                hidden_tables -= 1;
                continue;
            }
            let style = tag.attribute("style-name");
            let is_hidden = style.is_some_and(|style| hidden_styles.contains(&style));
            if hidden_tables > 0 || is_hidden && !tag.closes {
                hidden_tables += usize::from(!tag.empty);
                continue;
            }
        }
        if hidden.is() || hidden_tables > 0 {
            continue;
        }
        let begins = !tag.closes && !tag.empty;
        match tag.name {
            "spreadsheet" => {
                is_sheet = begins;
                now.is_sheet = begins;
            }
            "p" | "h" if tag.closes => {
                open = open.saturating_sub(1);
                match &mut slide {
                    Some(slide) if slide.is_title => {
                        let words = slide.page.take_words();
                        if !slide.title.is_empty() && !words.is_empty() {
                            slide.title.push(' ');
                        }
                        slide.title.push_str(&words);
                    }
                    Some(slide) => slide.page.end(),
                    None => page.end(),
                }
                if page.is_full() || out.len() > MOST_TEXT {
                    break;
                }
            }
            "p" | "h" if begins => {
                now.end();
                open += 1;
                let level = (tag.name == "h").then(|| times(&tag, "outline-level"));
                (now.heading, now.is_item) = (level, lists > 0);
            }
            "s" | "tab" | "line-break" if !tag.closes => now.add(" "),
            "list" if tag.closes => lists = lists.saturating_sub(1),
            "list" if begins => lists += 1,
            "table" if tag.closes => {
                now.end_table();
                tables.pop();
            }
            "table" if begins => {
                if is_sheet && tables.is_empty() {
                    now.end();
                    now.heading = Some(2);
                    now.add(&tag.attribute("name").unwrap_or_default());
                    now.end();
                }
                now.begin_table();
                tables.push([1, 1]);
            }
            "table-row" if tag.closes => {
                if let Some((table, [rows, _])) = now.table().zip(tables.last()) {
                    table.end_row(*rows);
                }
            }
            "table-row" => {
                if let Some([rows, _]) = tables.last_mut() {
                    *rows = times(&tag, "number-rows-repeated");
                }
            }
            "table-cell" | "covered-table-cell" if tag.closes => {
                now.end();
                if let Some((table, [_, cells])) = now.table().zip(tables.last()) {
                    table.repeat(*cells);
                }
            }
            "table-cell" | "covered-table-cell" => {
                now.end();
                if let Some((table, [_, cells])) = now.table().zip(tables.last_mut()) {
                    *cells = times(&tag, "number-columns-repeated").min(MOST_COLUMNS);
                    table.cell();
                    if tag.empty {
                        table.repeat(*cells);
                    }
                }
            }
            "frame" => {
                if let Some(slide) = &mut slide {
                    let class = tag.attribute("class").filter(|_| begins);
                    slide.is_title = class.is_some_and(|class| class == "title");
                }
            }
            "page" if begins => slide = Some(Slide::default()),
            "page" if tag.closes => {
                if let Some(done) = slide.take() {
                    slides += 1;
                    add_slide(&mut out, slides, &done.title, &done.page.finish());
                }
            }
            _ => {}
        }
    }
    out.push_str(&page.finish());
    out
}
