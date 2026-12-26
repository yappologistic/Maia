//! A made-up home folder with something to find in it, for pictures and tests.

pub mod model;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use maia_media::Pixels;
use maia_media::picture::encode_png;

const DAY: u64 = 86_400;
const TAG: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55\n";

/// Files with their text and how many days ago they were changed.
const TEXTS: &[(&str, &str, u64)] = &[
    ("Projects/harbor/.git/HEAD", "ref: refs/heads/main\n", 0),
    (
        "Projects/harbor/Cargo.toml",
        "[package]\nname = \"harbor\"\nversion = \"0.4.0\"\nedition = \"2024\"\n\n[[example]]\nname = \"tides\"\n",
        3,
    ),
    (
        "Projects/harbor/Makefile",
        "# Builds the whole site\nsite: build\n\tharbor build\n\nbuild:\n\tcargo build --release\n\nclean:\n\trm -rf out\n",
        40,
    ),
    (
        "Projects/harbor/src/main.rs",
        "mod lamp;\nmod tide;\n\nfn main() {\n    let mut lamp = lamp::Lamp::default();\n    // TODO: ask the tide before the lamp is lit\n    lamp.light();\n    println!(\"The harbor is open\");\n}\n",
        1,
    ),
    (
        "Projects/harbor/src/lamp.rs",
        "/// The lamp at the end of the pier.\n#[derive(Default)]\npub struct Lamp {\n    lit: bool,\n    turns: u32,\n}\n\nimpl Lamp {\n    pub fn light(&mut self) {\n        self.lit = true;\n    }\n\n    // FIXME: a lamp that is off must not turn\n    pub fn turn(&mut self) {\n        self.turns += 1;\n    }\n}\n",
        1,
    ),
    (
        "Projects/harbor/src/tide.rs",
        "/// A tide comes twice in a lunar day.\nconst LUNAR_DAY: f64 = 89_428.0;\n\n/// How high the water stands when the lamp is lit.\npub fn height(at: f64) -> f64 {\n    (at / LUNAR_DAY * 2.0).sin()\n}\n",
        2,
    ),
    (
        "Projects/harbor/README.md",
        "# Harbor\n\nA lamp, a tide and a pier.\n\n- TODO describe the pier\n",
        9,
    ),
    (
        "Projects/observatory/.git/HEAD",
        "ref: refs/heads/night-sky\n",
        0,
    ),
    (
        "Projects/observatory/package.json",
        "{\n  \"name\": \"observatory\",\n  \"scripts\": {\n    \"dev\": \"vite --open\",\n    \"build\": \"vite build\",\n    \"test\": \"vitest run\"\n  }\n}\n",
        70,
    ),
    (
        "Projects/observatory/src/stars.ts",
        "export const stars = [\"Vega\", \"Deneb\", \"Altair\"];\n",
        70,
    ),
    (
        "Projects/weather-notes/.git/HEAD",
        "ref: refs/heads/main\n",
        0,
    ),
    (
        "Projects/weather-notes/pyproject.toml",
        "[project]\nname = \"weather-notes\"\n",
        200,
    ),
    (
        "Projects/weather-notes/notes.py",
        "print(\"Rain before seven, fine by eleven\")\n",
        200,
    ),
    (
        "Documents/Letters/To the lighthouse keeper.txt",
        "Dear keeper,\n\nThe lamp was dark on Tuesday. Is all well?\n",
        12,
    ),
    (
        "Documents/Letters/Answer.txt",
        "All is well.\nThe lamp has a new wick.\n",
        11,
    ),
    (
        "Documents/Harbor plan.md",
        "# Harbor plan\n\nFirst the pier, then the lamp.\n\n## Costs\n\n| What | How much |\n|---|---|\n| Stone | 1200 |\n| Oil | 90 |\n",
        5,
    ),
    (
        "Documents/Budget 2026.csv",
        "what,cost\nstone,1200\noil,90\n",
        30,
    ),
    (
        "Documents/Reading list.txt",
        "Moominpappa at Sea\nThe Summer Book\n",
        90,
    ),
    (
        "Downloads/Harbor plan.md",
        "# Harbor plan\n\nFirst the pier, then the lamp.\n\n## Costs\n\n| What | How much |\n|---|---|\n| Stone | 1200 |\n| Oil | 90 |\n",
        4,
    ),
];

/// Files that only have to have a size: kilobytes and how many days ago they were changed.
const LARGE: &[(&str, u64, u64)] = &[
    ("Videos/Storm at the pier.mkv", 1_840_000, 20),
    ("Videos/Launch day.mp4", 912_000, 50),
    ("Music/Foghorn sessions.flac", 214_000, 300),
    ("Music/Gulls.ogg", 5_100, 300),
    ("Pictures/Panorama.tif", 388_000, 80),
    ("Projects/harbor/target/debug/harbor", 146_000, 1),
    (
        "Projects/observatory/node_modules/vite/dist/node.js",
        118_000,
        70,
    ),
    (
        "Projects/weather-notes/.venv/lib/python/site.py",
        64_000,
        200,
    ),
    ("Downloads/linux-image.iso", 2_460_000, 9),
    ("Downloads/fonts.zip", 41_000, 9),
];

/// Photos: their colours and the day they were taken, two of them the same.
const PHOTOS: &[(&str, [u8; 3])] = &[
    ("Pictures/IMG_2041.png", [38, 92, 138]),
    ("Pictures/IMG_2042.png", [214, 122, 64]),
    ("Pictures/IMG_2043.png", [92, 134, 88]),
    ("Pictures/Holiday/IMG_2041.png", [38, 92, 138]),
    ("Downloads/IMG_2041 (1).png", [38, 92, 138]),
    ("Downloads/IMG_2042.png", [214, 122, 64]),
];

fn put(path: &Path, bytes: &[u8], days: u64) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap_or(path))?;
    fs::write(path, bytes)?;
    changed(path, days)
}

fn changed(path: &Path, days: u64) -> io::Result<()> {
    let at = SystemTime::now() - Duration::from_secs(days * DAY + 3_600);
    fs::File::open(path)?.set_modified(at)
}

fn photo([red, green, blue]: [u8; 3]) -> Option<Vec<u8>> {
    let (wide, high) = (480_u32, 320_u32);
    let mut rgba = Vec::with_capacity(wide as usize * high as usize * 4);
    for y in 0..high {
        let shade = |color: u8| {
            let lit = u32::from(color) + (high - y) * 90 / high;
            u8::try_from(lit.min(255)).unwrap_or(u8::MAX)
        };
        for _ in 0..wide {
            rgba.extend([shade(red), shade(green), shade(blue), 255]);
        }
    }
    encode_png(&Pixels::new(wide, high, rgba)?, &[])
}

/// Makes the folder at `home`.
pub fn make(home: &Path) -> io::Result<()> {
    for (name, text, days) in TEXTS {
        put(&home.join(name), text.as_bytes(), *days)?;
    }
    for (name, kilobytes, days) in LARGE {
        let path = home.join(name);
        put(&path, b"", *days)?;
        // It takes no room: only its length is what it says.
        fs::OpenOptions::new()
            .write(true)
            .open(&path)?
            .set_len(kilobytes * 1_000)?;
        changed(&path, *days)?;
    }
    for (name, color) in PHOTOS {
        let photo = photo(*color).ok_or(io::ErrorKind::InvalidData)?;
        put(&home.join(name), &photo, 15)?;
    }
    put(&home.join("Projects/harbor/target/CACHEDIR.TAG"), TAG, 1)?;
    put(
        &home.join("Projects/weather-notes/.venv/pyvenv.cfg"),
        b"version = 3.13\n",
        200,
    )?;
    put(&home.join("Desktop/.directory"), b"", 1)
}

/// Snapshots of the letter to the keeper below `home`, and the table of mounts that leads there.
pub fn snapshots(home: &Path) -> io::Result<(PathBuf, PathBuf)> {
    let letter = "Documents/Letters/To the lighthouse keeper.txt";
    let kept = [
        (
            12,
            "2026-11-28 18:00:00",
            "timeline",
            "Dear keeper,\n\nThe lamp was dark on Tuesday.\n",
            30,
        ),
        (
            9,
            "2026-11-20 09:30:00",
            "before the update",
            "Dear keeper,\n\nIs the lamp broken? It was dark on Tuesday, and the boats\nhad to wait for the moon.\n\nWe have oil to spare, and two of us can row over on any\nday but Friday.\n\nThe harbor\n",
            38,
        ),
        (4, "2026-11-02 18:00:00", "timeline", "Dear keeper,\n", 56),
    ];
    for (number, date, about, text, days) in kept {
        let at = home.join(format!(".snapshots/{number}"));
        let info = format!(
            "<?xml version=\"1.0\"?>\n<snapshot>\n  <num>{number}</num>\n  <date>{date}</date>\n  <description>{about}</description>\n</snapshot>\n"
        );
        put(&at.join("info.xml"), info.as_bytes(), days)?;
        put(&at.join("snapshot").join(letter), text.as_bytes(), days)?;
    }
    let table = home.with_extension("mounts");
    let home_shown = home.display();
    let line =
        format!("60 40 0:50 /@home {home_shown} rw,noatime - btrfs /dev/sda2 rw,subvol=/@home\n");
    fs::write(&table, line)?;
    Ok((home.join(letter), table))
}
