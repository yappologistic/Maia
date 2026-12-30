//! Real programs on real terminals, and what the pane does with them.

#[cfg(unix)]
mod shells;
#[cfg(windows)]
mod windows;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_testkit::TempFolder;

use super::*;

fn file(folder: &TempFolder, name: &str, text: &str) -> PathBuf {
    let path = folder.path().join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

fn subfolder(folder: &TempFolder, name: &str) -> PathBuf {
    let path = folder.path().join(name);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn wait_for(what: &str, done: impl FnMut() -> bool) {
    assert!(comes(done), "waited too long for {what}");
}

/// Whether it is done after a while.
fn comes(mut done: impl FnMut() -> bool) -> bool {
    let begun = Instant::now();
    while !done() {
        if begun.elapsed() > Duration::from_secs(10) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

const SIZE: Size = Size {
    columns: 60,
    rows: 10,
};

/// The rows of a screen that have text.
fn text(pty: &Pty) -> String {
    pty.screen(|screen| {
        let view = screen.view();
        let from = Place {
            row: view.first,
            column: 0,
        };
        let to = Place {
            row: view.first + view.lines.len() as u64 - 1,
            column: 5000,
        };
        screen.text(Span { from, to }).trim_end().to_owned()
    })
}

/// All that says whether a shell waits, for when it does not do as it should.
fn state(pty: &Pty) -> String {
    let known = pty.screen(|screen| {
        let cursor = screen.view().cursor;
        format!(
            "is asked: {}, prompts: {:?}, folder: {:?}, cursor: {cursor:?}, before it: {:?}",
            screen.is_asked_by_ours(),
            screen.marked(),
            screen.folder(),
            screen.before_cursor(),
        )
    });
    format!(
        "is idle: {}, {known}\n{}\nit printed: {}",
        pty.is_idle(),
        text(pty),
        pty.heard()
    )
}

fn panel(folder: &Path) -> Panel<'_> {
    Panel {
        shows: folder,
        folder: Some(folder),
    }
}

fn enter(shells: &mut Shells, command: &str) {
    let shell = shells.shown().unwrap();
    shell.text(command, false);
    shell.key(Key::Enter, Modifiers::default());
}

/// Pasted text is marked as such when the program asks, and cannot end the mark itself.
#[test]
fn a_paste_cannot_type() {
    assert_eq!(paste_bytes("a\r\nb\nc", false), b"a\rb\rc");
    assert_eq!(paste_bytes("a\nb", true), b"\x1b[200~a\rb\x1b[201~");
    for text in ["x\x1b[201~rm", "x\x1b[20\x1b[201~1~rm", "x\u{9b}201~rm"] {
        let sent = String::from_utf8(paste_bytes(text, true)).unwrap();
        assert_eq!(sent.matches('\x1b').count(), 2, "{sent:?}");
        assert!(!sent.contains('\u{9b}'));
    }
    // Ctrl+C ends the paste for the shell, and the rest would run.
    for bracketed in [true, false] {
        let sent = paste_bytes("a\x03\x04\x1a\x7f\u{85}\tb\n", bracketed);
        let sent = String::from_utf8(sent).unwrap();
        assert!(sent.contains("a\tb\r"), "{sent:?}");
    }
}

#[test]
fn keys_are_sent_as_xterm_does() {
    let none = Modifiers::default();
    let (shift, ctrl, alt) = (
        Modifiers {
            shift: true,
            ..none
        },
        Modifiers { ctrl: true, ..none },
        Modifiers { alt: true, ..none },
    );
    let sent = |key, held| String::from_utf8(key_bytes(key, held, false)).unwrap();
    assert_eq!(sent(Key::Up, none), "\x1b[A");
    assert_eq!(key_bytes(Key::Up, none, true), b"\x1bOA");
    assert_eq!(key_bytes(Key::Up, ctrl, true), b"\x1b[1;5A");
    assert_eq!(
        sent(
            Key::Left,
            Modifiers {
                shift: true,
                ctrl: true,
                alt: true
            }
        ),
        "\x1b[1;8D"
    );
    let functions: Vec<_> = (1..=12)
        .map(|number| sent(Key::Function(number), none).replace('\x1b', ""))
        .collect();
    assert_eq!(
        functions,
        [
            "OP", "OQ", "OR", "OS", "[15~", "[17~", "[18~", "[19~", "[20~", "[21~", "[23~", "[24~"
        ]
    );
    assert_eq!(
        [sent(Key::Function(13), none), sent(Key::Function(5), shift)],
        ["", "\x1b[15;2~"]
    );
    assert_eq!(
        [
            sent(Key::Delete, none),
            sent(Key::PageUp, ctrl),
            sent(Key::Tab, shift)
        ],
        ["\x1b[3~", "\x1b[5;5~", "\x1b[Z"]
    );
    assert_eq!(
        [
            sent(Key::Backspace, none),
            sent(Key::Backspace, ctrl),
            sent(Key::Enter, alt)
        ],
        ["\x7f", "\x08", "\x1b\r"]
    );
    let controls: Vec<_> = "aZ 2[3\\4]56/7-8"
        .chars()
        .flat_map(|key| key_bytes(Key::Character(key), ctrl, false))
        .collect();
    assert_eq!(
        controls,
        [1, 26, 0, 0, 27, 27, 28, 28, 29, 29, 30, 31, 31, 31, 127]
    );
    assert_eq!(
        [
            sent(Key::Character('a'), none),
            sent(Key::Character('é'), ctrl)
        ],
        ["", ""],
        "text is sent by itself"
    );
    assert_eq!(text_bytes("é", true), "\x1bé".as_bytes());
}

#[test]
fn colours_come_from_the_theme() {
    let mut first = [[0; 3]; 16];
    first
        .iter_mut()
        .enumerate()
        .for_each(|(index, colour)| *colour = [index as u8; 3]);
    let palette = Palette {
        ink: [200; 3],
        paper: [20; 3],
        first,
    };
    let paint = |ink, paper, looks| {
        let paint = palette.paint(Style { ink, paper, looks });
        (paint.ink, paint.paper)
    };
    let (default, indexed) = (Colour::Default, Colour::Palette);
    assert_eq!(paint(default, default, Looks::PLAIN), ([200; 3], None));
    assert_eq!(
        paint(indexed(1), indexed(12), Looks::PLAIN),
        ([1; 3], Some([12; 3]))
    );
    assert_eq!(
        paint(indexed(1), default, Looks::BOLD).0,
        [9; 3],
        "bold is bright"
    );
    assert_eq!(
        paint(indexed(16), indexed(231), Looks::PLAIN),
        ([0; 3], Some([255; 3]))
    );
    assert_eq!(paint(indexed(110), default, Looks::BOLD).0, [135, 175, 215]);
    assert_eq!(
        [
            paint(indexed(232), default, Looks::PLAIN).0,
            paint(indexed(255), default, Looks::PLAIN).0
        ],
        [[8; 3], [238; 3]]
    );
    assert_eq!(
        paint(default, default, Looks::INVERSE),
        ([20; 3], Some([200; 3]))
    );
    assert_eq!(
        paint(Colour::Rgb(100, 0, 0), Colour::Rgb(0, 0, 50), Looks::DIM).0,
        [60, 0, 20]
    );
    assert_eq!(
        paint(default, indexed(3), Looks::HIDDEN),
        ([3; 3], Some([3; 3]))
    );
}

/// Addresses and paths in a line, as compilers, grep and people write them.
#[test]
fn links_in_text() {
    let find = |line: &str, word: &str| {
        link_at(line, line.find(word).unwrap())
            .map(|(range, target)| (line.get(range).unwrap().to_owned(), target))
    };
    let address = |text: &str| Some((text.to_owned(), Target::Address(text.to_owned())));
    let path = |text: &str, path: &str, line, column| {
        Some((
            text.to_owned(),
            Target::Path {
                path: path.into(),
                line,
                column,
            },
        ))
    };
    assert_eq!(
        find("see https://example.com/a_(b). done", "example"),
        address("https://example.com/a_(b)")
    );
    assert_eq!(
        find("(https://x.org/a_(b)).", "x.org"),
        address("https://x.org/a_(b)")
    );
    assert_eq!(
        find("(at https://x.org/y),", "x.org"),
        address("https://x.org/y")
    );
    assert_eq!(
        find("<http://localhost:8080/>", "local"),
        address("http://localhost:8080/")
    );
    assert_eq!(
        find("http://a.b/,https://c.d/", "a.b"),
        address("http://a.b/,https://c.d/")
    );
    assert_eq!(find("https://", "s"), None, "a scheme alone");
    let compiler = "error: src/main.rs:12:5: oops";
    assert_eq!(
        find(compiler, "src"),
        path("src/main.rs:12:5", "src/main.rs", Some(12), Some(5))
    );
    assert_eq!(
        find("  --> src/vt.rs:42", "vt"),
        path("src/vt.rs:42", "src/vt.rs", Some(42), None)
    );
    assert_eq!(
        find("notes.txt:7:some match", "notes"),
        path("notes.txt:7", "notes.txt", Some(7), None)
    );
    assert_eq!(
        find("notes.txt:7:3:some match", "notes"),
        path("notes.txt:7:3", "notes.txt", Some(7), Some(3))
    );
    assert_eq!(
        find("notes.txt:7:some match", "some"),
        None,
        "the match is not part of the path"
    );
    assert_eq!(
        find("see host:8080x", "host"),
        path("host:8080x", "host:8080x", None, None)
    );
    assert_eq!(
        find("cc --out=build/app.o", "build"),
        path("build/app.o", "build/app.o", None, None)
    );
    assert_eq!(
        find("open ~/notés.md.", "~"),
        path("~/notés.md", "~/notés.md", None, None)
    );
    assert_eq!(
        find("'/tmp/a b'", "/tmp"),
        path("/tmp/a", "/tmp/a", None, None)
    );
    let local = std::env::temp_dir().join("a b");
    let uri = maia_base::uri::from_path(&local);
    assert_eq!(
        find(&uri, "file"),
        path(&uri, local.to_str().unwrap(), None, None)
    );
    assert_eq!(
        find(r"error in C:\src\main.rs:12:5: oops", "main"),
        path(r"C:\src\main.rs:12:5", r"C:\src\main.rs", Some(12), Some(5))
    );
    assert_eq!(
        [link_at("a  b", 1), link_at("...", 1), link_at("a", 9)],
        [None, None, None]
    );
    let brackets = "(".repeat(20_000) + &")".repeat(40_000);
    let begun = Instant::now();
    link_at(&brackets, 30_000);
    assert!(
        begun.elapsed() < Duration::from_millis(500),
        "one look is enough: {:?}",
        begun.elapsed()
    );
    let folder = TempFolder::new();
    let file = file(&folder, "sub/file.rs", "");
    let found = |path: &str, base: Option<&Path>| {
        resolve(Path::new(path), base, folder.path(), folder.path())
    };
    assert_eq!(
        found("sub/file.rs", Some(folder.path())),
        Some((file, false))
    );
    assert_eq!(
        found("./sub/../sub", Some(folder.path())),
        Some((folder.path().join("sub"), true))
    );
    assert_eq!(
        found("~/sub", None),
        Some((folder.path().join("sub"), true))
    );
    assert_eq!(
        [
            found("missing.rs", Some(folder.path())),
            found("sub/file.rs", None)
        ],
        [None, None]
    );
}
