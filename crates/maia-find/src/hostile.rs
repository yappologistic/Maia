//! What must hold for every manifest, ignore file and pattern, whoever wrote it.

use std::sync::mpsc;
use std::time::Duration;

use maia_testkit::{Dice, cases};
use regex_lite::Regex;

use crate::code::{Matcher, hits_in, todo_tag};
use crate::pattern::Pattern;
use crate::rules::{FileFilter, Glob, Rules};
use crate::tasks::detect;
use crate::testing::Tree;

/// Fails when `work` is not done in `most` seconds, on a thread with the stack of a worker.
fn within<T: Send + 'static>(
    most: u64,
    what: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (done, waits) = mpsc::channel();
    maia_base::work::start("hostile", move || _ = done.send(work())).unwrap();
    waits
        .recv_timeout(Duration::from_secs(most))
        .unwrap_or_else(|why| panic!("{what}: {why}"))
}

const MANIFESTS: [(&str, &str); 8] = [
    (
        "package.json",
        r#"{"packageManager": "pnpm@9", "scripts": {"a": "b --c", "é": ["x", 1], "-d": {"command": "y"}}}"#,
    ),
    (
        "deno.jsonc",
        "{ // why\n \"tasks\": {\"a\": \"b // no\", /* x */ \"c\": \"d\\\"\"},}",
    ),
    (
        "Cargo.toml",
        "[package]\nname = \"a\"\n[[bin]]\nname = 'b'\n[[example]]\nname=\"\\u00e9\"\n[workspace]\nmembers = [\"x/*\", # y\n \"z\"]\n[alias]\n",
    ),
    (
        "justfile",
        "set x := y\n# told\n[private]\n@a b='c:d' *e: f\n\tg\nh:\n",
    ),
    (
        "Makefile",
        "A := b\n# told\nall: x ## more\n\ty\n.PHONY: all é\n%.o: %.c\n",
    ),
    (
        "pyproject.toml",
        "[project.scripts]\na = \"b:c\"\n[tool.poe.tasks]\nd = \"\"\"e\n f\"\"\"\ng = {cmd = \"h\"}\n",
    ),
    (
        "Taskfile.yml",
        "version: '3'\ntasks:\n  a:\n    desc: told\n    cmds:\n      - b\n  'c:d': e\n",
    ),
    (
        "composer.json",
        r#"{"scripts": {"a": "b", "c": ["d", "e"]}}"#,
    ),
];

#[test]
fn no_manifest_brings_the_list_of_tasks_down() {
    let tree = Tree::new();
    let folder = tree.folder("project");
    cases(150, |dice| {
        for (name, text) in MANIFESTS {
            tree.file(&format!("project/{name}"), dice.damaged(text.as_bytes()));
        }
        for group in detect(&folder, &folder) {
            for task in group.tasks {
                let is_option = task.name.starts_with('-');
                assert!(!is_option, "{} would be taken for an option", task.name);
                assert!(!task.command.is_empty() && !task.detail.contains('\n'));
            }
        }
    });
}

/// A text that nobody closed takes no longer than one that is.
#[test]
fn a_manifest_without_an_end_is_read_at_once() {
    let tree = Tree::new();
    let folder = tree.folder("project");
    for (name, start, line) in [
        ("pyproject.toml", "[project.scripts]\na = \"\"\"", "b\n"),
        ("pyproject.toml", "[project.scripts]\na = [", "b\n"),
        ("Cargo.toml", "[package]\nname = '''", "b\n"),
        ("Cargo.toml", "", "[[bin]]\nname = \"a\"\n"),
        ("package.json", "{\"scripts\": ", "["),
        ("deno.jsonc", "{\"tasks\": ", "{\"a\": /*"),
        ("Makefile", "", "a:"),
        ("justfile", "", "a '"),
        ("Taskfile.yml", "tasks:\n", "  a:\n"),
    ] {
        tree.file(
            &format!("project/{name}"),
            start.to_owned() + &line.repeat(300_000),
        );
        let at = folder.clone();
        within(20, name, move || drop(detect(&at, &at)));
        std::fs::remove_file(folder.join(name)).unwrap();
    }
}

/// Whether a glob fits, found by trying every way: slow, and plainly right.
fn fits(pattern: &[u8], text: &[u8], begins: bool) -> bool {
    let Some((&first, rest)) = pattern.split_first() else {
        return text.is_empty();
    };
    if first != b'*' {
        return text.split_first().is_some_and(|(&byte, after)| {
            (first == byte || first == b'?' && byte != b'/') && fits(rest, after, first == b'/')
        });
    }
    let stars = pattern.iter().take_while(|&&byte| byte == b'*').count();
    let after = &pattern[stars..];
    if stars > 1 && begins && after.is_empty() {
        return true;
    }
    if let (true, true, [b'/', after @ ..]) = (stars > 1, begins, after) {
        let folders = text.iter().enumerate().filter(|(_, byte)| **byte == b'/');
        let starts = std::iter::once(0).chain(folders.map(|(at, _)| at + 1));
        return starts.into_iter().any(|at| fits(after, &text[at..], true));
    }
    let most = text.iter().take_while(|&&byte| byte != b'/').count();
    (0..=most).any(|taken| fits(after, &text[taken..], false))
}

#[test]
fn a_glob_fits_what_trying_every_way_says() {
    cases(500, |dice| {
        let any =
            |dice: &mut Dice, these: &[u8], most| dice.several(most, |dice| *dice.one_of(these));
        for _ in 0..20 {
            let pattern = any(dice, b"ab/**?*", 9);
            let text = any(dice, b"aab/", 9);
            assert_eq!(
                Glob::new(&pattern).matches(&text),
                fits(&pattern, &text, true),
                "{} on {}",
                String::from_utf8_lossy(&pattern),
                String::from_utf8_lossy(&text)
            );
        }
    });
}

#[test]
fn no_pattern_takes_long_or_brings_anything_down() {
    let stars = "*a".repeat(5000);
    let name = "a".repeat(50_000);
    within(20, "stars", move || {
        _ = Glob::new(format!("**/{stars}b/**/c").as_bytes()).matches(name.as_bytes());
        _ = Pattern::new(&format!("{stars}b")).map(|pattern| pattern.matches(&name));
        _ = Pattern::new(&"{a,b}".repeat(20_000));
        _ = Pattern::new(&"{".repeat(100_000));
    });
    let sample = "# no\n!/a/**/b\\ \n[a-z!]/*.o\r\n**/x[]-]/\n{a,b}?*.[!c]\n";
    cases(300, |dice| {
        let text = dice.damaged(sample.as_bytes());
        let path = dice.text(12);
        _ = Rules::parse(&text).decide(path.as_bytes(), dice.once_in(2));
        let typed = String::from_utf8_lossy(&text);
        _ = FileFilter::parse(&typed).accepts(path.as_bytes(), path.as_bytes());
        for line in typed.lines() {
            _ = Pattern::new(line).map(|pattern| pattern.matches(&path));
        }
    });
}

/// The search looks only at lines that can have a match. It must find what reading all does.
#[test]
fn an_expression_finds_what_it_finds_without_short_cuts() {
    const PARTS: [&str; 26] = [
        "ab", "a", "B", "é", " ", "\\b", "\\w+", "[a-c]", "[^a]", ".", ".*", "a*", "b?", "(ab)?",
        "(?:a|b)", "|", "^", "$", "\\n", "\\s", "a{2}", "(b){0,1}", "\\.", "(?i)", "x{0}", "(a|)",
    ];
    cases(500, |dice| {
        let pattern = dice.several(5, |dice| *dice.one_of(&PARTS)).concat();
        let (case, word) = (dice.once_in(2), dice.once_in(4));
        let words = dice.several(12, |dice| {
            *dice.one_of(&[
                "ab", "aab", "B", "é", "É", " ", "\n", "x.", "\r\n", "Ab", "漢",
            ])
        });
        let text = words.concat();
        let Ok(matcher) = Matcher::new(&pattern, case, word, true) else {
            return;
        };
        let flags = if case { "(?m)" } else { "(?mi)" };
        let whole = if word {
            format!(r"{flags}\b(?:{pattern})\b")
        } else {
            format!("{flags}{pattern}")
        };
        let plain: Vec<_> = Regex::new(&whole)
            .unwrap()
            .find_iter(&text)
            .filter(|found| !found.is_empty())
            .map(|found| (found.start(), found.end()))
            .collect();
        let mut found = Vec::new();
        matcher.find(&text, &mut found);
        assert_eq!(found, plain, "{pattern:?} in {text:?}");
        if !plain.is_empty() {
            assert!(
                matcher.may_match(text.as_bytes()),
                "{pattern:?} in {text:?}"
            );
        }
        for hit in hits_in(&text, &matcher, None, 50).0 {
            for (from, to) in hit.spans {
                assert!(hit.text.get(from..to).is_some(), "{pattern:?} in {text:?}");
            }
        }
        _ = todo_tag(&text);
    });
}
