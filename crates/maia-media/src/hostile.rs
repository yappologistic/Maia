//! What must hold for every file, whoever made it. A panic on any thread ends the whole window, so
//! nothing in a file may lead to one.

use std::path::Path;

use maia_base::work::Cancel;
use maia_testkit::{Dice, cases};

use crate::books::office::read_words;
use crate::books::read_book;
use crate::picture::{Picture, decode, draw, size};
use crate::testing::{Folder, sample};
use crate::{exif, font};

const DRAWING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="40" height="30mm" viewBox="0 0 40 30">
<defs><linearGradient id="g" x1="0" x2="1"><stop offset="0" stop-color="red"/><stop offset="50%" stop-color="#0f08"/></linearGradient>
<g id="u"><circle cx="5" cy="5" r="4"/></g><clipPath id="c"><rect width="9" height="9" rx="2"/></clipPath>
<mask id="m"><use href="#u"/></mask><filter id="f"><feGaussianBlur stdDeviation="2"/></filter></defs>
<style>.a{fill:url(#g);stroke:currentColor;stroke-dasharray:3 1}</style>
<path class="a" d="M1 1h10v-3.5e1C1,2 3,4 5,6S7 8 9 10q1 2 3 4t5 6a5 5 30 1 0 9 9zm1-1L3 4"/>
<use xlink:href="#u" x="10" transform="rotate(30 5 5) scale(2,-1) matrix(1 0 0 1 2 3)" clip-path="url(#c)" mask="url(#m)"/>
<text x="3" y="20" font-size="6" filter="url(#f)">h&#xe9;<tspan dx="1">y</tspan></text><polygon points="1,2 3,4 5 6"/></svg>"##;

const WORD: &str = r#"<w:document><w:body><w:p><w:pPr><w:pStyle w:val="h"/><w:outlineLvl w:val="1"/></w:pPr><w:r><w:t xml:space="preserve"> a &amp; é</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>x|y</w:t></w:r></w:p></w:tc><w:tc><w:tbl><w:tr><w:tc><w:t>in</w:t></w:tc></w:tr></w:tbl></w:tc></w:tr></w:tbl></w:body></w:document>"#;
const STYLES: &str = r#"<w:styles><w:style w:styleId="h"><w:name w:val="heading 1"/><w:pPr><w:numPr/></w:pPr></w:style></w:styles>"#;
const BOOK: &str = r#"<workbook><workbookPr date1904="1"/><sheets><sheet name="One" sheetId="1" r:id="a"/></sheets></workbook>"#;
const RELATIONS: &str = r#"<Relationships><Relationship Id="a" Target="/xl/worksheets/a.xml"/><Relationship Id="b" Target="slides/b.xml"/></Relationships>"#;
const LOOKS: &str = r##"<styleSheet><numFmts><numFmt numFmtId="170" formatCode="dd\.mm\.yyyy h:mm:ss;@"/><numFmt numFmtId="171" formatCode="#,##0.00%"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="170"/><xf numFmtId="171"/></cellXfs></styleSheet>"##;
const SHARED: &str = "<sst><si><t>Tea</t></si><si><r><t>é</t></r></si></sst>";
const SHEET: &str = r#"<worksheet><sheetData><row r="2"><c r="B2" t="s"><v>0</v></c><c r="XFD2" s="1"><v>46386.75</v></c></row><row r="9"><c s="2"><v>-0.255</v></c><c t="b"><v>1</v></c><c s="1"><v>1e300</v></c></row></sheetData></worksheet>"#;
const DECK: &str =
    r#"<p:presentation><p:sldIdLst><p:sldId id="1" r:id="b"/></p:sldIdLst></p:presentation>"#;
const SLIDE: &str = r#"<p:sld><p:sp><p:nvPr><p:ph type="title"/></p:nvPr><a:p><a:r><a:t>One</a:t></a:r></a:p></p:sp><a:tbl><a:tr><a:tc><a:t>x</a:t></a:tc></a:tr></a:tbl></p:sld>"#;
const OPEN: &str = r#"<office:document-content><office:body><office:text><text:h text:outline-level="2">H</text:h><text:list><text:list-item><text:p>a<text:s text:c="3"/><text:tab/>b</text:p></text:list-item></text:list><table:table table:name="T"><table:table-row table:number-rows-repeated="3"><table:table-cell table:number-columns-repeated="2"><text:p>c</text:p></table:table-cell></table:table-row></table:table></office:text></office:body></office:document-content>"#;

const PARTS: [(&str, &str); 14] = [
    ("word/document.xml", WORD),
    ("word/styles.xml", STYLES),
    ("xl/workbook.xml", BOOK),
    ("xl/_rels/workbook.xml.rels", RELATIONS),
    ("xl/styles.xml", LOOKS),
    ("xl/sharedStrings.xml", SHARED),
    ("xl/worksheets/a.xml", SHEET),
    ("ppt/presentation.xml", DECK),
    ("ppt/_rels/presentation.xml.rels", RELATIONS),
    ("ppt/slides/b.xml", SLIDE),
    ("content.xml", OPEN),
    (
        "META-INF/container.xml",
        r#"<container><rootfiles><rootfile full-path="b/x.opf"/></rootfiles></container>"#,
    ),
    (
        "b/x.opf",
        r#"<package><metadata><dc:title>T &amp; é</dc:title><dc:creator>C</dc:creator><meta name="cover" content="p"/></metadata><manifest><item id="c" href="c%201.xhtml" media-type="application/xhtml+xml"/><item id="p" href="p.png" properties="cover-image"/></manifest><spine><itemref idref="c"/></spine></package>"#,
    ),
    (
        "b/c 1.xhtml",
        "<html><body><h1>One</h1><p>a <b>b</b> *c*</p><ul><li>x</li></ul><blockquote><pre>q\n r</pre></blockquote></body></html>",
    ),
];

/// What a decoder gave has as many pixels as it says.
fn is_sound(picture: Option<Picture>, most: u32) {
    if let Some(picture) = picture {
        let [width, height] = picture.pixels.size();
        assert!(width > 0 && height > 0 && width.max(height) <= most.max(1));
    }
}

#[test]
fn no_document_or_book_brings_the_reader_down() {
    cases(400, |dice| {
        let broken = dice.below(PARTS.len());
        let part = dice.damaged(PARTS[broken].1.as_bytes());
        let read = |wanted: &Path, most: usize| {
            let found = PARTS.iter().position(|(name, _)| Path::new(name) == wanted);
            let at = found.ok_or("No such file")?;
            let bytes = if at == broken {
                part.clone()
            } else {
                PARTS[at].1.as_bytes().to_vec()
            };
            if bytes.len() > most {
                return Err("Too large".to_owned());
            }
            Ok(bytes)
        };
        for extension in ["docx", "xlsx", "pptx", "odt"] {
            _ = read_words(&read, extension, &Cancel::new());
        }
        _ = read_book(&read, 40, &Cancel::new());
    });
}

#[test]
fn no_drawing_brings_the_window_down() {
    cases(300, |dice| {
        let bytes = dice.damaged(DRAWING.as_bytes());
        is_sound(draw(&bytes, 48, [1, 2, 3]), 48);
    });
    assert!(draw(DRAWING.as_bytes(), 48, [0; 3]).is_some());
}

/// A drawing that uses itself, or things in things without an end.
#[test]
fn a_drawing_without_an_end_is_left() {
    let head = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">"#;
    let deep = |open: &str, times: usize| format!("{head}{}", open.repeat(times));
    let twice = (1..40).map(|at| {
        let last = at - 1;
        format!("<g id=\"a{at}\"><use href=\"#a{last}\"/><use href=\"#a{last}\"/></g>")
    });
    let twice = twice.collect::<Vec<_>>().concat();
    let drawings = [
        format!("{head}<g id=\"a\"><use href=\"#a\"/></g></svg>"),
        format!("{head}<g id=\"a\"><use href=\"#b\"/></g><g id=\"b\"><use href=\"#a\"/></g></svg>"),
        format!("{head}<g id=\"a0\"><path d=\"M0 0h1\"/></g>{twice}</svg>"),
        format!(
            "{head}<pattern id=\"p\" width=\"1\" height=\"1\"><rect width=\"1\" height=\"1\" fill=\"url(#p)\"/></pattern><rect width=\"9\" height=\"9\" fill=\"url(#p)\"/></svg>"
        ),
        format!(
            "{head}<mask id=\"m\"><rect width=\"9\" height=\"9\" mask=\"url(#m)\"/></mask><rect width=\"9\" height=\"9\" mask=\"url(#m)\"/></svg>"
        ),
        format!(
            "{head}<clipPath id=\"m\" clip-path=\"url(#m)\"><rect width=\"9\" height=\"9\" clip-path=\"url(#m)\"/></clipPath><rect width=\"9\" height=\"9\" clip-path=\"url(#m)\"/></svg>"
        ),
        format!(
            "{head}<linearGradient id=\"g\" href=\"#h\"/><linearGradient id=\"h\" href=\"#g\"/><rect width=\"9\" height=\"9\" fill=\"url(#g)\"/></svg>"
        ),
        format!(
            "{head}<rect width=\"9\" height=\"9\" stroke=\"red\" stroke-dasharray=\"1e-9\"/></svg>"
        ),
        format!(
            "{head}<rect width=\"1e30\" height=\"1e30\" stroke=\"red\" stroke-width=\"1e30\" stroke-dasharray=\"1\"/></svg>"
        ),
        deep("<g>", 50_000),
        deep("<g><svg>", 20_000),
        deep("<text><tspan>", 20_000),
        format!("{head}<style>{}", "a{".repeat(50_000)),
        format!("{head}<path d=\"{}\"/></svg>", "M0 0L9 9".repeat(50_000)),
        format!(
            "{head}<g transform=\"{}\"/></svg>",
            "scale(2)".repeat(50_000)
        ),
    ];
    for drawing in drawings {
        // On a thread as Maia has them, whose stack is small.
        let (done, waits) = std::sync::mpsc::channel();
        let what: String = drawing.chars().skip(head.len()).take(60).collect();
        maia_base::work::start("drawing", move || {
            is_sound(draw(drawing.as_bytes(), 32, [0; 3]), 32);
            _ = done.send(());
        })
        .unwrap();
        waits
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap_or_else(|why| panic!("{what}: {why}"));
    }
}

/// A picture of the plain kinds, which are read here.
fn plain_picture(dice: &mut Dice) -> Vec<u8> {
    let bmp = |depth: u16, squeezed: u32| {
        let mut file = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x05\0\0\0\x04\0\0\0\x01\0".to_vec();
        file.extend(depth.to_le_bytes());
        file.extend(squeezed.to_le_bytes());
        file.resize(54 + 240, 0x31);
        file
    };
    match dice.below(6) {
        0 => b"P3 2 2 255 1 2 3 4 5 6 7 8 9 0 1 2".to_vec(),
        1 => b"P6\n# note\n3 2\n255\nabcdefghijklmnopqr".to_vec(),
        2 => b"P7\nWIDTH 2\nHEIGHT 2\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n0123456789abcdef".to_vec(),
        3 => b"P4 9 2\n\x01\x02\x03\x04".to_vec(),
        4 => {
            let inside = bmp(32, 0);
            let mut file = b"\0\0\x01\0\x01\0\x05\x02\0\0\x01\0\x20\0".to_vec();
            file.extend((inside.len() as u32 - 14).to_le_bytes());
            file.extend(22_u32.to_le_bytes());
            file.extend(&inside[14..]);
            file
        }
        _ => {
            let depth = *dice.one_of(&[1, 4, 8, 16, 24, 32]);
            bmp(depth, dice.below(5) as u32)
        }
    }
}

#[test]
fn no_picture_brings_the_window_down() {
    let names = [
        "camera.jpg",
        "progressive.jpg",
        "passes.png",
        "moving.gif",
        "moving.png",
        "moving.webp",
        "photo.webp",
    ];
    let samples = names.map(sample);
    cases(300, |dice| {
        let mut bytes = if dice.once_in(2) {
            plain_picture(dice)
        } else {
            dice.one_of(&samples).clone()
        };
        // What matters is at the start.
        let head = bytes.len().min(400);
        let tail = bytes.split_off(head);
        let mut bytes = dice.damaged(&bytes);
        bytes.extend(tail);
        if let Some(block) = exif::block(&bytes) {
            _ = (exif::parse(block), exif::thumbnail(block));
        }
        // What a changed header asks for is refused or small.
        if size(&bytes).is_some_and(|[w, h]| u64::from(w) * u64::from(h) < 1_000_000) {
            is_sound(decode(&bytes, 40), 40);
        }
    });
}

#[test]
fn no_font_brings_the_window_down() {
    let folder = Folder::new();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
    let whole = std::fs::read(assets.join("JetBrainsMono-Regular.ttf")).unwrap();
    cases(25, |dice| {
        let mut bytes = whole.clone();
        // The directory, or the start of one of the tables it names.
        for _ in 0..=dice.below(12) {
            let count = usize::from(bytes[5]).max(1);
            let entry = 12 + dice.below(count) * 16;
            let start = bytes[entry + 8..entry + 12].try_into().unwrap();
            let start = u32::from_be_bytes(start) as usize;
            let at = match dice.below(4) {
                0 => entry + dice.below(16),
                1 => dice.below(bytes.len()),
                _ => start + dice.below(120),
            };
            if let Some(byte) = bytes.get_mut(at.max(6)) {
                *byte = *dice.one_of(&[0, 0xff, 0x7f, 0x80, 1, 77]);
            }
        }
        if dice.once_in(5) {
            bytes.truncate(dice.below(whole.len()));
        }
        let path = folder.file("a.ttf", &bytes);
        _ = font::read(&path, 1.0, None);
        _ = font::tile(&path, 48);
    });
}
