//! Files nobody wrote on purpose: whatever is in one, and whatever it is called, the window stays.
//! A panic or a full stack ends the program with everything that runs in it.

use maia_config::Command;

use super::*;

/// Deeper than any stack goes when each level calls the next.
const DEEP: usize = 60_000;
/// Nearly as deep as an XML file may be to be read at all.
const DEEPEST_XML: usize = 1_000;

/// What is in odd files, by names that make Maia read them as what they are not.
fn odd() -> Vec<(String, Vec<u8>)> {
    let nested = |deep: usize, open: &str, close: &str| {
        let text = [open.repeat(deep), "x".into(), close.repeat(deep)].concat();
        text.into_bytes()
    };
    let deep = |open: &str, close: &str| nested(DEEP, open, close);
    let texts: [(&str, Vec<u8>); 14] = [
        ("nothing", Vec::new()),
        ("returns", b"\r".repeat(3_000)),
        ("nul", b"a\0b\0\0c\n".repeat(400)),
        ("broken", (0..=255_u8).cycle().take(9_000).collect()),
        ("cut", b"\xef\xbb\xbfwords \xf0\x9f\x91".to_vec()),
        (
            "long",
            "word\u{301} \u{1f468}\u{200d}\u{1f469}"
                .repeat(40_000)
                .into(),
        ),
        ("marks", "\u{301}".repeat(20_000).into()),
        (
            "turned",
            "\u{202e}abc\u{2067}\u{5d0}\t".repeat(2_000).into(),
        ),
        ("lists", deep("[", "]")),
        ("quotes", deep("> ", "")),
        ("stars", deep("*a **b ", "")),
        ("parts", deep("<div>", "</div>")),
        ("calls", deep("f(", ")")),
        (
            "steps",
            (0..2_000)
                .map(|n| " ".repeat(n) + "- a\n")
                .collect::<String>()
                .into(),
        ),
    ];
    let kinds = ["md", "rs", "json", "html", "csv", "svg", "txt"];
    let written = texts.iter().flat_map(|(name, text)| {
        let of = move |kind| (format!("{name}.{kind}"), text.clone());
        kinds.into_iter().map(of)
    });
    let drawn = |name: &str, open: &str, close: &str| {
        let start = b"<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'>";
        let text = [start, &*nested(DEEPEST_XML, open, close), b"</svg>"].concat();
        (format!("{name}.svg"), text)
    };
    let begins = |kind: &str, start: &[u8]| (format!("begins.{kind}"), start.repeat(3));
    written
        .chain([
            drawn("groups", "<g>", "</g>"),
            drawn("turns", "<g transform='rotate(1)' opacity='.9'>", "</g>"),
            drawn("widths", "<rect width='1e38' height='-1e38'/>", ""),
            begins(
                "png",
                b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\xff\xff\xff\xff\xff\xff\xff\xff\x08\x06",
            ),
            begins("gif", b"GIF89a\0\0\0\0\xf7\0\0"),
            begins("jpg", b"\xff\xd8\xff\xe0\0\x10JFIF"),
            begins("pdf", b"%PDF-1.7\n1 0 obj\n"),
            begins("zip", b"PK\x03\x04\x14\0"),
            begins("mp3", b"ID3\x04\0\0\x7f\x7f\x7f\x7f"),
            begins("ttf", b"\0\x01\0\0\xff\xff"),
        ])
        .collect()
}

#[test]
fn whatever_is_in_a_file_the_window_shows_something_and_stays() {
    let mut stage = Stage::prepared((900.0, 600.0), &[], |around| {
        for (name, bytes) in odd() {
            std::fs::write(around.join("home").join(name), bytes).unwrap();
        }
    });
    stage.run(Command::ToggleInspector);
    for (name, _) in odd() {
        stage.app().tab_mut().choice.clear();
        stage.select(&[&name]);
        stage.rest();
        stage.sees(&name);
        stage.window.wheel(800.0, 300.0, 100_000.0);
        stage.window.frame(FRAME);
        stage.window.set_viewport((300.0, 200.0), 1.0);
        stage.window.frame(FRAME);
        stage.window.set_viewport((900.0, 600.0), 1.0);
        stage.rest();
    }
}
