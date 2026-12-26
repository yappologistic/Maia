//! A made-up repository for pictures and tests: people, branches, tags, a merge, and changes of
//! every kind that are not committed.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use maia_base::time;
use maia_base::tool::Tools;
use serde_json::{Value, json};

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;

const ADA: &str = "Ada Lovelace <ada@example.com>";
const GRACE: &str = "Grace Hopper <grace@example.com>";
const LINNEA: &str = "Linnea Berg <linnea@example.com>";
const MEI: &str = "Mei Tanaka <mei@example.com>";

/// One commit of the stream that git imports.
struct Made<'a> {
    branch: &'a str,
    mark: u32,
    who: &'a str,
    ago: i64,
    message: &'a str,
    from: Option<u32>,
    merge: Option<u32>,
    files: &'a [(&'a str, &'a str)],
    gone: &'a [&'a str],
}

const PLAIN: Made<'_> = Made {
    branch: "main",
    mark: 0,
    who: ADA,
    ago: 0,
    message: "",
    from: None,
    merge: None,
    files: &[],
    gone: &[],
};

const TIDE_1: &str = "use std::time::Duration;\n\n/// How high the water stands, in metres.\npub fn height(at: Duration) -> f64 {\n    let day = at.as_secs_f64() / 86_400.0;\n    (day * 2.0).sin()\n}\n\npub fn is_high(at: Duration) -> bool {\n    height(at) > 0.8\n}\n";
const TIDE_2: &str = "use std::f64::consts::TAU;\nuse std::time::Duration;\n\n/// A tide comes twice in a lunar day.\nconst LUNAR_DAY: f64 = 89_428.0;\n\n/// How high the water stands, in metres.\npub fn height(at: Duration) -> f64 {\n    let day = at.as_secs_f64() / LUNAR_DAY;\n    (day * 2.0 * TAU).sin()\n}\n\npub fn is_high(at: Duration) -> bool {\n    height(at) > 0.8\n}\n\npub fn is_low(at: Duration) -> bool {\n    height(at) < -0.8\n}\n";
const TIDE_3: &str = "use std::f64::consts::TAU;\nuse std::time::Duration;\n\n/// A tide comes twice in a lunar day.\nconst LUNAR_DAY: f64 = 89_428.0;\n/// From the lowest water to the highest, in metres.\nconst RANGE: f64 = 2.4;\n\n/// How high the water stands above its mean, in metres.\npub fn height(at: Duration) -> f64 {\n    let day = at.as_secs_f64() / LUNAR_DAY;\n    (day * 2.0 * TAU).sin() * RANGE / 2.0\n}\n\npub fn is_high(at: Duration) -> bool {\n    height(at) > 1.0\n}\n\npub fn is_low(at: Duration) -> bool {\n    height(at) < -1.0\n}\n";
const LAMP: &str = "/// The lamp at the end of the pier.\n#[derive(Default)]\npub struct Lamp {\n    lit: bool,\n    turns: u32,\n}\n\nimpl Lamp {\n    pub fn light(&mut self) {\n        self.lit = true;\n    }\n\n    pub fn turn(&mut self) {\n        self.turns += 1;\n    }\n}\n";
const MAIN: &str = "mod lamp;\nmod tide;\n\nfn main() {\n    let mut lamp = lamp::Lamp::default();\n    lamp.light();\n    lamp.turn();\n    println!(\"The harbour is open\");\n}\n";
const SIGN: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\"><rect width=\"64\" height=\"64\" rx=\"14\" fill=\"#35618e\"/><path d=\"M26 50 29 24h6l3 26z\" fill=\"#fff\"/><circle cx=\"32\" cy=\"18\" r=\"5\" fill=\"#ffd166\"/></svg>\n";
const SIGN_2: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\"><rect width=\"64\" height=\"64\" rx=\"14\" fill=\"#0f3d5e\"/><path d=\"M25 52 29 24h6l4 28z\" fill=\"#fff\"/><path d=\"M32 18 60 8v20z\" fill=\"#ffd166\" opacity=\".6\"/><circle cx=\"32\" cy=\"18\" r=\"5\" fill=\"#ffd166\"/></svg>\n";

/// The commits, the oldest first.
const HISTORY: &[Made<'_>] = &[
    Made {
        mark: 1,
        ago: 96 * DAY,
        message: "Open the harbour",
        files: &[
            (
                "Cargo.toml",
                "[package]\nname = \"harbor\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            ),
            (
                "README.md",
                "# Harbor\n\nKeeps the lamp lit and the ships off the rocks.\n",
            ),
            (".gitignore", "/target/\n*.log\n"),
            (
                "src/main.rs",
                "fn main() {\n    println!(\"The harbour is open\");\n}\n",
            ),
        ],
        ..PLAIN
    },
    Made {
        mark: 2,
        who: GRACE,
        ago: 81 * DAY,
        message: "Put a lamp at the end of the pier\n\nIt only stands there for now. Whoever is on duty has to light it by hand.",
        files: &[("src/lamp.rs", LAMP), ("src/main.rs", MAIN)],
        ..PLAIN
    },
    Made {
        mark: 3,
        ago: 80 * DAY,
        message: "Say what the tide does",
        files: &[
            ("src/tide.rs", TIDE_1),
            ("docs/tides.md", "# Tides\n\nThe water comes twice a day.\n"),
        ],
        ..PLAIN
    },
    Made {
        mark: 4,
        who: LINNEA,
        ago: 60 * DAY,
        message: "Draw the sign over the gate",
        files: &[
            ("assets/sign.svg", SIGN),
            (
                "docs/signs.md",
                "# Signs\n\nOne over the gate, one on the pier.\n",
            ),
        ],
        ..PLAIN
    },
    Made {
        branch: "feature/tides",
        mark: 5,
        who: MEI,
        ago: 34 * DAY,
        message: "Count tides by the lunar day\n\nThe moon is fifty minutes late every day, and so is the water. The old\ntable was off by an hour within a week.\n\nThe constants are those of the almanac.",
        from: Some(4),
        files: &[("src/tide.rs", TIDE_2)],
        ..PLAIN
    },
    Made {
        mark: 6,
        who: GRACE,
        ago: 30 * DAY,
        message: "List the ships that are due",
        from: Some(4),
        files: &[
            (
                "src/ships.rs",
                "/// A ship on its way here.\npub struct Ship {\n    pub name: String,\n    pub due: u64,\n}\n",
            ),
            ("data/ships.csv", "name,due\nAurora,1740\nMeridian,1755\n"),
        ],
        ..PLAIN
    },
    Made {
        branch: "feature/tides",
        mark: 7,
        who: MEI,
        ago: 21 * DAY,
        message: "Give the tide its range",
        from: Some(5),
        files: &[
            ("src/tide.rs", TIDE_3),
            (
                "docs/tides.md",
                "# Tides\n\nThe water comes twice in a lunar day, 2.4 metres from low to high.\n",
            ),
        ],
        ..PLAIN
    },
    Made {
        mark: 8,
        ago: 20 * DAY,
        message: "Release 0.2.0",
        from: Some(6),
        files: &[(
            "Cargo.toml",
            "[package]\nname = \"harbor\"\nversion = \"0.2.0\"\nedition = \"2024\"\n",
        )],
        ..PLAIN
    },
    Made {
        mark: 9,
        ago: 12 * DAY,
        message: "Merge the tides\n\nHeights are in metres everywhere now.",
        from: Some(8),
        merge: Some(7),
        files: &[
            ("src/tide.rs", TIDE_3),
            (
                "docs/tides.md",
                "# Tides\n\nThe water comes twice in a lunar day, 2.4 metres from low to high.\n",
            ),
        ],
        ..PLAIN
    },
    Made {
        branch: "fix/lamp",
        mark: 10,
        who: LINNEA,
        ago: 6 * DAY,
        message: "Turn the lamp only while it is lit",
        from: Some(9),
        files: &[(
            "src/lamp.rs",
            "/// The lamp at the end of the pier.\n#[derive(Default)]\npub struct Lamp {\n    lit: bool,\n    turns: u32,\n}\n\nimpl Lamp {\n    pub fn light(&mut self) {\n        self.lit = true;\n    }\n\n    pub fn turn(&mut self) {\n        if self.lit {\n            self.turns += 1;\n        }\n    }\n}\n",
        )],
        ..PLAIN
    },
    Made {
        mark: 11,
        who: LINNEA,
        ago: 5 * DAY,
        message: "Paint the sign for the night",
        from: Some(9),
        files: &[("assets/sign.svg", SIGN_2)],
        ..PLAIN
    },
    Made {
        mark: 12,
        who: GRACE,
        ago: 2 * DAY,
        message: "Keep the signs with the other papers",
        from: Some(11),
        files: &[(
            "docs/pier/signs.md",
            "# Signs\n\nOne over the gate, one on the pier.\n",
        )],
        gone: &["docs/signs.md"],
        ..PLAIN
    },
    Made {
        mark: 13,
        ago: 3 * HOUR,
        message: "Read when the ships are due",
        from: Some(12),
        files: &[(
            "src/ships.rs",
            "/// A ship on its way here.\npub struct Ship {\n    pub name: String,\n    pub due: u64,\n}\n\nimpl Ship {\n    /// Reads one line of the table.\n    pub fn read(line: &str) -> Option<Self> {\n        let (name, due) = line.split_once(',')?;\n        Some(Self {\n            name: name.to_owned(),\n            due: due.parse().ok()?,\n        })\n    }\n}\n",
        )],
        ..PLAIN
    },
];

fn stream(now: i64) -> String {
    let mut all = String::new();
    let data = |text: &str| format!("data {}\n{text}\n", text.len());
    for made in HISTORY {
        let (when, branch) = (now - made.ago, made.branch);
        let _ = write!(
            all,
            "commit refs/heads/{branch}\nmark :{}\nauthor {who} {when} +0000\n\
             committer {who} {when} +0000\n{}",
            made.mark,
            data(made.message),
            who = made.who,
        );
        for (word, mark) in [("from", made.from), ("merge", made.merge)] {
            if let Some(mark) = mark {
                let _ = writeln!(all, "{word} :{mark}");
            }
        }
        for path in made.gone {
            let _ = writeln!(all, "D {path}");
        }
        for (path, text) in made.files {
            let _ = write!(all, "M 100644 inline {path}\n{}", data(text));
        }
        all.push('\n');
    }
    for (name, mark) in [
        ("remotes/origin/main", 12),
        ("remotes/origin/feature/tides", 7),
        ("tags/v0.1.0", 3),
        ("tags/v0.2.0", 8),
    ] {
        let _ = write!(all, "reset refs/{name}\nfrom :{mark}\n\n");
    }
    all
}

/// Runs git in `root`.
pub fn git(tools: &Tools, root: &Path, args: &[&str], input: &str) -> io::Result<String> {
    let tool = tools.tool("git")?.within(root).args(args).input(input);
    let answer = tool.run()?.or_complaint()?;
    Ok(String::from_utf8_lossy(&answer).trim_end().to_owned())
}

/// Makes it at `root`, with nothing that is not committed.
pub fn clean(root: &Path, tools: &Tools) -> io::Result<()> {
    fs::create_dir_all(root)?;
    let run = |args: &[&str]| git(tools, root, args, "").map(drop);
    run(&["init", "-q", "-b", "main"])?;
    for (name, value) in [
        ("user.name", "Ada Lovelace"),
        ("user.email", "ada@example.com"),
        ("remote.origin.url", "git@github.com:example/harbor.git"),
        ("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"),
        ("branch.main.remote", "origin"),
        ("branch.main.merge", "refs/heads/main"),
        ("branch.feature/tides.remote", "origin"),
        ("branch.feature/tides.merge", "refs/heads/feature/tides"),
        ("merge.conflictStyle", "merge"),
    ] {
        run(&["config", name, value])?;
    }
    let stream = stream(time::now());
    git(tools, root, &["fast-import", "--quiet"], &stream)?;
    run(&["reset", "-q", "--hard", "main"])
}

/// Makes it at `root`, with changes of every kind.
pub fn changed(root: &Path, tools: &Tools) -> io::Result<()> {
    clean(root, tools)?;
    let run = |args: &[&str]| git(tools, root, args, "").map(drop);
    let write = |name: &str, text: &str| {
        let path = root.join(name);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(path, text)
    };
    write("README.md", "# Harbor\n\nKeeps the lamp lit.\n")?;
    run(&[
        "stash",
        "push",
        "-q",
        "-m",
        "Shorter words for the front page",
    ])?;
    write(
        "docs/watch.md",
        "# The watch\n\nSomeone looks at the lamp every hour.\n",
    )?;
    write(
        "src/tide.rs",
        &TIDE_3
            .replace("RANGE: f64 = 2.4", "RANGE: f64 = 2.6")
            .replace("height(at) < -1.0", "height(at) < -1.1"),
    )?;
    run(&["add", "docs/watch.md", "src/tide.rs"])?;
    run(&["mv", "data/ships.csv", "data/arrivals.csv"])?;
    write(
        "src/tide.rs",
        &TIDE_3
            .replace("RANGE: f64 = 2.4", "RANGE: f64 = 2.6")
            .replace("height(at) < -1.0", "height(at) < -1.1")
            .replace(
                "use std::time::Duration;",
                "use std::time::{Duration, SystemTime};",
            )
            .replace(
                "pub fn is_high(at: Duration) -> bool {\n    height(at) > 1.0\n}",
                "/// Whether a deep ship can come in.\npub fn is_high(at: Duration) -> bool {\n    height(at) > RANGE / 2.4\n}",
            ),
    )?;
    write(
        "src/main.rs",
        &MAIN.replace(
            "    lamp.turn();\n",
            "    for _ in 0..3 {\n        lamp.turn();\n    }\n",
        ),
    )?;
    write("notes.txt", "Ask the pilots about the new buoy.\n")?;
    write("harbor.log", "17:40 Aurora\n")?;
    write("target/debug/harbor", "\u{7f}ELF")?;
    fs::remove_file(root.join("docs/pier/signs.md"))
}

/// Makes it at `root`, stopped at conflicts while two branches are merged.
pub fn in_conflict(root: &Path, tools: &Tools) -> io::Result<()> {
    clean(root, tools)?;
    let run = |args: &[&str]| git(tools, root, args, "").map(drop);
    let lamp = root.join("src/lamp.rs");
    let text = fs::read_to_string(&lamp)?;
    fs::write(
        &lamp,
        text.replace(
            "        self.turns += 1;",
            "        self.turns = self.turns.wrapping_add(1);",
        ),
    )?;
    run(&["commit", "-qam", "Let the lamp turn for ever"])?;
    // It stops there, which is what this is for.
    let _ = git(tools, root, &["merge", "fix/lamp"], "");
    Ok(())
}

/// Writes to `folder` what GitHub would have said of a person who doesn't exist.
pub fn person(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let now = time::now();
    let stamp = |ago| stamp(now - ago);
    let who = |login: &str| json!({"login": login, "avatarUrl": ""});
    let language = |name: &str, color: &str, size: u32| json!({"size": size, "node": {"name": name, "color": color}});
    let repository = |name: &str, ago: i64, languages, releases| {
        json!({
            "nameWithOwner": format!("ada-lovelace/{name}"),
            "createdAt": stamp(ago),
            "url": format!("https://github.com/ada-lovelace/{name}"),
            "languages": {"edges": languages},
            "releases": {"nodes": releases},
        })
    };
    let answer = json!({"data": {"viewer": {
        "id": "U_example", "login": "ada-lovelace", "name": "Ada Lovelace",
        "bio": "Keeps the lamps lit and the tables right.", "pronouns": "she/her",
        "location": "London", "company": "The Harbour Office",
        "websiteUrl": "https://ada.example", "createdAt": "2015-12-10T10:00:00Z",
        "avatarUrl": "", "status": {"message": "At the pier until noon"},
        "followers": {"totalCount": 1204, "nodes": [who("grace"), who("linnea"), who("mei")]},
        "following": {"totalCount": 12},
        "organizations": {"nodes": [who("harbour"), who("pilots")]},
        "contributionsCollection": {"contributionCalendar": {
            "totalContributions": 1318, "weeks": [{"contributionDays": year(now)}]}},
        "repositories": {"totalCount": 9, "nodes": [
            repository("harbor", 75 * DAY,
                json!([language("Rust", "#dea584", 620), language("Shell", "#89e051", 90)]),
                json!([{"name": "Harbor 0.2.0", "tagName": "v0.2.0", "createdAt": stamp(20 * DAY),
                    "url": "https://github.com/ada-lovelace/harbor/releases/v0.2.0"}])),
            repository("tables", 700 * DAY,
                json!([language("Python", "#3572A5", 240), language("HTML", "#e34c26", 50)]),
                json!([])),
        ]},
    }}});
    let badges = json!([
        ["pull-shark", "Pull Shark", 3, 2],
        ["starstruck", "Starstruck", 1, 4],
        ["quickdraw", "Quickdraw", 0, 1],
        ["galaxy-brain", "Galaxy Brain", 2, 1],
    ]);
    for (name, value) in [("who", answer), ("lately", lately(now)), ("badges", badges)] {
        fs::write(folder.join(format!("{name}.json")), value.to_string())?;
    }
    Ok(())
}

fn stamp(when: i64) -> String {
    time::format(when, "%Y-%m-%dT%H:%M:%SZ")
}

/// What was contributed on each day of a year.
fn year(now: i64) -> Vec<Value> {
    let levels = [
        "NONE",
        "FIRST_QUARTILE",
        "SECOND_QUARTILE",
        "THIRD_QUARTILE",
        "FOURTH_QUARTILE",
    ];
    // Quiet weekends, a holiday, and otherwise as it comes.
    let day = |ago: i64| {
        let when = now - ago * DAY;
        let weekday = (when / DAY + 4).rem_euclid(7);
        let noise = (ago * 7 + ago * ago * 13 % 31) % 9;
        let level = match (weekday, ago) {
            (_, 180..=200) => 0,
            (0 | 6, _) => (noise - 6).max(0),
            _ => (noise / 2).min(4),
        };
        json!({
            "date": time::format(when, "%Y-%m-%d"),
            "contributionCount": level * 3,
            "contributionLevel": levels.get(level as usize),
            "weekday": weekday,
        })
    };
    (0..364).rev().map(day).collect()
}

/// The last commits of their repositories.
fn lately(now: i64) -> Value {
    let commit = |name: &str, hash: &str, ago: i64, title: &str| {
        json!({
            "oid": hash, "messageHeadline": title, "committedDate": stamp(now - ago),
            "url": format!("https://github.com/ada-lovelace/{name}/commit/{hash}"),
        })
    };
    json!({"data": {"viewer": {"repositories": {"nodes": [
        {"nameWithOwner": "ada-lovelace/harbor", "defaultBranchRef": {"target": {"history": {"nodes": [
            commit("harbor", "4be1a0c2d3e4f5061728394a5b6c7d8e9f001122", 3 * HOUR, "Read when the ships are due"),
            commit("harbor", "5cf2b1d3e4f5061728394a5b6c7d8e9f00112233", 12 * DAY, "Merge the tides"),
            commit("harbor", "6d03c2e4f5061728394a5b6c7d8e9f0011223344", 62 * DAY, "Say what the tide does"),
        ]}}}},
        {"nameWithOwner": "ada-lovelace/tables", "defaultBranchRef": {"target": {"history": {"nodes": [
            commit("tables", "7e14d3f5061728394a5b6c7d8e9f001122334455", 2 * DAY, "Round to the nearest minute, not the one before"),
            commit("tables", "8f25e406172839405b6c7d8e9f00112233445566", 41 * DAY, "Begin a table of Bernoulli numbers"),
        ]}}}},
    ]}}}})
}
