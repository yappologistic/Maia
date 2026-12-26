use std::path::Path;

use super::List;
use super::toml::{Entry, entries, text};

/// Files looked through in a folder of programs.
const MOST: usize = 2000;

/// What Cargo can do in `folder`: for a workspace build, check and test; for a package also run
/// each of its programs and examples.
pub(super) fn tasks(folder: &Path, manifest: &str) -> List {
    let entries = entries(manifest);
    let has = |table: &str| {
        let below = |entry: &Entry| {
            let rest = entry.table.strip_prefix(table);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        // A table may have nothing in it.
        entries.iter().any(below)
            || manifest.lines().any(|line| {
                line.trim()
                    .strip_prefix('[')
                    .and_then(|l| l.strip_suffix(']'))
                    == Some(table)
            })
    };
    let mut tasks = List::default();
    let package = has("package");
    if !package && !has("workspace") {
        return tasks;
    }
    tasks.add_command("build", &["cargo", "build"]);
    if package {
        let programs = programs(folder, &entries);
        if let [_] = programs.as_slice() {
            tasks.add_command("run", &["cargo", "run"]);
        } else {
            for name in &programs {
                tasks.add_command(&format!("run {name}"), &["cargo", "run", "--bin", name]);
            }
        }
    }
    tasks.add_command("check", &["cargo", "check"]);
    tasks.add_command("test", &["cargo", "test"]);
    if package {
        let mut examples = named(&entries, "example");
        add_missing(&mut examples, files(folder, "examples"));
        for name in examples {
            tasks.add_command(
                &format!("example {name}"),
                &["cargo", "run", "--example", &name],
            );
        }
    }
    tasks
}

fn programs(folder: &Path, entries: &[Entry]) -> Vec<String> {
    let mut programs = named(entries, "bin");
    let own = entries
        .iter()
        .find(|entry| entry.table == "package" && entry.key == "name")
        .and_then(|entry| text(&entry.value))
        .filter(|name| fit(name) && folder.join("src/main.rs").is_file());
    if let Some(own) = own.filter(|own| !programs.contains(own)) {
        programs.insert(0, own);
    }
    add_missing(&mut programs, files(folder, "src/bin"));
    programs
}

/// Whether it can be a name behind `--bin`.
fn fit(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && !name.contains(char::is_control)
}

fn add_missing(names: &mut Vec<String>, more: Vec<String>) {
    for name in more {
        if !names.contains(&name) {
            names.push(name);
        }
    }
}

/// The names in every `[[kind]]`.
fn named(entries: &[Entry], kind: &str) -> Vec<String> {
    entries
        .iter()
        .filter(|entry| {
            entry
                .table
                .split_once('#')
                .is_some_and(|(table, _)| table == kind)
        })
        .filter(|entry| entry.key == "name")
        .filter_map(|entry| text(&entry.value))
        .filter(|name| fit(name))
        .collect()
}

/// The programs in a folder of them, `name.rs` or `name/main.rs`, by name.
fn files(folder: &Path, below: &str) -> Vec<String> {
    let program = |entry: std::fs::DirEntry| {
        let name = entry.file_name().into_string().ok()?;
        let path = entry.path();
        match name.strip_suffix(".rs") {
            Some(name) if path.is_file() => Some(name.to_owned()),
            _ => path.join("main.rs").is_file().then_some(name),
        }
    };
    let mut names: Vec<String> = std::fs::read_dir(folder.join(below))
        .map(|entries| entries.flatten().take(MOST).filter_map(program).collect())
        .unwrap_or_default();
    names.retain(|name| fit(name));
    names.sort();
    names
}
