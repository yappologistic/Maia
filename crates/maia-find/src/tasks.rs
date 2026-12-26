//! What a project can be told to do, read from its manifests: scripts for the package manager its
//! lock file names, what Cargo builds and runs, the targets of a Makefile, recipes, and the
//! like. Nothing is run here.
//!
//! A task is a program and its arguments, never a line for a shell, so nothing in a manifest is
//! more than a name. A name that a program would take for an option is left out, and so is one that
//! a shell would read something in: npm and others are scripts for `cmd` on Windows, which reads
//! their arguments once more.

mod cargo;
mod json;
mod lines;
mod toml;

use std::path::{Path, PathBuf};

use maia_base::files;

use crate::project;

/// A manifest is small; what is larger is something else.
const LONGEST: u64 = 4 << 20;
/// Tasks taken from one manifest. A person looks through a list, not a book.
const MOST: usize = 500;
/// Letters of a detail that are kept: it is one dim line beside the name.
const DETAIL: usize = 300;

/// Something to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    /// What it is called.
    pub name: String,
    /// The program and its arguments, to be run in the folder of its [`Group`].
    pub command: Vec<String>,
    /// What it runs, or what its comment says.
    pub detail: String,
}

/// The tasks of one manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The folder of the manifest.
    pub folder: PathBuf,
    /// The manifest, and what runs its tasks when that is not plain: "package.json · pnpm".
    pub source: String,
    /// The tasks, in the order they are written.
    pub tasks: Vec<Task>,
}

/// Tasks of one manifest, each name once.
#[derive(Debug, Default)]
struct List(Vec<Task>);

impl List {
    /// Adds a task that is run as `words` with `name` behind them.
    fn add(&mut self, name: &str, words: &[&str], detail: &str) {
        let speaks = |c: char| c.is_control() || "\"%&|<>^".contains(c);
        let fit = !name.is_empty() && !name.starts_with('-') && !name.contains(speaks);
        if !fit || self.0.len() >= MOST || self.0.iter().any(|task| task.name == name) {
            return;
        }
        let words = words.iter().copied().chain([name]);
        self.0.push(Task {
            name: name.to_owned(),
            command: words.map(str::to_owned).collect(),
            detail: one_line(detail),
        });
    }

    /// Adds a task whose command does not end in its name.
    fn add_command(&mut self, name: &str, words: &[&str]) {
        if self.0.len() < MOST {
            self.0.push(Task {
                name: name.to_owned(),
                command: words.iter().map(|&word| word.to_owned()).collect(),
                detail: words.join(" "),
            });
        }
    }
}

fn one_line(text: &str) -> String {
    let words = text.split(|c: char| c.is_whitespace() || c.is_control());
    let mut out = String::new();
    for word in words.filter(|word| !word.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(word.chars().take(DETAIL));
        if out.len() > DETAIL {
            break;
        }
    }
    out
}

fn read(folder: &Path, name: &str) -> Option<String> {
    let text = files::read_start(&folder.join(name), LONGEST + 1)?;
    (text.len() as u64 <= LONGEST).then(|| String::from_utf8_lossy(&text).into_owned())
}

/// The first of `names` that is in `folder`, with its text.
fn first<'a>(folder: &Path, names: &[&'a str]) -> Option<(&'a str, String)> {
    names
        .iter()
        .find_map(|name| Some((*name, read(folder, name)?)))
}

/// Every group from `start` up to the top of its project, the nearest first. Reads the disk.
pub fn detect(start: &Path, home: &Path) -> Vec<Group> {
    let top = project::root(start, home);
    start
        .ancestors()
        .take_while(|folder| folder.starts_with(&top))
        .flat_map(detect_in)
        .collect()
}

/// The groups of the manifests in `folder`.
pub fn detect_in(folder: &Path) -> Vec<Group> {
    let mut groups = Vec::new();
    let mut add = |source: String, tasks: List| {
        if !tasks.0.is_empty() {
            groups.push(Group {
                folder: folder.to_path_buf(),
                source,
                tasks: tasks.0,
            });
        }
    };
    if let Some(text) = read(folder, "package.json") {
        let manager = package_manager(folder, &text);
        let scripts = json::scripts(&text, "scripts", &[manager, "run"]);
        add(format!("package.json · {manager}"), scripts);
    }
    if let Some((name, text)) = first(folder, &["deno.json", "deno.jsonc"]) {
        let text = json::without_comments(&text);
        add(
            name.into(),
            json::scripts(&text, "tasks", &["deno", "task"]),
        );
    }
    if let Some(text) = read(folder, "Cargo.toml") {
        add("Cargo.toml".into(), cargo::tasks(folder, &text));
    }
    if let Some((name, text)) = first(folder, &["justfile", "Justfile", ".justfile"]) {
        add(name.into(), lines::recipes(&text));
    }
    if let Some((name, text)) = first(folder, &["GNUmakefile", "makefile", "Makefile"]) {
        add(name.into(), lines::targets(&text));
    }
    if let Some(text) = read(folder, "pyproject.toml") {
        for (source, tasks) in python(folder, &text) {
            add(source, tasks);
        }
    }
    let taskfiles = ["Taskfile.yml", "Taskfile.yaml", "taskfile.yml"];
    if let Some((name, text)) = first(folder, &taskfiles) {
        add(name.into(), lines::taskfile(&text));
    }
    if let Some(text) = read(folder, "composer.json") {
        let run = ["composer", "run-script"];
        add(
            "composer.json".into(),
            json::scripts(&text, "scripts", &run),
        );
    }
    if folder.join("go.mod").is_file() {
        add("go.mod".into(), go(folder));
    }
    groups
}

fn go(folder: &Path) -> List {
    let mut tasks = List::default();
    tasks.add_command("build", &["go", "build", "./..."]);
    if folder.join("main.go").is_file() {
        tasks.add_command("run", &["go", "run", "."]);
    }
    tasks.add_command("test", &["go", "test", "./..."]);
    tasks.add_command("vet", &["go", "vet", "./..."]);
    tasks
}

/// The package manager of a JavaScript project: the one its manifest names, else the one whose
/// lock file is there, else npm.
fn package_manager(folder: &Path, manifest: &str) -> &'static str {
    const LOCKS: [(&str, &str); 5] = [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lockb", "bun"),
        ("bun.lock", "bun"),
        ("package-lock.json", "npm"),
    ];
    let named = json::text(manifest, "packageManager").unwrap_or_default();
    let named = named.split('@').next().unwrap_or_default();
    let by_name = ["pnpm", "yarn", "bun", "npm"]
        .into_iter()
        .find(|manager| *manager == named);
    let by_lock = || LOCKS.iter().find(|(lock, _)| folder.join(lock).is_file());
    by_name
        .or_else(|| by_lock().map(|(_, manager)| *manager))
        .unwrap_or("npm")
}

/// The tables of scripts in a `pyproject.toml`, each with the tool that runs it.
fn python(folder: &Path, text: &str) -> Vec<(String, List)> {
    let entries = toml::entries(text);
    let runner = [
        ("uv.lock", "uv"),
        ("poetry.lock", "poetry"),
        ("pdm.lock", "pdm"),
    ]
    .into_iter()
    .find(|(lock, _)| folder.join(lock).is_file())
    .map(|(_, tool)| tool);
    let own: &[&str] = match &runner {
        Some(tool) => &[tool, "run"],
        // Installed, they are programs of their own.
        None => &[],
    };
    let tables = [
        ("project.scripts", runner, own),
        ("tool.poetry.scripts", Some("poetry"), &["poetry", "run"]),
        ("tool.pdm.scripts", Some("pdm"), &["pdm", "run"]),
        ("tool.rye.scripts", Some("rye"), &["rye", "run"]),
        (
            "tool.hatch.envs.default.scripts",
            Some("hatch"),
            &["hatch", "run"],
        ),
        ("tool.poe.tasks", Some("poe"), &["poe"]),
    ];
    let group = |(table, tool, words): (&str, Option<&str>, &[&str])| {
        let mut tasks = List::default();
        for entry in entries.iter().filter(|entry| entry.table == table) {
            let detail = toml::text(&entry.value);
            tasks.add(&entry.key, words, detail.as_deref().unwrap_or(&entry.value));
        }
        let source = tool.map_or("pyproject.toml".into(), |tool| {
            format!("pyproject.toml · {tool}")
        });
        (source, tasks)
    };
    tables.into_iter().map(group).collect()
}

#[cfg(test)]
mod tests;
