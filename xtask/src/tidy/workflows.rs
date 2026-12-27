//! Rules for what runs on GitHub, where a change could reach the keys of the repository.

use super::lines;

/// Whether the file at `path` tells GitHub what to run: a workflow, or an action of our own.
pub(super) fn is_one(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    is_workflow(path) || matches!(name, "action.yml" | "action.yaml")
}

fn is_workflow(path: &str) -> bool {
    path.starts_with(".github/workflows/")
}

pub(super) fn check(path: &str, text: &str, problems: &mut Vec<String>) {
    if is_workflow(path) && !text.lines().any(|line| line.starts_with("permissions:")) {
        problems.push("it does not say which permissions it needs".to_owned());
    }
    for (number, line) in lines(text) {
        // In a list, in brackets or as a key: the word has no other use, so it may not be spoken
        // of here either.
        if line.contains("pull_request_target") {
            problems.push(format!(
                "line {number}: this gives code from outside our permissions"
            ));
        }
        if line.contains("write-all") {
            problems.push(format!("line {number}: it asks for every permission"));
        }
        for action in actions(line) {
            let pinned = action.rsplit_once('@').is_some_and(|(_, at)| {
                at.len() == 40 && at.bytes().all(|byte| byte.is_ascii_hexdigit())
            });
            if !pinned && !action.starts_with("./") {
                problems.push(format!("line {number}: {action} is not pinned to a commit"));
            }
        }
    }
    outside_text(text, problems);
}

/// The actions that a line uses, wherever in it the key is: `- uses: a/b@c`, `{ uses: a/b@c }`,
/// `"uses" : a/b@c`.
fn actions(line: &str) -> impl Iterator<Item = &str> {
    let quotes = ['"', '\''];
    line.match_indices("uses").filter_map(move |(at, key)| {
        let (before, after) = (line.get(..at)?, line.get(at + key.len()..)?);
        let begins = |letter: char| letter.is_whitespace() || "{,\"'".contains(letter);
        if !before.chars().next_back().is_none_or(begins) {
            return None;
        }
        let value = after.trim_start_matches(quotes).trim_start();
        let value = value.strip_prefix(':')?.trim_start();
        let value = value.trim_start_matches(quotes);
        let ends = |letter: char| letter.is_whitespace() || "\"',}#".contains(letter);
        value.split(ends).next()
    })
}

/// Text from outside that is put into a script becomes part of it. So it goes through a variable
/// of the environment, whose name is in capitals, and nowhere else.
fn outside_text(text: &str, problems: &mut Vec<String>) {
    let mut rest = text;
    while let Some((_, after)) = rest.split_once("${{") {
        let at = text.len() - after.len();
        let inside = after.split_once("}}").map_or(after, |(inside, _)| inside);
        rest = after;
        let Some(source) = from_outside(inside) else {
            continue;
        };
        let before = text.get(..at).unwrap_or_default();
        let line = before.rsplit('\n').next().unwrap_or_default();
        let is_safe = line
            .trim_start()
            .trim_start_matches("- ")
            .split_once(':')
            .is_some_and(|(key, value)| {
                key.bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte == b'_')
                    && value.trim() == "${{"
            });
        if !is_safe {
            let number = before.lines().count();
            problems.push(format!(
                "line {number}: {source} goes through an environment variable"
            ));
        }
    }
}

/// What in an expression people from outside can write: all that an event says but for its
/// numbers, and the name of their branch. Capitals and blanks make no difference to GitHub, nor
/// does `github['event']`.
fn from_outside(expression: &str) -> Option<String> {
    let plain: String = expression
        .replace("['", ".")
        .replace("']", "")
        .chars()
        .filter(|letter| !letter.is_whitespace())
        .map(|letter| letter.to_ascii_lowercase())
        .collect();
    let mut found = plain.match_indices("github").filter_map(|(at, _)| {
        let before = plain.get(..at)?.chars().next_back();
        if before.is_some_and(|letter| letter.is_ascii_alphanumeric() || "._-/'".contains(letter)) {
            return None;
        }
        let is_part = |letter: char| letter.is_ascii_alphanumeric() || "._-*".contains(letter);
        let name = plain.get(at..)?;
        let end = name.find(|letter| !is_part(letter)).unwrap_or(name.len());
        let name = name.get(..end)?;
        let is_number = [".number", ".id", ".sha"]
            .iter()
            .any(|end| name.ends_with(end));
        let is_theirs = name == "github"
            || name == "github.head_ref"
            || name == "github.event"
            || name.starts_with("github.event.") && !is_number;
        is_theirs.then(|| name.to_owned())
    });
    found.next()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(steps: &str) -> usize {
        let mut problems = Vec::new();
        check(
            ".github/workflows/a.yml",
            &format!("permissions:\n  contents: read\n{steps}"),
            &mut problems,
        );
        problems.len()
    }

    #[test]
    fn actions_are_pinned_to_a_commit() {
        assert_eq!(found("- uses: actions/checkout@v5"), 1);
        assert_eq!(
            found(&format!(
                "- uses: actions/checkout@{} # v5",
                "a1".repeat(20)
            )),
            0
        );
        for hidden in [
            "- { name: x, uses: evil/x@v1 }",
            "- {uses: evil/x@v1}",
            "- \"uses\" : 'evil/x@v1'",
            "- uses:\n    evil/x@v1",
        ] {
            assert_eq!(found(hidden), 1, "{hidden}");
        }
        assert_eq!(found("- uses: ./.github/actions/ours\n# it reuses: a"), 0);
    }

    #[test]
    fn an_action_of_our_own_is_looked_at_too() {
        assert!(is_one(".github/actions/ours/action.yml") && is_one("tools/action.yaml"));
        assert!(!is_one(".github/dependabot.yml"));
        let mut problems = Vec::new();
        let text = "runs:\n  steps:\n    - uses: evil/x@v1\n";
        check(".github/actions/ours/action.yml", text, &mut problems);
        assert_eq!(problems.len(), 1, "{problems:?}");
    }

    #[test]
    fn more_rights_than_needed_are_found() {
        assert_eq!(found("jobs:\n  a:\n    permissions: write-all"), 1);
        assert_eq!(found("on: [push, pull_request_target]"), 1);
        assert_eq!(found("on: [push, pull_request]"), 0);
    }

    #[test]
    fn text_from_outside_never_becomes_a_script() {
        assert_eq!(found("run: echo ${{ github.event.issue.title }}"), 1);
        assert_eq!(found("TITLE: ${{ github.event.issue.title }}"), 0);
        for source in [
            "github.event.review.body",
            "github.event.head_commit.message",
            "github.event.commits[0].message",
            "github.event.pages.*.page_name",
            "GitHub . Event['issue'].title",
            "github['event'].issue.title",
            "github.head_ref",
            "toJSON(github.event)",
            "toJSON( github )",
            "github.event.number || github.event.issue.body",
            "\n    github.event.issue.body\n   ",
        ] {
            assert_eq!(
                found(&format!("run: echo ${{{{ {source} }}}}")),
                1,
                "{source}"
            );
        }
        for fine in [
            "github.event.pull_request.number",
            "github.event.pull_request.head.sha",
            "github.ref_name",
            "github.token",
            "matrix.github",
        ] {
            assert_eq!(found(&format!("run: echo ${{{{ {fine} }}}}")), 0, "{fine}");
        }
        assert_eq!(found("pull_request_target:"), 1);
    }
}
