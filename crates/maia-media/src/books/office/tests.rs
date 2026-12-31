use std::cell::{Cell, RefCell};
use std::path::Path;
use std::thread;
use std::time::Duration;

use maia_base::work::Cancel;

use super::number::Format;
use super::{LARGEST_PART, PATIENCE, read_within, read_words};

/// The words of a document that is made of these parts, or why there are none.
fn words(extension: &str, parts: &[(&str, &str)]) -> Result<String, String> {
    let read = |wanted: &Path, most: usize| {
        let found = parts.iter().find(|(name, _)| Path::new(name) == wanted);
        let (_, text) = found.ok_or("No such file")?;
        if text.len() > most {
            return Err("Too large".to_owned());
        }
        Ok(text.as_bytes().to_vec())
    };
    read_words(&read, extension, &Cancel::new()).map(|book| book.text)
}

const STYLES: &str = r#"<w:styles><w:style w:styleId="berschrift1"><w:name w:val="heading 1"/>
<w:pPr><w:numPr/></w:pPr></w:style><w:style w:styleId="Punkt"><w:name w:val="List Bullet"/><w:pPr>
<w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:style></w:styles>"#;

#[test]
fn a_document_of_word_keeps_its_headings_lists_and_tables() {
    let text = r#"<w:document><w:body>
<w:p><w:pPr><w:pStyle w:val="berschrift1"/></w:pPr><w:r><w:t>To the</w:t></w:r><w:r><w:t xml:space="preserve"> sea</w:t></w:r></w:p>
<w:p><w:pPr><w:outlineLvl w:val="1"/></w:pPr><w:r><w:t>What *to* pack</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="Punkt"/></w:pPr><w:r><w:t>Tea &amp; boots</w:t></w:r></w:p>
<w:p><w:r><w:t>One</w:t><w:br/><w:t>two</w:t><w:instrText>PAGE</w:instrText></w:r>
<w:del><w:r><w:delText>gone</w:delText></w:r></w:del><w:moveFrom><w:r><w:t>moved</w:t></w:r></w:moveFrom></w:p>
<w:p><mc:AlternateContent><mc:Choice><w:t>box</w:t></mc:Choice><mc:Fallback><w:t>again</w:t></mc:Fallback></mc:AlternateContent></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Thing</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Price</w:t></w:r></w:p></w:tc></w:tr>
<w:tr><w:tc><w:p><w:r><w:t>a|b</w:t></w:r></w:p><w:p><w:r><w:t>c</w:t></w:r></w:p></w:tc><w:tc>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>in</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>side</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/></w:tc></w:tr></w:tbl>
<w:p><w:r><w:t>The end</w:t></w:r></w:p></w:body></w:document>"#;
    let parts = [("word/document.xml", text), ("word/styles.xml", STYLES)];
    assert_eq!(
        words("DOCX", &parts).unwrap(),
        "# To the sea\n\n## What \\*to\\* pack\n\n- Tea & boots\n\nOne two\n\nbox\n\n\
         | Thing | Price |\n| --- | --- |\n| a\\|b c | in side |\n\nThe end\n\n"
    );
}

/// A file of Excel with this in its first sheet.
fn sheet(cells: &str) -> Result<String, String> {
    let book = r#"<workbook><workbookPr/><sheets><sheet name="One_1" sheetId="1" r:id="rId3"/>
<sheet name="Secret" sheetId="2" state="hidden" r:id="rId4"/><sheet name="Gone" r:id="rId9"/></sheets></workbook>"#;
    let relations = r#"<Relationships><Relationship Id="rId3" Target="/xl/worksheets/a.xml"/>
<Relationship Id="rId4" Target="worksheets/b.xml"/><Relationship Id="rId9" Target="gone.xml"/></Relationships>"#;
    let styles = r#"<styleSheet><numFmts><numFmt numFmtId="170" formatCode="dd\.mm\.yyyy;@"/></numFmts>
<cellStyleXfs><xf numFmtId="9"/></cellStyleXfs><cellXfs><xf numFmtId="0"/><xf numFmtId="170"/><xf numFmtId="9"/></cellXfs></styleSheet>"#;
    let shared = "<sst><si><t>Tea</t></si><si><r><t>Bread </t></r><r><t>&lt;b&gt;</t></r><rPh><t>no</t></rPh></si></sst>";
    let cells = format!("<worksheet><sheetData>{cells}</sheetData></worksheet>");
    words(
        "xlsx",
        &[
            ("xl/workbook.xml", book),
            ("xl/_rels/workbook.xml.rels", relations),
            ("xl/styles.xml", styles),
            ("xl/sharedStrings.xml", shared),
            ("xl/worksheets/a.xml", &cells),
            (
                "xl/worksheets/b.xml",
                "<row><c t=\"str\"><v>secret</v></c></row>",
            ),
        ],
    )
}

#[test]
fn a_sheet_says_what_its_cells_say() {
    let cells = r#"<row r="2"><c r="B2" t="s"><v>0</v></c><c r="C2" t="s"><v>1</v></c><c r="D2" s="1"/></row><row r="3"/>
<row r="4"><c r="B4" s="1"><v>46386</v></c><c r="D4"><f>A1+B1</f><v>0.30000000000000004</v></c></row>
<row r="5"><c r="B5" t="b"><v>1</v></c><c s="2"><v>0.255</v></c><c t="inlineStr"><is><t>in</t></is></c><c t="s"><v>77</v></c></row>"#;
    assert_eq!(
        sheet(cells).unwrap(),
        "## One\\_1\n\n| Tea | Bread \\<b\\> |  |\n| --- | --- | --- |\n| 2026-12-30 |  | 0.3 |\n\
         | TRUE | 25.5% | in |\n\n## Gone\n\n*This sheet cannot be shown here.*\n\n"
    );
}

#[test]
fn numbers_are_said_as_their_format_wants() {
    let said = |code: &str, number: &str| Format::of(code).say(number, false);
    assert_eq!(said("General", "12.5"), "12.5");
    assert_eq!(said("#,##0.00\\ \"days\"", "1200"), "1200");
    assert_eq!(said("[Red]0.0%", "0.07"), "7%");
    assert_eq!(
        said("[$-409]d/m/yy h:mm AM/PM;@", "45351.75"),
        "2024-02-29 18:00"
    );
    assert_eq!(said("hh:mm", "0.5"), "12:00");
    // Dates of Chinese, Japanese and Korean sheets have only a number.
    assert_eq!(Format::built_in(31).say("46386", false), "2026-12-30");
    assert_eq!(Format::built_in(32).say("0.5", false), "12:00");
    assert_eq!(said("mm:ss", "0.5242592592592593"), "12:34:56");
    // The last second of a year is not the next one.
    assert_eq!(said("yyyy-mm-dd", "45291.99998842593"), "2023-12-31");
    assert_eq!(
        said("d/m/yy h:mm", "45291.99998842593"),
        "2023-12-31 23:59:59"
    );
    assert_eq!(said("[h]:mm", "1.5"), "36:00");
    assert_eq!(said("mmm", "1"), "1900-01-01");
    assert_eq!(said("yyyy", "59"), "1900-02-28");
    assert_eq!(said("yyyy", "61"), "1900-03-01");
    assert_eq!(Format::built_in(14).say("0", true), "1904-01-01");
    // Whatever stands there, it is said and nothing breaks.
    for number in ["-1", "1e300", "NaN", "inf", "words", ""] {
        let said = said("yyyy-mm-dd", number);
        assert!(said.len() < 20, "{number}: {said}");
    }
}

#[test]
fn slides_come_in_their_order_under_their_titles() {
    let deck = r#"<p:presentation><p:sldIdLst><p:sldId id="256" r:id="rId7"/><p:sldId id="257" r:id="rId2"/>
<p:sldId id="258" r:id="none"/></p:sldIdLst></p:presentation>"#;
    let relations = r#"<Relationship Id="rId2" Target="slides/slide1.xml"/><Relationship Id="rId7" Target="slides/slide2.xml"/>"#;
    let first = r#"<p:sld><p:sp><p:ph type="body"/><a:p><a:r><a:t>Words</a:t></a:r></a:p></p:sp>
<p:sp><p:ph type="title"/><a:p><a:r><a:t>The title</a:t></a:r></a:p></p:sp><p:sp><p:ph type="sldNum"/><a:p><a:fld><a:t>1</a:t></a:fld></a:p></p:sp></p:sld>"#;
    let second = "<p:sld><p:sp><a:p><a:t>Loose</a:t></a:p></p:sp></p:sld>";
    let parts = [
        ("ppt/presentation.xml", deck),
        ("ppt/_rels/presentation.xml.rels", relations),
        ("ppt/slides/slide1.xml", second),
        ("ppt/slides/slide2.xml", first),
    ];
    assert_eq!(
        words("pptx", &parts).unwrap(),
        "## The title\n\nWords\n\n## Slide 2\n\nLoose\n\n"
    );
}

#[test]
fn open_documents_are_read_whichever_they_are() {
    let text = r#"<office:automatic-styles><number:text>no</number:text></office:automatic-styles><office:body><office:text>
<text:tracked-changes><text:p>gone</text:p></text:tracked-changes><text:h text:outline-level="2">Head</text:h>
<text:p>One<text:s text:c="3"/>two<office:annotation><text:p>remark</text:p></office:annotation></text:p>
<text:list><text:list-item><text:p>item</text:p></text:list-item></text:list><text:p>end</text:p></office:text></office:body>"#;
    assert_eq!(
        words("odt", &[("content.xml", text)]).unwrap(),
        "## Head\n\nOne two\n\n- item\n\nend\n\n"
    );
    let sheets = r#"<style:style style:name="ta2"><style:table-properties table:display="false"/></style:style>
<office:body><office:spreadsheet><table:table table:name="Money" table:style-name="ta1">
<table:table-row><table:table-cell table:number-columns-repeated="2"/><table:table-cell><text:p>a</text:p></table:table-cell>
<table:table-cell table:number-columns-repeated="2"><text:p>b</text:p></table:table-cell><table:table-cell table:number-columns-repeated="16379"/></table:table-row>
<table:table-row table:number-rows-repeated="1048575"><table:table-cell table:number-columns-repeated="16384"/></table:table-row></table:table>
<table:table table:name="Secret" table:style-name="ta2"><table:table-row><table:table-cell><text:p>secret</text:p></table:table-cell></table:table-row></table:table>
</office:spreadsheet></office:body>"#;
    assert_eq!(
        words("ods", &[("content.xml", sheets)]).unwrap(),
        "## Money\n\n| a | b | b |\n| --- | --- | --- |\n\n"
    );
    let slides = r#"<office:presentation><draw:page draw:name="page1"><draw:frame presentation:class="title"><draw:text-box><text:p>Hello</text:p></draw:text-box></draw:frame>
<draw:frame><draw:text-box><text:p>there</text:p></draw:text-box></draw:frame><presentation:notes><text:p>say this</text:p></presentation:notes></draw:page></office:presentation>"#;
    assert_eq!(
        words("odp", &[("content.xml", slides)]).unwrap(),
        "## Hello\n\nthere\n\n"
    );
}

#[test]
fn what_is_too_much_is_cut_and_says_so() {
    let row = |cell: &str| format!("<row>{}</row>", cell.repeat(60));
    let wide = sheet(&row("<c><v>1</v></c>")).unwrap();
    assert!(wide.contains("*There is more in this table than is shown here.*"));
    let long = sheet(&row("<c><v>1</v></c>").repeat(5000)).unwrap();
    assert!(long.lines().count() < 520);
    let letters = format!("<row><c t=\"str\"><v>{}</v></c></row>", "ä".repeat(10_000));
    assert!(sheet(&letters).unwrap().len() < 1000);
    let everywhere = r#"<office:spreadsheet><table:table table:name="x"><table:table-row table:number-rows-repeated="99999999999">
<table:table-cell table:number-columns-repeated="99999999999"><text:p>much</text:p></table:table-cell></table:table-row></table:table>"#;
    let everywhere = words("ods", &[("content.xml", everywhere)]).unwrap();
    let more = "*There is more in this table than is shown here.*";
    assert!(everywhere.len() < 600_000 && everywhere.contains(more));
    // Also when nothing but empty cells comes behind the ones without room.
    let filled = "<table:table-cell><text:p>1</text:p></table:table-cell>".repeat(27);
    let filled = format!(
        r#"<office:spreadsheet><table:table table:name="x"><table:table-row>{filled}<table:table-cell table:number-columns-repeated="900"/></table:table-row></table:table>"#
    );
    assert!(words("ods", &[("content.xml", &filled)]).is_ok_and(|it| it.contains(more)));
    let text = format!(
        "<w:body>{}",
        "<w:p><w:t>Some words.</w:t></w:p>".repeat(100_000)
    );
    let text = words("docx", &[("word/document.xml", &text)]).unwrap();
    assert!(text.len() < 500 << 10);
    assert!(text.ends_with("words.\n\n*The rest of the document is not shown here.*\n"));
}

#[test]
fn what_is_broken_or_locked_has_a_reason_and_nothing_leads_out() {
    for extension in ["docx", "xlsx", "pptx", "odt", "txt"] {
        assert_eq!(
            words(extension, &[]).unwrap_err(),
            "Can't preview this document"
        );
    }
    let empty = words("docx", &[("word/document.xml", "<w:p/>")]);
    assert_eq!(empty.unwrap_err(), "There are no words in this document");
    // Ends without beginnings, and beginnings without ends.
    for broken in [
        "</w:tbl></w:tc></w:tr></w:p><w:t>x",
        "<w:tbl><w:tbl><w:tc><w:t>x</w:t><w:tr>",
        "</w:del></mc:Fallback><w:tc><w:t>x</w:t></w:tc>",
    ] {
        assert!(words("docx", &[("word/document.xml", broken)]).is_ok_and(|it| it.contains('x')));
    }
    let ends = r#"<style:style style:name="h"><style:table-properties table:display="false"/></style:style>
</table:table table:style-name="h"><text:p>after</text:p>"#;
    let ends = words("odt", &[("content.xml", ends)]);
    assert_eq!(ends.as_deref(), Ok("after\n\n"));
    let relations = r#"<Relationship Id="a" Target="../../../../etc/passwd"/>"#;
    let deck = r#"<p:sldId id="1" r:id="a"/>"#;
    let asked = RefCell::new(Vec::new());
    let read = |path: &Path, most: usize| {
        assert!(most <= LARGEST_PART);
        asked.borrow_mut().push(path.to_owned());
        Ok(if path.ends_with("presentation.xml") {
            deck
        } else {
            relations
        }
        .as_bytes()
        .to_vec())
    };
    let _ = read_words(&read, "pptx", &Cancel::new());
    assert_eq!(asked.borrow().last().unwrap(), Path::new("etc/passwd"));
}

#[test]
fn a_small_file_that_says_it_is_huge_is_not_read_forever() {
    let sheets = r#"<sheet name="a" r:id="a"/>"#.repeat(900);
    let relations = r#"<Relationship Id="a" Target="a.xml"/>"#;
    let (read_in_all, tried) = (Cell::new(0), Cell::new(0));
    let read = |path: &Path, most: usize| {
        let bytes = match path.file_name().and_then(|name| name.to_str()) {
            Some("workbook.xml") => sheets.clone().into_bytes(),
            Some("workbook.xml.rels") => relations.as_bytes().to_vec(),
            Some("a.xml") => {
                tried.set(tried.get() + 1);
                if most < 40 << 20 {
                    return Err("Too large".to_owned());
                }
                vec![b' '; 40 << 20]
            }
            _ => return Err("no".to_owned()),
        };
        read_in_all.set(read_in_all.get() + bytes.len());
        Ok(bytes)
    };
    let _ = read_words(&read, "xlsx", &Cancel::new());
    assert!(read_in_all.get() <= super::MOST_READ);
    assert!(tried.get() < 30, "{}", tried.get());
}

/// One long word in every cell, which is a small file once it is packed.
#[test]
fn a_long_word_in_many_cells_is_not_copied_for_each() {
    let begun = std::time::Instant::now();
    let shared = format!("<si><t>{}</t></si>", "a ".repeat(2 << 20));
    let cells = "<row>".to_owned() + &r#"<c t="s"><v>0</v></c>"#.repeat(20_000) + "</row>";
    let parts = [
        ("xl/workbook.xml", r#"<sheet name="a" r:id="a"/>"#),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationship Id="a" Target="a.xml"/>"#,
        ),
        ("xl/sharedStrings.xml", &shared),
        ("xl/a.xml", &cells),
    ];
    let words = words("xlsx", &parts).unwrap();
    assert!(words.contains("a a") && words.len() < 20_000);
    // It took minutes. A slow computer needs a second.
    assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
}

fn docx(body: &str) -> String {
    words(
        "docx",
        &[("word/document.xml", body), ("word/styles.xml", STYLES)],
    )
    .unwrap()
}

#[test]
fn a_letter_in_a_table_is_read_as_a_letter() {
    let long = "A sentence of a letter. ".repeat(20);
    let paragraph = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    let head = "<w:p><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr><w:t>Dear city</w:t></w:p>";
    // The frame of a letter, in the frame of a page.
    let letter = format!(
        "<w:tbl><w:tr><w:tc>{head}{}{}</w:tc><w:tc>{}</w:tc></w:tr></w:tbl>",
        paragraph(&long),
        paragraph("Yours"),
        paragraph("Page 1")
    );
    let page = format!("<w:tbl><w:tr><w:tc>{letter}</w:tc></w:tr></w:tbl>");
    let wanted = format!("# Dear city\n\n{}\n\nYours\n\nPage 1\n\n", long.trim());
    assert_eq!(docx(&letter), wanted);
    assert_eq!(docx(&page), wanted);
}

#[test]
fn cells_stand_under_the_heads_they_belong_to() {
    let cell = |text: &str, more: &str| {
        format!("<w:tc><w:tcPr>{more}</w:tcPr><w:p><w:t>{text}</w:t></w:p></w:tc>")
    };
    let table = format!(
        "<w:tbl><w:tr>{}{}</w:tr><w:tr>{}{}{}</w:tr></w:tbl>",
        cell("a b", "<w:gridSpan w:val=\"2\"/>"),
        cell("c", ""),
        cell("1", ""),
        cell("2", ""),
        cell("3", "")
    );
    assert_eq!(
        docx(&table),
        "| a b |  | c |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n\n"
    );
}

#[test]
fn small_things_are_said_as_they_are_written() {
    let out = r#"<w:p><w:pPr><w:pStyle w:val="Punkt"/><w:numPr><w:numId w:val="0"/></w:numPr></w:pPr><w:t>no item &amp;amp;</w:t></w:p>"#;
    assert_eq!(docx(out), "no item \\&amp;\n\n");
    // A program that names the parts in its own way.
    let main =
        r#"<Relationship Id="a" Type="http://x/officeDocument" Target="/word/document2.xml"/>"#;
    let text = "<w:p><w:t>found</w:t></w:p>";
    let parts = [("_rels/.rels", main), ("word/document2.xml", text)];
    assert_eq!(words("docx", &parts).as_deref(), Ok("found\n\n"));
    let note = r#"<text:h text:outline-level="1">My<text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>note</text:p></text:note-body></text:note> <text:title>report</text:title></text:h>
<text:p><draw:frame><svg:title>a picture</svg:title></draw:frame>end</text:p>"#;
    let note = words("odt", &[("content.xml", note)]);
    assert_eq!(note.as_deref(), Ok("# My report\n\nend\n\n"));
    let sheets = r#"<style:style style:name=""><style:table-properties table:display="false"/></style:style><office:spreadsheet>
<table:table table:name="A"><table:table-row><table:table-cell><text:p>1</text:p></table:table-cell></table:table-row></table:table>
<table:table table:name="B"><table:table-row><table:table-cell><text:p>2</text:p></table:table-cell></table:table-row></table:table>"#;
    let sheets = words("ods", &[("content.xml", sheets)]).unwrap();
    assert!(sheets.contains("## A\n\n| 1 |") && sheets.contains("## B\n\n| 2 |"));
}

#[test]
fn a_sheet_without_its_words_is_not_shown_as_if_it_had_none() {
    let parts = [
        ("xl/workbook.xml", r#"<sheet name="a" r:id="a"/>"#),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationship Id="a" Target="a.xml"/>"#,
        ),
        (
            "xl/a.xml",
            r#"<row><c t="s"><v>0</v></c><c><v>42</v></c></row>"#,
        ),
    ];
    let words = words("xlsx", &parts).unwrap();
    assert_eq!(words, "## a\n\n*This sheet cannot be shown here.*\n\n");
}

#[test]
fn no_shape_of_a_file_takes_long_or_much() {
    let begun = std::time::Instant::now();
    let many = "<w:p><w:t>word</w:t></w:p>".repeat(200_000);
    let one_cell = docx(&format!("<w:tbl><w:tr><w:tc>{many}</w:tc></w:tr></w:tbl>"));
    assert!(one_cell.contains("word\n\nword") && one_cell.len() < 500 << 10);
    let deep = docx(&("<w:tbl><w:tr><w:tc>".repeat(100_000) + "<w:p><w:t>down here</w:t></w:p>"));
    assert_eq!(deep, "down here\n\n");
    let inner = r#"<table:table><table:table-row table:number-rows-repeated="500"><table:table-cell table:number-columns-repeated="40"><text:p>x</text:p></table:table-cell></table:table-row></table:table>"#;
    let nested = format!(
        "<table:table><table:table-row><table:table-cell>{}</table:table-cell>",
        inner.repeat(400)
    );
    assert!(words("odt", &[("content.xml", &nested)]).is_ok_and(|it| it.len() < 1 << 20));
    assert!(begun.elapsed().as_secs() < 30, "{:?}", begun.elapsed());
}

#[test]
fn a_document_that_nobody_wants_any_longer_is_left() {
    let cancel = Cancel::new();
    let text = "<w:p><w:t>word</w:t></w:p>".repeat(1000);
    let read = |path: &Path, _: usize| {
        // Another file is chosen while this one is read.
        if path.ends_with("document.xml") {
            cancel.cancel();
            return Ok(text.clone().into_bytes());
        }
        Err("no".to_owned())
    };
    let words = read_words(&read, "docx", &cancel).unwrap().text;
    assert!(words.matches("word").count() < 100);
}

#[test]
fn a_cell_that_ends_in_dots_takes_more() {
    let table = "<w:tbl><w:tr><w:tc><w:p><w:t>To be continued…</w:t></w:p><w:p><w:t>Here</w:t></w:p></w:tc><w:tc><w:p><w:t>b</w:t></w:p></w:tc></w:tr></w:tbl>";
    assert_eq!(
        docx(table),
        "| To be continued… Here | b |\n| --- | --- |\n\n"
    );
}

#[test]
fn a_paragraph_is_what_it_is_now() {
    let was = r#"<w:p><w:pPr><w:pPrChange><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:pPrChange></w:pPr><w:t>555</w:t><w:noBreakHyphen/><w:t>1234</w:t></w:p>"#;
    assert_eq!(docx(was), "555-1234\n\n");
    let boxed = r#"<w:p><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:txbxContent><w:p><w:t>box</w:t></w:p></w:txbxContent><w:t>Head</w:t></w:p>"#;
    assert_eq!(docx(boxed), "box\n\n# Head\n\n");
    let style =
        r#"<w:style w:styleId="Plain"><w:name w:val="plain"/><w:numId w:val="0"/></w:style>"#;
    let text = r#"<w:p><w:pPr><w:pStyle w:val="Plain"/></w:pPr><w:t>Words</w:t></w:p>"#;
    let parts = [("word/document.xml", text), ("word/styles.xml", style)];
    assert_eq!(words("docx", &parts).as_deref(), Ok("Words\n\n"));
}

#[test]
fn a_table_in_a_cell_does_not_change_the_one_around_it() {
    let cell = |text: &str| format!("<table:table-cell><text:p>{text}</text:p></table:table-cell>");
    let inner = r#"<table:table><table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="2"><text:p>y</text:p></table:table-cell></table:table-row></table:table>"#;
    let table = format!(
        "<table:table><table:table-row><table:table-cell>{inner}</table:table-cell>{}</table:table-row></table:table>",
        cell("z")
    );
    let words = words("odt", &[("content.xml", &table)]);
    let wanted = "| y y y y | z |\n| --- | --- |\n\n";
    assert_eq!(words.as_deref(), Ok(wanted));
}

#[test]
fn what_takes_too_long_ends_and_says_so() {
    let text = "<w:p><w:t>word</w:t></w:p>".repeat(1000);
    let sheet = "<row>".to_owned() + &"<c><v>1</v></c>".repeat(1000);
    // Compared as paths, for Windows puts a sign of its own between the folders.
    let read = |path: &Path, _: usize| {
        let is = |name: &str| path == Path::new(name);
        if is("word/document.xml") {
            // A slow drive takes nothing from the time.
            thread::sleep(Duration::from_millis(50));
            Ok(text.clone().into_bytes())
        } else if is("xl/workbook.xml") {
            Ok(br#"<sheet name="a" r:id="a"/>"#.to_vec())
        } else if is("xl/_rels/workbook.xml.rels") {
            Ok(br#"<Relationship Id="a" Target="a.xml"/>"#.to_vec())
        } else if is("xl/a.xml") {
            Ok(sheet.clone().into_bytes())
        } else {
            Err("no".to_owned())
        }
    };
    let within = |extension, patience| {
        read_within(&read, extension, &Cancel::new(), patience)
            .unwrap()
            .text
    };
    let rest = "*The rest of the document is not shown here.*\n";
    let words = within("docx", Duration::ZERO);
    assert!(words.starts_with("word\n\n") && words.ends_with(rest));
    assert!(words.matches("word").count() < 100);
    let words = within("xlsx", Duration::ZERO);
    assert!(words.contains("| 1 |") && words.ends_with(rest), "{words}");
    let words = within("docx", PATIENCE);
    assert_eq!(words.matches("word").count(), 1000);
}
