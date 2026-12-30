//! The formats of Word, Excel and `PowerPoint` since 2007.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::super::epub::{MOST_TEXT, inside};
use super::super::xml::{Piece, Tag, plain};
use super::number::Format;
use super::writer::{Hidden, MOST_IN_CELL, Table, Writer};
use super::{MOST_PARTS, Reading};

/// Where the parts are that a part speaks of.
#[derive(Default)]
struct Relations {
    /// By the name that the part has for each.
    by_id: HashMap<String, PathBuf>,
    /// By what each is for, such as `styles`.
    by_kind: HashMap<String, PathBuf>,
    /// The folder of the part.
    folder: PathBuf,
}

impl Relations {
    /// Those of the part at `path`, or of the whole document where that is empty.
    fn of(document: &Reading<'_>, path: &Path) -> Self {
        let folder = path.parent().unwrap_or(Path::new(""));
        let mut name = path.file_name().unwrap_or_default().to_owned();
        name.push(".rels");
        let text = document.part(&folder.join("_rels").join(name));
        let mut found = Self {
            folder: folder.to_owned(),
            ..Self::default()
        };
        for piece in document.pieces(&text.unwrap_or_default()) {
            if let Piece::Tag(tag) = piece
                && tag.name == "Relationship"
                && let Some(target) = tag.attribute("Target")
            {
                let target = inside(folder, &target);
                let kind = tag.attribute("Type").unwrap_or_default();
                let kind = kind.rsplit('/').next().unwrap_or_default().to_owned();
                found.by_kind.entry(kind).or_insert_with(|| target.clone());
                found.by_id.extend(tag.attribute("Id").zip(Some(target)));
            }
        }
        found
    }

    /// The part that all others belong to, which most programs write as `usual`.
    fn main(document: &Reading<'_>, usual: &str) -> PathBuf {
        let mut of_all = Self::of(document, Path::new(""));
        let main = of_all.by_kind.remove("officeDocument");
        main.unwrap_or_else(|| usual.into())
    }

    /// The text of the part for this `kind`, if there is one that can be read. Where nothing is said
    /// of it, it has its usual name.
    fn part(&self, document: &Reading<'_>, kind: &str) -> Option<String> {
        let path = self.by_kind.get(kind).cloned();
        let path = path.unwrap_or_else(|| self.folder.join(kind).with_extension("xml"));
        document.part(&path).ok()
    }
}

/// Whether `tag` opens something that has more in it.
fn opens(tag: &Tag<'_>) -> bool {
    !tag.closes && !tag.empty
}

/// What a style makes of a paragraph.
#[derive(Clone, Copy, Debug)]
enum Style {
    Heading(usize),
    Item,
}

/// The styles of a document that make headings and lists. Their names are the same in all
/// languages, and what the paragraphs call them is not.
fn styles(document: &Reading<'_>, text: &str) -> HashMap<String, Style> {
    let mut found = HashMap::new();
    let mut open = None;
    for piece in document.pieces(text) {
        let Piece::Tag(tag) = piece else { continue };
        match tag.name {
            // A real name is short. This one is copied for all that is said of the style.
            "style" => {
                let name = tag.attribute("styleId").filter(|_| opens(&tag));
                open = name.filter(|name| name.len() < 256);
            }
            "name" => {
                let name = tag
                    .attribute("val")
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let level = match name.strip_prefix("heading ") {
                    Some(level) => level.parse().ok(),
                    None => (name == "title").then_some(1),
                };
                found.extend(open.clone().zip(level.map(Style::Heading)));
            }
            // Some headings are counted as lists are.
            "numId" if tag.attribute("val").is_some_and(|it| it != "0") => {
                if let Some(open) = open.clone() {
                    found.entry(open).or_insert(Style::Item);
                }
            }
            _ => {}
        }
    }
    found
}

/// The words of a document of Word.
pub(super) fn word(document: &Reading<'_>) -> Result<String, String> {
    let path = Relations::main(document, "word/document.xml");
    let text = document.part(&path)?;
    let known = Relations::of(document, &path).part(document, "styles");
    let styles = styles(document, &known.unwrap_or_default());
    let mut page = Writer::default();
    let (mut hidden, mut is_text) = (Hidden::default(), false);
    // What the paragraphs are that the open boxes stand in.
    let mut around = Vec::new();
    for piece in document.pieces(&text) {
        let tag = match piece {
            Piece::Text(text) => {
                if is_text && !hidden.is() {
                    page.add(&plain(text));
                }
                continue;
            }
            Piece::Tag(tag) => tag,
        };
        // What was taken out, how it looked before it was changed, and the second form of what older
        // versions cannot show.
        if matches!(tag.name, "del" | "moveFrom" | "Fallback") || tag.name.ends_with("PrChange") {
            hidden.tag(&tag);
        }
        if hidden.is() {
            continue;
        }
        match tag.name {
            "t" => is_text = opens(&tag),
            "p" => {
                page.end();
                (page.heading, page.is_item) = (None, false);
                if page.is_full() {
                    break;
                }
            }
            "pStyle" => {
                let style = tag.attribute("val").unwrap_or_default();
                match styles.get(&style) {
                    Some(Style::Heading(level)) => page.heading = Some(*level),
                    Some(Style::Item) => page.is_item = true,
                    None => {}
                }
            }
            "outlineLvl" => {
                let level: Option<usize> = tag.attribute("val").and_then(|it| it.parse().ok());
                page.heading = level.filter(|level| *level < 6).map(|level| level + 1);
            }
            // The number 0 takes a paragraph out of the list that its style puts it in.
            "numId" => page.is_item = tag.attribute("val").is_none_or(|number| number != "0"),
            "gridSpan" => {
                let wide = tag.attribute("val").and_then(|wide| wide.parse().ok());
                if let Some(table) = page.table() {
                    table.span(wide.unwrap_or(1));
                }
            }
            "tab" | "br" | "cr" => page.add(" "),
            "noBreakHyphen" => page.add("-"),
            // A box with paragraphs of its own, in the midst of one.
            "txbxContent" if opens(&tag) => {
                page.end();
                around.push((page.heading, page.is_item));
            }
            "txbxContent" => {
                page.end();
                (page.heading, page.is_item) = around.pop().unwrap_or_default();
            }
            "tbl" if tag.closes => page.end_table(),
            "tbl" if opens(&tag) => page.begin_table(),
            _ => cells(&mut page, &tag),
        }
    }
    Ok(page.finish())
}

/// The rows and cells of a table, which Word and `PowerPoint` call the same.
fn cells(page: &mut Writer, tag: &Tag<'_>) {
    match tag.name {
        "tc" => {
            page.end();
            if let Some(table) = page.table().filter(|_| opens(tag)) {
                table.cell();
            }
        }
        "tr" if tag.closes => {
            page.end();
            if let Some(table) = page.table() {
                table.end_row(1);
            }
        }
        _ => {}
    }
}

/// The words of a presentation, slide by slide.
pub(super) fn power_point(document: &Reading<'_>) -> Result<String, String> {
    let path = Relations::main(document, "ppt/presentation.xml");
    let text = document.part(&path)?;
    let known = Relations::of(document, &path).by_id;
    let slides = document.pieces(&text).filter_map(|piece| match piece {
        Piece::Tag(tag) if tag.name == "sldId" => known.get(&tag.relation()?),
        _ => None,
    });
    let mut out = String::new();
    for (at, path) in slides.take(MOST_PARTS).enumerate() {
        if out.len() > MOST_TEXT {
            break;
        }
        // One that is missing leaves the others.
        if let Ok(text) = document.part(path) {
            let (title, words) = slide(document, &text);
            add_slide(&mut out, at + 1, &title, &words);
        }
    }
    Ok(out)
}

/// Adds the slide with this `number`, under its title or, where it has none, its number.
pub(super) fn add_slide(out: &mut String, number: usize, title: &str, words: &str) {
    let mut head = Writer::default();
    head.heading = Some(2);
    if title.is_empty() {
        head.add(&format!("Slide {number}"));
    } else {
        head.add(title);
    }
    out.push_str(&head.finish());
    out.push_str(words);
}

/// The title and the words of a slide.
fn slide(document: &Reading<'_>, text: &str) -> (String, String) {
    let (mut page, mut title) = (Writer::default(), String::new());
    let (mut hidden, mut is_text) = (Hidden::default(), false);
    // What the shape is for that the words are in.
    let mut role = String::new();
    for piece in document.pieces(text) {
        let tag = match piece {
            Piece::Text(text) => {
                if is_text && !hidden.is() {
                    page.add(&plain(text));
                }
                continue;
            }
            Piece::Tag(tag) => tag,
        };
        if tag.name == "Fallback" {
            hidden.tag(&tag);
        }
        if hidden.is() {
            continue;
        }
        match tag.name {
            "sp" => role.clear(),
            "ph" => role = tag.attribute("type").unwrap_or_default(),
            "t" => is_text = opens(&tag),
            "p" => match role.as_str() {
                "title" | "ctrTitle" => {
                    let words = page.take_words();
                    if !title.is_empty() && !words.is_empty() {
                        title.push(' ');
                    }
                    title.push_str(&words);
                }
                // The date, the number and the foot of every slide.
                "dt" | "sldNum" | "ftr" => drop(page.take_words()),
                _ => page.end(),
            },
            "tab" | "br" => page.add(" "),
            "tbl" if tag.closes => page.end_table(),
            "tbl" if opens(&tag) => page.begin_table(),
            _ => cells(&mut page, &tag),
        }
    }
    (title, page.finish())
}

/// More of them than a sheet has rows are not kept.
const MOST_SHARED: usize = 1 << 20;

/// `words` on one line, and no more of them than a cell shows. One may stand in a million cells.
fn short(words: &str) -> String {
    let mut out = String::new();
    for word in words.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        // One more letter tells the table that there are more.
        let room = (MOST_IN_CELL + 1).saturating_sub(out.chars().count());
        out.extend(word.chars().take(room));
        if word.chars().nth(room).is_some() || room == 0 {
            break;
        }
    }
    out
}

/// The words that the cells of all sheets share, in the order they are counted.
fn shared(document: &Reading<'_>, text: &str) -> Vec<String> {
    let mut all = Vec::new();
    // How a word is spoken, in Japanese, stands beside it.
    let (mut hidden, mut is_text) = (Hidden::default(), false);
    for piece in document.pieces(text) {
        match piece {
            Piece::Tag(tag) => match tag.name {
                "si" if !tag.closes => {
                    if all.len() >= MOST_SHARED {
                        break;
                    }
                    all.push(String::new());
                }
                "rPh" => hidden.tag(&tag),
                "t" => is_text = opens(&tag),
                _ => {}
            },
            Piece::Text(text) if is_text && !hidden.is() => {
                if let Some(last) = all.last_mut() {
                    last.push_str(&plain(text));
                }
            }
            Piece::Text(_) => {}
        }
    }
    all.iter().map(|words| short(words)).collect()
}

/// The formats of cells, in the order they are counted.
fn formats(document: &Reading<'_>, styles: &str) -> Vec<Format> {
    let mut own = HashMap::new();
    let (mut all, mut is_cells) = (Vec::new(), false);
    for piece in document.pieces(styles) {
        let Piece::Tag(tag) = piece else { continue };
        let number = || tag.attribute("numFmtId").and_then(|it| it.parse().ok());
        match tag.name {
            "numFmt" => {
                let format = tag.attribute("formatCode").map(|code| Format::of(&code));
                own.extend(number().zip(format));
            }
            "cellXfs" => is_cells = opens(&tag),
            "xf" if is_cells && !tag.closes => {
                let number: u32 = number().unwrap_or_default();
                let format = own.get(&number).copied();
                all.push(format.unwrap_or_else(|| Format::built_in(number)));
            }
            _ => {}
        }
    }
    all
}

/// How much of all sheets is shown, in bytes of text. Tables take longer to lay out than words.
const MOST_OF_SHEETS: usize = 96 << 10;

/// What all sheets of a file need to be read.
struct Common {
    /// None when they cannot be read.
    shared: Option<Vec<String>>,
    formats: Vec<Format>,
    since_1904: bool,
}

/// The sheets of a file of Excel as tables, without those that are hidden.
pub(super) fn excel(document: &Reading<'_>) -> Result<String, String> {
    let path = Relations::main(document, "xl/workbook.xml");
    let text = document.part(&path)?;
    let known = Relations::of(document, &path);
    let mut since_1904 = false;
    let mut sheets = Vec::new();
    for piece in document.pieces(&text) {
        let Piece::Tag(tag) = piece else { continue };
        if tag.name == "workbookPr" {
            let says = tag.attribute("date1904");
            since_1904 = says.is_some_and(|it| it == "1" || it == "true");
        }
        let state = tag.attribute("state");
        if tag.name == "sheet"
            && state.is_none_or(|state| state == "visible")
            && let Some(path) = tag.relation().and_then(|id| known.by_id.get(&id))
        {
            sheets.push((tag.attribute("name").unwrap_or_default(), path));
        }
    }
    let common = Common {
        shared: known
            .part(document, "sharedStrings")
            .map(|text| shared(document, &text)),
        formats: formats(
            document,
            &known.part(document, "styles").unwrap_or_default(),
        ),
        since_1904,
    };
    let mut out = String::new();
    for (name, path) in sheets.iter().take(MOST_PARTS) {
        if out.len() > MOST_OF_SHEETS {
            out.push_str("*There are more sheets than are shown here.*\n");
            break;
        }
        let table = document
            .part(path)
            .and_then(|text| sheet(document, &text, &common));
        let table = table.map(|table| table.markdown());
        let table = table.unwrap_or_else(|_| "*This sheet cannot be shown here.*\n\n".to_owned());
        if !table.is_empty() {
            add_slide(&mut out, 0, name, &table);
        }
    }
    Ok(out)
}

/// The column that a cell such as `AB12` is in, from 0.
fn column(place: &str) -> Option<usize> {
    let letters = place.bytes().take_while(u8::is_ascii_alphabetic);
    let number = letters.take(4).fold(0, |sum, letter| {
        sum * 26 + usize::from(letter.to_ascii_uppercase() - b'A') + 1
    });
    number.checked_sub(1)
}

/// A sheet, or an error when its words are in a part that cannot be read: a table without them would
/// say something else.
fn sheet(document: &Reading<'_>, text: &str, common: &Common) -> Result<Table, String> {
    let mut table = Table::default();
    // The cell that is open: its column, its type, its format and what it says.
    let (mut at, mut kind, mut format) = (0, String::new(), Format::Plain);
    let (mut value, mut is_value) = (String::new(), false);
    let mut hidden = Hidden::default();
    for piece in document.pieces(text) {
        let tag = match piece {
            Piece::Text(text) => {
                if is_value && !hidden.is() {
                    value.push_str(&plain(text));
                }
                continue;
            }
            Piece::Tag(tag) => tag,
        };
        match tag.name {
            "rPh" => hidden.tag(&tag),
            "v" | "t" => is_value = opens(&tag),
            "c" if tag.closes => {
                let said = match kind.as_str() {
                    "s" => {
                        let number: Option<usize> = value.trim().parse().ok();
                        let shared = common.shared.as_ref().ok_or("no words")?;
                        let words = number.and_then(|at| shared.get(at));
                        words.cloned().unwrap_or_default()
                    }
                    "b" => if value.trim() == "1" { "TRUE" } else { "FALSE" }.to_owned(),
                    "str" | "inlineStr" | "e" | "d" => std::mem::take(&mut value),
                    _ => format.say(&value, common.since_1904),
                };
                table.put(at, &short(&said));
                at += 1;
            }
            "c" if !tag.empty => {
                // Without a place it is the one after the last.
                at = tag.attribute("r").and_then(|it| column(&it)).unwrap_or(at);
                kind = tag.attribute("t").unwrap_or_default();
                let style: Option<usize> = tag.attribute("s").and_then(|it| it.parse().ok());
                let style = style.and_then(|at| common.formats.get(at));
                format = style.copied().unwrap_or_default();
                value.clear();
            }
            "c" => at = tag.attribute("r").and_then(|it| column(&it)).unwrap_or(at) + 1,
            "row" if tag.closes => {
                table.end_row(1);
                if table.is_cut() {
                    break;
                }
                at = 0;
            }
            "row" => at = 0,
            "sheetData" if tag.closes => break,
            _ => {}
        }
    }
    // The row that it may have ended in.
    table.end_row(1);
    Ok(table)
}
