use super::*;
use crate::encoding::Encoding;
use crate::follow::{Follower, Log};
use crate::testing::{Folder, wait_for};
use crate::tree::Format;

fn preview(folder: &Folder, name: &str, bytes: impl AsRef<[u8]>) -> Preview {
    read(&folder.file(name, bytes), Wake::none()).unwrap()
}

fn text(preview: &Preview) -> &Text {
    match &preview.body {
        Body::Text(text) => text,
        Body::Large(_) => panic!("read whole"),
    }
}

fn large(preview: &Preview) -> &LargeFile {
    match &preview.body {
        Body::Text(_) => panic!("read in parts"),
        Body::Large(file) => file,
    }
}

#[test]
fn names_tell_the_kind() {
    let cases = [
        ("README.MD", Kind::Markdown),
        ("a.webmanifest", Kind::Data(Format::Json)),
        ("a.ndjson", Kind::Data(Format::JsonLines)),
        ("Cargo.lock", Kind::Data(Format::Toml)),
        ("a.yml", Kind::Data(Format::Yaml)),
        ("a.tab", Kind::Table),
        (".env.toml", Kind::Environment),
        ("sys.log", Kind::Log),
        ("a.patch", Kind::Diff),
        ("main.rs", Kind::Plain),
        ("log", Kind::Plain),
    ];
    for (name, kind) in cases {
        assert_eq!(Kind::of(name), kind, "{name}");
    }
}

#[test]
fn small_files_are_read_whole() {
    let folder = Folder::new("preview");
    let script = preview(&folder, "run", "#!/bin/sh\r\nls\r\n");
    assert_eq!(text(&script).lines.text(), "#!/bin/sh\nls\n");
    assert_eq!(
        (script.language, script.note.as_deref()),
        (Some("shellscript"), None)
    );
    assert!(script.shape.is_none());
    let empty = preview(&folder, "empty", "");
    assert!(text(&empty).lines.is_empty() && !text(&empty).is_end);
    let wide = preview(&folder, "a.json", b"\xff\xfe[\0\x31\0]\0");
    assert_eq!(text(&wide).written.encoding, Encoding::Utf16Little);
    assert!(matches!(wide.shape, Some(Shape::Tree(_))));
    let broken = preview(&folder, "a.toml", "a = 1\nb =\n");
    let note = broken.note.unwrap();
    assert!(
        note.starts_with("Can’t read this as TOML: ") && note.contains("line 2"),
        "{note}"
    );
    assert!(broken.shape.is_none());
    let table = preview(&folder, "a.csv", "a;b\n1;2\n");
    assert!(matches!(table.shape, Some(Shape::Table(table)) if table.columns() == 2));
    folder.file("p.png", "");
    let page = preview(&folder, "a.md", "![p](p.png)");
    assert!(matches!(page.shape, Some(Shape::Markdown(page)) if page.pictures.len() == 1));
    let diff = preview(&folder, "a.diff", "@@ -1 +1 @@\n-a\n+b\n");
    assert!(matches!(diff.shape, Some(Shape::Diff(diff)) if diff.counts() == (1, 1)));
    let binary = preview(&folder, "a.json", b"\x7fELF\0\0\0\0\0");
    assert_eq!(large(&binary).view(), View::Bytes);
    assert!(read(folder.path(), Wake::none()).is_none());
}

#[test]
fn large_files_are_not() {
    let folder = Folder::new("preview-large");
    let over = |line: &str, limit: u64| line.repeat(limit as usize / line.len() + 1);
    let code = preview(&folder, "a.rs", over("let a = 1;\n", LARGEST_TEXT));
    assert_eq!(large(&code).view(), View::Lines(Encoding::Utf8));
    assert_eq!((code.language, code.note), (Some("rust"), None));
    let data = preview(
        &folder,
        "a.json",
        format!("[{}1]", over("1, ", LARGEST_TEXT)),
    );
    assert!(matches!(data.shape, Some(Shape::Tree(_))) && !text(&data).is_end);
    let data = preview(&folder, "a.json", over("[1]\n", LARGEST_DATA));
    assert_eq!(data.note.as_deref(), Some("Over 8 MB: shown as JSON text"));
    assert!(data.shape.is_none() && large(&data).size() > LARGEST_DATA);
    let table = preview(
        &folder,
        "a.csv",
        over("a longer cell than most,2\n", LARGEST_DATA),
    );
    let Some(Shape::Table(table)) = table.shape else {
        panic!("a table")
    };
    assert_eq!(table.note().as_deref(), Some("First 100,000 rows"));
    let lines = preview(
        &folder,
        "a.jsonl",
        over("{\"a\": [1, 2, 3]}\n", LARGEST_DATA),
    );
    assert!(matches!(lines.shape, Some(Shape::Tree(_))) && lines.note.is_some());
}

/// Nothing shows the secrets of a file, however odd that is.
#[test]
fn secrets_are_hidden_or_not_shown_at_all() {
    let folder = Folder::new("preview-secrets");
    let file = preview(&folder, ".env", "KEY=secret\n".repeat(200_000));
    let Some(Shape::Environment(shape)) = &file.shape else {
        panic!("hidden")
    };
    let last = shape.row(&text(&file).lines, 199_999);
    assert!(last.starts_with("KEY=") && !last.contains("secret"));
    let long = "KEY=secret\n".repeat(LARGEST_DATA as usize / 11 + 1);
    assert!(read(&folder.file(".env", long), Wake::none()).is_none());
    assert!(read(&folder.file(".env", b"KEY=secret\0\0"), Wake::none()).is_none());
}

/// Following begins right where the preview was read to.
#[test]
fn a_log_is_read_from_its_end_and_goes_on() {
    let folder = Folder::new("preview-log");
    let line = "2024-01-01 a line of a log\n";
    let preview = preview(
        &folder,
        "a.log",
        line.repeat(LARGEST_TEXT as usize / line.len() + 9),
    );
    let text = text(&preview);
    assert!(text.is_end && text.lines.iter().all(|shown| shown == line.trim_end()));
    let count = text.lines.len();
    assert_eq!(count, (LARGEST_TEXT as usize - 1) / line.len());
    let path = folder.path().join("a.log");
    let encoding = text.written.encoding;
    let follower = Follower::start(&path, encoding, Some(text.known), Wake::none()).unwrap();
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .and_then(|mut file| std::io::Write::write_all(&mut file, b"more\n"))
        .unwrap();
    let mut log = Log::new(text.lines.clone(), encoding);
    log.add(&wait_for("news", || follower.take()));
    assert_eq!(
        (log.lines().len(), log.lines().line(count)),
        (count + 1, "more")
    );
}
