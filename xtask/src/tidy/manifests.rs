//! Rules for `Cargo.toml` and `Cargo.lock`.

use super::lines;

/// What each crate of ours may use of the others. Dependencies only point down, so that an
/// engine never knows of the window.
const GRAPH: [(&str, &[&str]); 16] = [
    ("maia-base", &[]),
    ("maia-testkit", &["maia-base"]),
    ("maia-theme", &[]),
    ("maia-text", &["maia-base"]),
    ("maia-fs", &["maia-base"]),
    ("maia-term", &["maia-base"]),
    ("maia-media", &["maia-base"]),
    ("maia-git", &["maia-base", "maia-fs"]),
    ("maia-find", &["maia-base", "maia-fs"]),
    ("maia-ops", &["maia-base", "maia-fs"]),
    ("maia-desktop", &["maia-base"]),
    ("maia-config", &["maia-base", "maia-fs"]),
    ("maia-glass", &[]),
    ("maia-ui", &["maia-theme", "maia-glass"]),
    ("maia", &["*"]),
    ("xtask", &[]),
];

/// Where packages may come from.
const SOURCES: [&str; 2] = [
    "registry+https://github.com/rust-lang/crates.io-index",
    "git+https://github.com/anomalyco/rune?rev=",
];

pub(super) fn check(path: &str, text: &str, problems: &mut Vec<String>) {
    let is_root = path == "Cargo.toml";
    let mut table = "";
    let mut inherits = false;
    let mut name = "";
    for (number, line) in lines(text) {
        let line = line.split(" #").next().unwrap_or(line).trim();
        let first = line.trim_start_matches(['[', ' ', '"', '\'']);
        if first.starts_with("patch") || first.starts_with("replace") {
            problems.push(format!("line {number}: a package is swapped for another"));
        }
        if line.starts_with('[') {
            table = line;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match (table, key) {
            ("[package]", "name") => name = value.trim_matches('"'),
            ("[package]", "build") => {
                problems.push(format!("line {number}: building runs no code of ours"));
            }
            ("[lib]", "proc-macro" | "proc_macro" | "crate-type" | "crate_type") => {
                problems.push(format!(
                    "line {number}: building runs no code of ours, macros included"
                ));
            }
            ("[lints]", "workspace") => inherits = value == "true",
            _ => {}
        }
        if !is_root && table.ends_with("dependencies]") {
            let is_dev = table == "[dev-dependencies]";
            dependency(number, name, key, value, is_dev, problems);
        }
    }
    if !is_root && !inherits {
        problems.push("it does not have the lints of the workspace".to_owned());
    }
}

fn dependency(
    number: usize,
    of: &str,
    key: &str,
    value: &str,
    is_dev: bool,
    problems: &mut Vec<String>,
) {
    let name = key.strip_suffix(".workspace").unwrap_or(key);
    if name == key && !value.replace(' ', "").contains("workspace=true") {
        problems.push(format!(
            "line {number}: {name} belongs in [workspace.dependencies]"
        ));
    }
    if !name.starts_with("maia") || (is_dev && name == "maia-testkit") {
        return;
    }
    let may = GRAPH
        .iter()
        .find(|(known, _)| *known == of)
        .map(|(_, may)| *may);
    if !may.is_some_and(|may| may.contains(&name) || may.contains(&"*")) || name == "maia-testkit" {
        problems.push(format!("line {number}: {of} must not use {name}"));
    }
}

/// What cargo is told in `.cargo` holds for every build of everyone who has the files: it can
/// swap packages and name programs to run. Our own command is all that is needed there.
pub(super) fn settings(text: &str, problems: &mut Vec<String>) {
    for (number, line) in lines(text) {
        let line = line.trim();
        let known = line.is_empty()
            || line.starts_with('#')
            || line == "[alias]"
            || line == "xtask = \"run --quiet --package xtask --\"";
        if !known {
            problems.push(format!(
                "line {number}: cargo is told more than our own command"
            ));
        }
    }
}

/// Every package comes from a place we know, and what comes from the registry has its checksum.
pub(super) fn lock(text: &str, problems: &mut Vec<String>) {
    for package in text.split("[[package]]").skip(1) {
        let field = |key: &str| {
            package
                .lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix(" = "))
        };
        let name = field("name").unwrap_or_default();
        let Some(source) = field("source").map(|source| source.trim_matches('"')) else {
            continue;
        };
        if !SOURCES.iter().any(|known| source.starts_with(known)) {
            problems.push(format!("{name} comes from {source}"));
        }
        if source.starts_with("registry") && field("checksum").is_none() {
            problems.push(format!("{name} has no checksum"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<String> {
        let mut problems = Vec::new();
        check("crates/maia-git/Cargo.toml", text, &mut problems);
        problems
    }

    #[test]
    fn an_engine_that_knows_the_window_is_found() {
        let manifest = |more: &str| {
            format!(
                "[package]\nname = \"maia-git\"\n[dependencies]\n{more}\n[lints]\nworkspace = true\n"
            )
        };
        assert_eq!(
            found(&manifest("maia-base.workspace = true")),
            [] as [&str; 0]
        );
        assert_eq!(found(&manifest("maia-ui.workspace = true")).len(), 1);
        assert_eq!(found(&manifest("serde = \"1\"")).len(), 1);
        assert_eq!(found(&manifest("maia-testkit.workspace = true")).len(), 1);
    }

    #[test]
    fn a_package_that_is_swapped_is_found() {
        for swap in [
            "[patch.crates-io]",
            "[ patch . \"crates-io\" ]",
            "[\"patch\".crates-io]",
            "patch.crates-io.memchr = { path = \"x\" }",
        ] {
            let mut problems = Vec::new();
            check("Cargo.toml", swap, &mut problems);
            assert_eq!(problems.len(), 1, "{swap}");
        }
    }

    #[test]
    fn a_macro_that_runs_while_building_is_found() {
        for kind in ["proc-macro = true", "crate-type = [\"proc-macro\"]"] {
            let text = format!("[lib]\n{kind}\n[lints]\nworkspace = true\n");
            assert_eq!(found(&text).len(), 1, "{kind}");
        }
    }

    #[test]
    fn cargo_is_told_no_more_than_our_command() {
        let told = |text: &str| {
            let mut problems = Vec::new();
            settings(text, &mut problems);
            problems.len()
        };
        assert_eq!(told(include_str!("../../../.cargo/config.toml")), 0);
        assert_eq!(told("[build]\nrustc-wrapper = \"x\"\n"), 2);
        assert_eq!(told("[patch.crates-io]\nmemchr = { path = \"x\" }\n"), 2);
        assert_eq!(told("[alias]\ntest = \"run --package evil\"\n"), 1);
    }

    #[test]
    fn a_crate_without_the_lints_is_found() {
        assert_eq!(found("[package]\nname = \"maia-git\"\n").len(), 1);
    }

    #[test]
    fn packages_from_elsewhere_are_found() {
        let mut problems = Vec::new();
        lock(
            "[[package]]\nname = \"a\"\nsource = \"git+https://example.org/a\"\n\
             [[package]]\nname = \"b\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\
             [[package]]\nname = \"maia\"\n",
            &mut problems,
        );
        assert_eq!(problems.len(), 2, "{problems:?}");
    }
}
