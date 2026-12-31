//! States of previews, with files made up for them.

use std::fmt::Write;
use std::path::Path;

use maia_config::settings::InspectorLayout;
use rune::{Key, KeyEvent, Mods, Tx};

use super::{Scene, go};
use crate::app::App;
use crate::inspect::Pointer;
use crate::list::STOPS;
use crate::tab::Moment;

/// Lists with pictures, and every kind of preview.
pub(super) const ALL: &[Scene] = &[
    ("look-rows", |app| go(app, "Pictures")),
    ("look-filled", |app| {
        app.settings.thumb_fill = true;
        app.settings_changed();
        go(app, "Pictures");
        app.set_zoom(STOPS[3]);
    }),
    ("look-kinds", |app| {
        go(app, "Documents");
        app.set_zoom(STOPS[3]);
    }),
    ("look-films", |app| {
        go(app, "Videos");
        app.set_zoom(STOPS[4]);
    }),
    ("look-nothing", |app| {
        go(app, "Documents");
        app.panels.now_mut().inspector = true;
        app.settle();
    }),
    ("look-folder", |app| look_at(app, "", "Documents")),
    ("look-archive", |app| look_at(app, "Documents", "notes.zip")),
    ("look-picture", |app| {
        look_at(app, "Pictures", "IMG_0003.jpg");
    }),
    ("look-dark", |app| {
        app.desktop_is(true);
        look_at(app, "Pictures", "IMG_0005.jpg");
    }),
    ("look-below", |app| {
        app.settings.inspector_layout = InspectorLayout::Bottom;
        look_at(app, "Pictures", "IMG_0002.jpg");
    }),
    ("look-code", |app| at(app, "words.rs", CODE.as_bytes())),
    ("look-code-dark", |app| {
        app.desktop_is(true);
        at(app, "words.rs", CODE.as_bytes());
    }),
    ("look-wrapped", |app| {
        app.inspect.options.turn_wrap(false);
        at(app, "words.rs", CODE.as_bytes());
    }),
    ("look-find", |app| {
        at(app, "words.rs", CODE.as_bytes());
        let id = app.panels.active();
        app.inspect.typed_mut(id).find.text = "word".into();
        app.find_in_preview();
        app.settle();
    }),
    ("look-secrets", |app| {
        at(app, "server.env", SECRETS.as_bytes());
    }),
    ("look-changes", |app| {
        at(app, "lamp.diff", CHANGES.as_bytes());
    }),
    ("look-log", |app| at(app, "server.log", log(400).as_bytes())),
    ("look-large", |app| {
        at(app, "all.txt", log(40_000).as_bytes());
    }),
    ("look-page", |app| at(app, "lamp.md", PAGE.as_bytes())),
    ("look-page-dark", |app| {
        app.desktop_is(true);
        at(app, "lamp.md", PAGE.as_bytes());
    }),
    ("look-page-source", |app| {
        app.settings.source_views.markdown = true;
        at(app, "lamp.md", PAGE.as_bytes());
    }),
    ("look-words", |app| look_at(app, "Documents", "trip.docx")),
    ("look-words-dark", |app| {
        app.desktop_is(true);
        look_at(app, "Documents", "money.xlsx");
    }),
    ("look-tree", |app| at(app, "lamps.json", TREE.as_bytes())),
    ("look-tree-dark", |app| {
        app.desktop_is(true);
        at(app, "lamps.json", TREE.as_bytes());
        press(app, Key::Down);
        press(app, Key::Down);
        press(app, Key::Down);
    }),
    ("look-table", |app| {
        at(app, "lamps.csv", table(200).as_bytes());
    }),
    ("look-table-dark", |app| {
        app.desktop_is(true);
        at(app, "lamps.csv", table(200).as_bytes());
        press(app, Key::Down);
        press(app, Key::Down);
        press(app, Key::Right);
    }),
    ("look-bytes", |app| at(app, "lamp.bin", &bytes())),
    ("look-bytes-found", |app| {
        at(app, "lamp.bin", &bytes());
        let id = app.panels.active();
        app.inspect.typed_mut(id).find.text = "de ad".into();
        app.find_in_preview();
        app.settle();
    }),
    ("look-pages", |app| look_at(app, "Documents", "album.pdf")),
    ("look-font", |app| {
        let font = include_bytes!("../../../../assets/fonts/JetBrainsMono-Regular.ttf");
        at(app, "letters.ttf", font);
    }),
    ("look-font-dark", |app| {
        app.desktop_is(true);
        let font = include_bytes!("../../../../assets/fonts/JetBrainsMono-Regular.ttf");
        at(app, "letters.ttf", font);
    }),
    ("look-film", |app| look_at(app, "Videos", "clip.mp4")),
    ("look-edit", |app| {
        edit(app);
    }),
    ("look-edit-dark", |app| {
        app.desktop_is(true);
        type_into(app, "// Not in the file yet.\n");
    }),
    ("look-edit-replace", |app| {
        edit(app);
        let id = app.panels.active();
        app.inspect.typed_mut(id).find.text = "word".into();
        app.inspect.typed_mut(id).replace.text = "term".into();
        app.replace_in_edit(id);
    }),
    ("look-edit-leave", |app| {
        type_into(app, "// Not in the file yet.\n");
        app.stop_editing(app.panels.active());
    }),
    ("look-edit-newer", |app| {
        type_into(app, "// Not in the file yet.\n");
        let path = app.tab().path.join("words.rs");
        // The size tells it from the one that was opened, whatever the clock says.
        if std::fs::write(path, "fn main() {}\n").is_ok() {
            app.save_edit(app.panels.active());
            app.settle();
        }
    }),
    ("look-edit-quit", |app| {
        type_into(app, "// Not in the file yet.\n");
        app.may_quit();
    }),
    ("look-viewer", |app| view(app, "IMG_0004.jpg")),
    ("look-viewer-strip", |app| {
        view(app, "IMG_0006.jpg");
        app.point_in_viewer(Pointer::Row(560.0));
    }),
    ("look-viewer-zoomed", |app| {
        view(app, "IMG_0004.jpg");
        for _ in 0..6 {
            view_key(app, "+");
        }
    }),
    ("look-viewer-beside", |app| {
        view(app, "IMG_0004.jpg");
        view_key(app, "c");
        view_key(app, "t");
        app.over.dialog = None;
        press_viewer(app, Key::Right);
    }),
    ("look-viewer-over", |app| {
        view(app, "IMG_0004.jpg");
        view_key(app, "w");
        press_viewer(app, Key::Right);
    }),
    ("look-viewer-bad", |app| {
        alone(app, "broken.png", |path| {
            std::fs::write(path, b"no picture").is_ok()
        });
        app.panels.now_mut().inspector = false;
        app.view_pictures();
        view_settles(app);
    }),
    ("look-hand", |app| {
        go(app, "");
        app.set_zoom(STOPS[3]);
        app.show_hand("Pictures");
    }),
    ("look-readme", readme),
    ("look-readme-dark", |app| {
        app.desktop_is(true);
        readme(app);
    }),
    ("look-base", base),
    ("look-music", |app| look_at(app, "Music", "dawn.mp3")),
];

/// A folder with a document that says what it is about.
fn readme(app: &mut App) {
    alone(app, "readme.md", |path| {
        let folder = path.with_file_name("");
        let beside = ["Cargo.toml", "lamp.rs", "LICENSE", "switch.rs"];
        beside
            .iter()
            .all(|name| std::fs::write(folder.join(name), "lamp\n").is_ok())
            && std::fs::write(path, PAGE).is_ok()
    });
    app.panels.now_mut().inspector = false;
    app.settle();
}

/// Opens the viewer with a picture of the home folder.
fn view(app: &mut App, name: &str) {
    go(app, "Pictures");
    let path = app.tab().path.join(name);
    app.tab_mut().choose_path(&path);
    app.view_pictures();
    view_settles(app);
}

fn view_key(app: &mut App, key: &str) {
    press_viewer(app, Key::Text(key.into()));
}

fn press_viewer(app: &mut App, key: Key) {
    let mods = Mods::default();
    app.viewer_key(&KeyEvent { key, mods }, &mut Tx::default());
    view_settles(app);
}

/// Waits for the pictures, as the window would by drawing them.
fn view_settles(app: &mut App) {
    // Drawing asks for them, so that comes first.
    for _ in 0..2 {
        app.viewer([1180.0, 760.0]);
        app.settle();
    }
    app.stir_viewer();
}

/// Opens a program for changing it.
fn edit(app: &mut App) {
    at(app, "words.rs", CODE.as_bytes());
    app.edit_in_preview();
    app.settle();
}

/// The same, with `text` typed at its start.
fn type_into(app: &mut App, text: &str) {
    edit(app);
    if let Some(edit) = app.edited(app.panels.active()) {
        edit.insert_text_at(0, text);
    }
}

/// Shows the preview of a database, where there is a program that can make one.
fn base(app: &mut App) {
    let tool = app.engines.around.tools.tool("sqlite3");
    alone(app, "lamps.db", |path| {
        let made = tool.map(|tool| tool.arg(path).arg(BASE).run());
        made.is_ok_and(|ran| ran.is_ok())
    });
}

/// Shows the preview of the file `name` in a folder below the home folder.
fn look_at(app: &mut App, below: &str, name: &str) {
    go(app, below);
    let path = app.tab().path.join(name);
    app.tab_mut().choose_path(&path);
    app.panels.now_mut().inspector = true;
    app.settle();
}

/// Presses a key while the keyboard is at the preview.
fn press(app: &mut App, key: Key) {
    app.inspect.focus = Some(app.panels.active());
    let event = KeyEvent {
        key,
        mods: Mods::default(),
    };
    app.show_key(&event, &mut Tx::default());
    app.settle();
}

/// Shows the preview of a file `name` with these bytes, which stands alone in a folder.
fn at(app: &mut App, name: &str, bytes: &[u8]) {
    alone(app, name, |path| std::fs::write(path, bytes).is_ok());
}

/// Shows the preview of the file that `make` makes, which stands alone in a folder.
fn alone(app: &mut App, name: &str, make: impl FnOnce(&Path) -> bool) {
    let samples = app.engines.around.cache.join("samples");
    let folder = samples.join(name.replace('.', "-"));
    if std::fs::create_dir_all(&folder).is_err() || !make(&folder.join(name)) {
        return;
    }
    let id = app.panels.active();
    app.go(id, Moment::new(folder));
    app.settle();
    let path = app.tab().path.join(name);
    app.tab_mut().choose_path(&path);
    app.panels.now_mut().inspector = true;
    app.settle();
}

/// A program of a few lines.
pub const CODE: &str = r#"//! Counts how often each word is said.

use std::collections::BTreeMap;

/// The words of a text, and how many there are of each.
#[derive(Debug, Default)]
pub struct Words {
    seen: BTreeMap<String, u32>,
    total: usize,
}

impl Words {
    /// Takes in a line of text. Small and capital letters are the same here, and what is no letter at all is left out.
    pub fn add(&mut self, line: &str) {
        for word in line.split_whitespace() {
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            if word.is_empty() {
                continue;
            }
            *self.seen.entry(word.to_lowercase()).or_insert(0) += 1;
            self.total += 1;
        }
    }

    /// The words said at least `most` times, those said most first.
    pub fn often(&self, most: u32) -> Vec<(&str, u32)> {
        let mut found: Vec<_> = self
            .seen
            .iter()
            .filter(|(_, count)| **count >= most)
            .map(|(word, count)| (word.as_str(), *count))
            .collect();
        found.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        found
    }
}

fn main() {
    let mut words = Words::default();
    for line in std::io::stdin().lines().map_while(Result::ok) {
        words.add(&line);
    }
    for (word, count) in words.often(2) {
        println!("{count:>6}  {word}");
    }
}
"#;

/// Settings whose values nobody should read over a shoulder.
pub const SECRETS: &str = "# Where the server listens
HOST=127.0.0.1
PORT=8080

# What it signs with
SESSION_KEY=\"not a real one\"
export MAIL_USER=postmaster
#OLD_KEY=neither is this
";

/// Changes of one file.
pub const CHANGES: &str = "diff --git a/src/lamp.rs b/src/lamp.rs
index 1f2e3d4..5c6b7a8 100644
--- a/src/lamp.rs
+++ b/src/lamp.rs
@@ -10,9 +10,11 @@ impl Lamp {
     pub fn turn(&mut self, on: bool) {
-        self.on = on;
-        self.since = now();
+        if self.on != on {
+            self.on = on;
+            self.since = now();
+        }
     }

     /// How bright it is, from 0 to 1.
     pub fn light(&self) -> f32 {
-        if self.on { 1.0 } else { 0.0 }
+        if self.on { self.level } else { 0.0 }
     }
 }
\\ No newline at end of file
";

/// A log with `count` lines.
pub fn log(count: usize) -> String {
    const WHAT: [(&str, &str); 5] = [
        ("INFO", "request GET /pictures took 12 ms"),
        ("INFO", "cache: 184 thumbnails, 22.4 MB"),
        (
            "WARN",
            "drive \"Backup\" answers slowly, trying again in 5 s",
        ),
        ("INFO", "request GET /pictures/lake.jpg took 3 ms"),
        ("ERROR", "cannot reach 192.0.2.7: connection timed out"),
    ];
    let mut text = String::new();
    for (at, (level, what)) in WHAT.iter().cycle().take(count).enumerate() {
        let (minute, second) = (at / 60 % 60, at % 60);
        let _ = writeln!(
            text,
            "2026-03-04 09:{minute:02}:{second:02} {level:<5} {what}"
        );
    }
    text
}

/// A document.
pub const PAGE: &str = "# Lamp

A small lamp that knows *when* it was **turned on**. It works on its own, and it can be
told what to do by [any program](https://example.org/lamp).

## Usage

1. Put it on a table.
2. Turn it on with `lamp on`.
   - Turn it off again with `lamp off`.
3. See [what else it can do](#commands).

- [x] Has a switch
- [ ] Has a remote control

> It gets warm. Leave a hand's width of air around it.

```rust
let mut lamp = Lamp::new(Colour::Warm);
lamp.turn(true); // it glows
```

### Commands

| Command | What it does        | Since |
|---------|---------------------|------:|
| `on`    | Turns it on         |   1.0 |
| `dim`   | Makes it half as light | 1.2 |
| `off`   | Turns it off        |   1.0 |
";

/// Values in one another.
pub const TREE: &str = r#"{
  "name": "lamp",
  "version": 3,
  "is_on": true,
  "price": 24.90,
  "owner": null,
  "colours": ["warm", "cold", "a very long name for a colour that nobody would ever give to one"],
  "rooms": [
    { "name": "Kitchen", "lamps": 4, "hours": [18, 19, 20, 21] },
    { "name": "Hall", "lamps": 2, "hours": [] }
  ],
  "maker": { "town": "Ulm", "since": 1953 }
}
"#;

/// A table with `count` rows.
pub fn table(count: usize) -> String {
    const ROOMS: [&str; 4] = ["Kitchen", "Hall", "Cellar", "A room with quite a long name"];
    let mut text = String::from("Room,Lamps,Watts,Last changed,Remark\n");
    for (at, room) in ROOMS.iter().cycle().take(count).enumerate() {
        let (lamps, day) = (at * 7 % 12 + 1, at % 28 + 1);
        let watts = lamps as f32 * 6.5;
        let remark = if at % 5 == 2 {
            "flickers, but only when it rains"
        } else {
            ""
        };
        let _ = writeln!(
            text,
            "{room},{lamps},{watts:.1},2026-02-{day:02},\"{remark}\""
        );
    }
    text
}

/// Bytes that are no text.
pub fn bytes() -> Vec<u8> {
    let mut bytes = b"\x7fLAMP\x00\x01\x02".to_vec();
    for at in 0..400_u32 {
        bytes.extend((at * 2_654_435).to_be_bytes());
        if at % 40 == 5 {
            bytes.extend(b"\xde\xad\xbe\xef a lamp, on");
        }
    }
    bytes
}

/// Makes a database of two tables and a view.
const BASE: &str = "
CREATE TABLE lamps (id INTEGER PRIMARY KEY, room TEXT, watts REAL, remark TEXT);
CREATE TABLE rooms (name TEXT, floor INTEGER);
CREATE VIEW bright AS SELECT * FROM lamps WHERE watts > 40;
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 90)
INSERT INTO lamps SELECT i, substr('KitchenHall   Cellar ', i % 3 * 7 + 1, 7), i * 6.5 % 80, NULL FROM n;
INSERT INTO rooms VALUES ('Kitchen', 0), ('Hall', 0), ('Cellar', -1);
";
