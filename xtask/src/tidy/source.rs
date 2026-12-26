//! Rules for Rust files.

use std::ops::RangeInclusive;

use super::lines;

/// Lines a file may have, its tests left out. A longer one holds more than one idea.
const LONGEST: usize = 800;

/// Words that may stand only in some files: the word, where, and why.
const PLACES: [(&str, &[&str], &str); 9] = [
    (
        "unsafe {",
        &["crates/maia-base/src/sys/"],
        "unsafe code lives in maia-base/src/sys",
    ),
    (
        "unsafe fn",
        &["crates/maia-base/src/sys/"],
        "unsafe code lives in maia-base/src/sys",
    ),
    (
        "Command::new(",
        &[
            "crates/maia-base/src/tool.rs",
            "crates/maia-base/src/sys/",
            "crates/maia-testkit/src/sys/windows/runner.rs",
            "xtask/",
        ],
        "programs are started through maia_base::tool, which finds, limits and stops them",
    ),
    (
        "Color::srgb(",
        &["crates/maia-theme/", "crates/maia-ui/src/sign"],
        "colours live in maia-theme",
    ),
    (
        "Color::hex(",
        &["crates/maia-theme/", "crates/maia-ui/src/sign"],
        "colours live in maia-theme",
    ),
    (
        "#[allow(",
        &[],
        "use #[expect(lint, reason = \"...\")], which ends when it is not needed",
    ),
    (
        "#![allow(",
        &[],
        "use #[expect(lint, reason = \"...\")], which ends when it is not needed",
    ),
    ("#[ignore", &[], "a test that does not run proves nothing"),
    ("include!(", &[], "code is written out, not put together"),
];

/// What only one system has, or what asks which one it is.
const SYSTEMS: [&str; 10] = [
    "std::os::",
    "rustix::",
    "libc::",
    "windows::",
    "objc2",
    "target_os",
    "cfg(unix",
    "cfg(windows",
    "cfg!(unix",
    "cfg!(windows",
];

/// Crates that still have such code between the rest. None may join them.
const MIXED: [&str; 10] = [
    "crates/maia/",
    "crates/maia-config/",
    "crates/maia-desktop/",
    "crates/maia-find/",
    "crates/maia-fs/",
    "crates/maia-git/",
    "crates/maia-media/",
    "crates/maia-ops/",
    "crates/maia-term/",
    "crates/maia-text/",
];

/// Whether `path` may know the system: below a folder `sys`, which has one interface for all.
fn knows_the_system(path: &str) -> bool {
    path.contains("/src/sys/") || path.starts_with("xtask/") || path.ends_with("/src/sys.rs")
}

pub(super) fn check(path: &str, text: &str, problems: &mut Vec<String>) {
    let name = path.rsplit('/').next().unwrap_or(path);
    let folder = path.strip_suffix("/build.rs");
    if folder.is_some_and(|folder| !folder.contains("/src")) {
        problems.push("building runs no code of ours".to_owned());
    }
    // The rules are written down here.
    if path == "xtask/src/tidy/source.rs" {
        return;
    }
    let is_test = name == "tests.rs" || path.contains("/tests/");
    let tests = tests(text);
    let in_tests = |number: usize| tests.iter().any(|lines| lines.contains(&number));
    let code = lines(text).filter(|(number, _)| !in_tests(*number)).count();
    if !is_test && code > LONGEST {
        problems.push(format!(
            "it has more than {LONGEST} lines; give each idea a file"
        ));
    }
    let is_shared = !knows_the_system(path) && !MIXED.iter().any(|crate_| path.starts_with(crate_));
    for (number, line) in lines(text) {
        let said = line.trim_start();
        if said.starts_with("//") {
            for word in ["TODO", "FIXME", "XXX"] {
                if said.contains(&format!("{word}:")) {
                    problems.push(format!(
                        "line {number}: {word}: finish it, or open an issue"
                    ));
                }
            }
            continue;
        }
        if is_shared && !is_test && !in_tests(number) {
            for word in SYSTEMS.iter().filter(|word| line.contains(**word)) {
                problems.push(format!(
                    "line {number}: `{word}`: what differs between systems lives in a folder `sys`"
                ));
            }
        }
        for (word, places, why) in PLACES {
            // Tests may make programs and colours of their own, but not skip themselves.
            let is_free = (is_test || in_tests(number))
                && !word.starts_with('#')
                && !word.starts_with("unsafe");
            let is_place = places.iter().any(|place| path.starts_with(place));
            if line.contains(word) && !is_place && !is_free {
                problems.push(format!("line {number}: `{word}`: {why}"));
            }
        }
    }
    for (number, lint) in hidden_attributes(text) {
        problems.push(format!(
            "line {number}: `{lint}` within cfg_attr is as good as without"
        ));
    }
}

/// The lines of the modules that are for tests alone: from `mod tests {` to the brace that is as
/// far in, as rustfmt puts it. What follows is code again.
fn tests(text: &str) -> Vec<RangeInclusive<usize>> {
    let mut found = Vec::new();
    let mut is_marked = false;
    let mut open: Option<(usize, &str)> = None;
    for (number, line) in lines(text) {
        let said = line.trim();
        if let Some((from, margin)) = open {
            if line.strip_prefix(margin) == Some("}") {
                found.push(from..=number);
                open = None;
            }
        } else if said == "mod tests {" && is_marked {
            let margin = line.split("mod").next().unwrap_or_default();
            open = Some((number, margin));
        } else if said == "#[cfg(test)]" {
            is_marked = true;
        } else if !said.starts_with("#[") {
            is_marked = false;
        }
    }
    // Without an end it does not compile, and nothing of it is taken for a test.
    found
}

/// The attributes that switch off a test or a lint from within a `cfg_attr`, which may have its
/// condition and them on lines of their own.
fn hidden_attributes(text: &str) -> impl Iterator<Item = (usize, &'static str)> {
    text.match_indices("cfg_attr(").filter_map(|(at, begin)| {
        let after = text.get(at + begin.len()..)?;
        let mut depth = 1_usize;
        let end = after.find(|letter: char| {
            match letter {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            depth == 0
        });
        let inside = after.get(..end.unwrap_or(after.len()))?;
        let mut words = inside.split(|letter: char| !letter.is_alphanumeric() && letter != '_');
        let lint = words.find_map(|word| match word {
            "allow" => Some("allow"),
            "ignore" => Some("ignore"),
            _ => None,
        })?;
        Some((text.get(..at)?.matches('\n').count() + 1, lint))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str, text: &str) -> Vec<String> {
        let mut problems = Vec::new();
        check(path, text, &mut problems);
        problems
    }

    #[test]
    fn only_one_place_knows_the_system() {
        for code in [
            "use std::os::unix::fs::MetadataExt;",
            "#[cfg(windows)]",
            "if cfg!(unix) {",
            "#[cfg(target_os = \"macos\")]",
        ] {
            assert_eq!(
                found("crates/maia-base/src/files.rs", code).len(),
                1,
                "{code}"
            );
            let nothing = [] as [&str; 0];
            assert_eq!(found("crates/maia-base/src/sys/mod.rs", code), nothing);
            let test = format!("#[cfg(test)]\nmod tests {{\n{code}\n}}\n");
            assert_eq!(found("crates/maia-base/src/files.rs", &test), nothing);
        }
    }

    #[test]
    fn unsafe_code_and_programs_have_their_place() {
        let code = "fn a() { unsafe { b() } }\nlet c = Command::new(\"sh\");\n";
        assert_eq!(found("crates/maia/src/app.rs", code).len(), 2);
        assert_eq!(
            found("crates/maia-base/src/sys/mod.rs", "unsafe { b() }"),
            [] as [&str; 0]
        );
        assert_eq!(
            found("crates/maia-base/src/tool.rs", "Command::new(path)"),
            [] as [&str; 0]
        );
    }

    #[test]
    fn tests_cannot_be_switched_off() {
        assert_eq!(
            found("crates/maia/src/tests.rs", "#[test]\n#[ignore]\nfn a() {}").len(),
            1
        );
        assert_eq!(
            found(
                "crates/maia/src/a.rs",
                "mod tests {\n#[ignore = \"slow\"]\n}"
            )
            .len(),
            1
        );
    }

    #[test]
    fn long_files_are_found_but_their_tests_do_not_count() {
        let long = "let a = 1;\n".repeat(LONGEST + 1);
        assert_eq!(found("crates/maia/src/a.rs", &long).len(), 1);
        assert_eq!(found("crates/maia/src/a/tests.rs", &long), [] as [&str; 0]);
        assert_eq!(
            found(
                "crates/maia/src/a.rs",
                &format!("#[cfg(test)]\nmod tests {{\n{long}}}")
            ),
            [] as [&str; 0]
        );
    }

    #[test]
    fn code_behind_the_tests_is_code() {
        let colour = "fn a() {\n    Color::hex(1);\n}\n";
        let within = format!("#[cfg(test)]\nmod tests {{\n    {colour}}}\n");
        assert_eq!(found("crates/maia/src/a.rs", &within), [] as [&str; 0]);
        for hidden in [
            format!("{within}{colour}"),
            format!("#[cfg(test)]\nmod tests {{\n}}\n{colour}"),
            // One that is no test at all.
            format!("mod tests {{\n{colour}}}\n"),
        ] {
            assert_eq!(found("crates/maia/src/a.rs", &hidden).len(), 1, "{hidden}");
        }
    }

    #[test]
    fn a_condition_switches_nothing_off() {
        for hidden in [
            "#[cfg_attr(all(), ignore)]",
            "#[cfg_attr(all(), allow(dead_code))]",
            "#![cfg_attr(\n    not(test),\n    allow(\n        dead_code\n    )\n)]",
        ] {
            assert_eq!(
                found("crates/maia/src/a/tests.rs", hidden).len(),
                1,
                "{hidden}"
            );
        }
        let fine = "#![cfg_attr(test, expect(dead_code, reason = \"x\"))]\nfn allow() {}";
        assert_eq!(found("crates/maia/src/a.rs", fine), [] as [&str; 0]);
    }
}
