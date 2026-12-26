//! What must never be published: keys, people's data, and characters that hide what a line does.

use super::lines;

/// How keys and private links begin. In two parts, so that this file does not find itself.
const BEGINNINGS: [(&str, &str, &str); 9] = [
    ("ghp", "_", "a GitHub token"),
    ("gho", "_", "a GitHub token"),
    ("ghs", "_", "a GitHub token"),
    ("github", "_pat_", "a GitHub token"),
    ("sk-", "ant-", "a key of a service"),
    ("AK", "IA", "a key of a service"),
    ("xo", "xb-", "a key of a service"),
    ("claude.ai/code", "/session", "a link to a private session"),
    ("chatgpt.com", "/c/", "a link to a private session"),
];

/// Folders below `/home` in examples and tests, which are nobody's.
const NOBODY: [&str; 10] = [
    "ada",
    "ana",
    "ann",
    "jens",
    "nobody",
    "someone",
    "user",
    "you",
    "me",
    "linuxbrew",
];

/// Looks for all of it.
pub(super) fn check(path: &str, text: &str, problems: &mut Vec<String>) {
    for (number, line) in lines(text) {
        for (first, rest, what) in BEGINNINGS {
            let found = line.split(first).skip(1).any(|after| {
                let after = after.strip_prefix(rest);
                // A key is long; the bare word may be spoken of.
                after.is_some_and(|after| what != "a GitHub token" || starts_like_key(after))
            });
            if found {
                problems.push(format!("line {number}: {what}"));
            }
        }
        if is_private_key(line) {
            problems.push(format!("line {number}: a private key"));
        }
        if let Some(letter) = hidden(line) {
            let code = u32::from(letter);
            problems.push(format!("line {number}: the hidden character U+{code:04X}"));
        }
        if let Some(name) = home_of_someone(line) {
            problems.push(format!("line {number}: the home folder of {name}"));
        }
        // Authors of packages and licences are named on purpose.
        let is_notice = path.starts_with("assets/") || path.contains("LICENSE");
        if !is_notice && let Some(address) = address(line) {
            problems.push(format!("line {number}: the address {address}"));
        }
    }
}

fn starts_like_key(after: &str) -> bool {
    after
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .count()
        >= 16
}

/// The first line of a private key, whatever kind of key it is and which program wrote it.
fn is_private_key(line: &str) -> bool {
    let kinds = line.split("-----BEGIN ").skip(1);
    let mut kinds = kinds.filter_map(|after| after.split("-----").next());
    kinds.any(|kind| kind.contains("PRIVATE KEY"))
}

/// The first character of `line` that nobody sees. The one that asks for a picture in colours is
/// fine behind a sign that has one, and only there: a row of such characters can hold any text.
fn hidden(line: &str) -> Option<char> {
    let mut before = ' ';
    line.chars().find(|&letter| {
        let is_sign = matches!(before, '#' | '*' | '0'..='9' | '\u{a9}' | '\u{ae}')
            || matches!(before, '\u{203c}'..='\u{3299}' | '\u{1f000}'..='\u{1faff}');
        before = letter;
        is_hidden(letter) && !(letter == '\u{fe0f}' && is_sign)
    })
}

/// Characters that are not seen, or that turn the order of a line round. In code they make it
/// say something else than what is run; a test writes them as escapes.
fn is_hidden(letter: char) -> bool {
    matches!(letter,
        '\u{0}'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{ad}'
        | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0000}'..='\u{e0fff}')
}

/// Whose home folder is named in `line`, unless it is an example's.
fn home_of_someone(line: &str) -> Option<&str> {
    line.split("/home/").skip(1).find_map(|after| {
        let end = after.find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '-');
        let name = after
            .get(..end.unwrap_or(after.len()))
            .filter(|name| !name.is_empty())?;
        (name.len() > 1 && !NOBODY.contains(&name)).then_some(name)
    })
}

/// An e-mail address in `line` that could be someone's.
fn address(line: &str) -> Option<&str> {
    line.split(|letter: char| !letter.is_ascii_alphanumeric() && !"@.+-_".contains(letter))
        .map(|word| word.trim_matches('.'))
        .find(|word| {
            let Some((name, host)) = word.split_once('@') else {
                return false;
            };
            let ending = host.rsplit('.').next().unwrap_or_default();
            let is_address = !name.is_empty()
                && host.contains('.')
                && ending.len() >= 2
                && ending.bytes().all(|byte| byte.is_ascii_alphabetic());
            let host = host.to_ascii_lowercase();
            let is_nobody = host.contains("example.")
                || matches!(ending.to_ascii_lowercase().as_str(), "invalid" | "test")
                || host.contains("noreply")
                || name == "noreply"
                || matches!(name, "git" | "password");
            is_address && !is_nobody && !is_unit(ending)
        })
}

/// Names of files that look like hosts: `icon@2x.png`, `getty@tty1.service`.
fn is_unit(ending: &str) -> bool {
    matches!(
        ending,
        "png" | "svg" | "service" | "webp" | "jpg" | "socket"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<String> {
        let mut problems = Vec::new();
        check("src/x.rs", text, &mut problems);
        problems
    }

    #[test]
    fn keys_and_private_links_are_found() {
        let key = format!("token = \"{}_{}\"", "ghp", "a1".repeat(18));
        assert_eq!(found(&key).len(), 1);
        assert_eq!(
            found(&format!("https://claude.ai/code{}_01", "/session")).len(),
            1
        );
        for kind in ["", "RSA ", "EC ", "ENCRYPTED ", "OPENSSH "] {
            let line = format!("-----BEGIN {kind}{}-----", "PRIVATE KEY");
            assert_eq!(found(&line).len(), 1, "{line}");
        }
        let line = format!("-----BEGIN PGP {} BLOCK-----", "PRIVATE KEY");
        assert_eq!(found(&line).len(), 1);
        assert_eq!(found("-----BEGIN CERTIFICATE-----"), [] as [&str; 0]);
        assert_eq!(found("tokens begin with ghp_ or gho_"), [] as [&str; 0]);
    }

    #[test]
    fn characters_nobody_sees_are_found() {
        for hidden in [
            '\u{202e}',
            '\u{200b}',
            '\u{2066}',
            '\u{feff}',
            '\u{e0041}',
            '\u{1b}',
            '\u{61c}',
            '\u{3164}',
            '\u{fe00}',
            '\u{fe0f}',
            '\u{2028}',
            '\u{e0100}',
            '\u{e01ef}',
        ] {
            assert_eq!(found(&format!("let a{hidden} = 1;")).len(), 1, "{hidden:?}");
        }
        assert_eq!(
            found("tabs\tand ümlaute, “quotes” and سلام are seen"),
            [] as [&str; 0]
        );
        assert_eq!(found("a heart \u{2764}\u{fe0f}"), [] as [&str; 0]);
        assert_eq!(found("a heart \u{2764}\u{fe0f}\u{fe0f}").len(), 1);
    }

    #[test]
    fn people_are_found_and_examples_are_not() {
        assert_eq!(found(concat!("cd /home/", "marlene/src")).len(), 1);
        assert_eq!(found("cd /home/ada/src and /home/<name>"), [] as [&str; 0]);
        assert_eq!(found(concat!("write to marlene.k", "@mail.org")).len(), 1);
        for fine in [
            "ada@example.org",
            "git@github.com:a/b",
            "icon@2x.png",
            "a@b",
            "@media x",
        ] {
            assert!(found(fine).is_empty(), "{fine}");
        }
    }
}
