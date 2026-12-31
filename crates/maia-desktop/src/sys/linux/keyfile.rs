//! Files of `[Group]` and `key=value` lines: application entries, lists of defaults, the
//! portal's routing, settings of desktops.

/// Every `key=value` line with its group, blanks around each taken off. Comments and lines
/// that are nothing are passed over.
pub(crate) fn entries(text: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let mut group = "";
    text.lines().filter_map(move |line| {
        let line = line.trim();
        if line.starts_with('#') {
            return None;
        }
        if let Some(name) = line.strip_prefix('[') {
            group = name.strip_suffix(']').unwrap_or_default();
            return None;
        }
        let (key, value) = line.split_once('=')?;
        Some((group, key.trim(), value.trim()))
    })
}

/// The value of `key` in `group`; of several, the last, as other readers have it.
pub(crate) fn get<'a>(text: &'a str, group: &str, key: &str) -> Option<&'a str> {
    let of = |(g, k, value): (&str, &str, &'a str)| (g == group && k == key).then_some(value);
    entries(text).filter_map(of).last()
}

/// `text` with `key` in `group` set to `value`, or taken out with `None`. Every other line
/// stays as it was.
pub(crate) fn set(text: &str, group: &str, key: &str, value: Option<&str>) -> String {
    let header = format!("[{group}]");
    let mut value = value.map(|value| format!("{key}={value}"));
    let mut lines: Vec<&str> = Vec::new();
    // After which line a new one goes: the group's last that says something.
    let mut last = None;
    let mut inside = false;
    let mut found = None;
    for line in text.lines() {
        let bare = line.trim();
        if bare.starts_with('[') {
            inside = bare == header;
        } else if inside && !bare.starts_with('#') && key_of(bare) == Some(key) {
            // Only the first place stays: with two, readers differ in which one counts.
            found.get_or_insert(lines.len());
            continue;
        }
        lines.push(line);
        if inside && !bare.is_empty() && !bare.starts_with('#') && found.is_none() {
            last = Some(lines.len());
        }
    }
    let new = value.take().unwrap_or_default();
    if !new.is_empty() {
        if let Some(at) = found.or(last) {
            lines.insert(at, &new);
        } else {
            if lines.last().is_some_and(|line| !line.trim().is_empty()) {
                lines.push("");
            }
            lines.extend([header.as_str(), &new]);
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

fn key_of(line: &str) -> Option<&str> {
    line.split_once('=').map(|(key, _)| key.trim())
}

/// The items of a list with `;` between them. A `\;` is part of an item.
pub(crate) fn list(value: &str) -> Vec<String> {
    let mut items = vec![String::new()];
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match (c, items.last_mut()) {
            (';', _) => items.push(String::new()),
            ('\\', Some(item)) => match chars.next() {
                Some(';') => item.push(';'),
                Some(other) => item.extend(['\\', other]),
                None => item.push('\\'),
            },
            (c, Some(item)) => item.push(c),
            (_, None) => {}
        }
    }
    let items = items.iter().map(|item| item.trim().to_owned());
    items.filter(|item| !item.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_is_changed_and_the_rest_kept() {
        let text = "# mine\n[a]\nx=1\n\n[b]\ny=2\n";
        assert_eq!(
            set(text, "a", "z", Some("3")),
            "# mine\n[a]\nx=1\nz=3\n\n[b]\ny=2\n"
        );
        assert_eq!(
            set(text, "a", "x", Some("3")),
            "# mine\n[a]\nx=3\n\n[b]\ny=2\n"
        );
        assert_eq!(set(text, "b", "y", None), "# mine\n[a]\nx=1\n\n[b]\n");
        assert_eq!(set(text, "b", "x", None), text);
        assert_eq!(set("", "a", "x", Some("1")), "[a]\nx=1\n");
        assert_eq!(
            set("[b]\ny=2", "a", "x", Some("1")),
            "[b]\ny=2\n\n[a]\nx=1\n"
        );
        assert_eq!(set("[a]\n", "a", "x", Some("1")), "[a]\nx=1\n");
    }

    #[test]
    fn of_two_lines_for_a_key_the_last_counts_and_one_is_left() {
        let text = "[a]\n x = 1\nw=0\nx=2\n";
        assert_eq!(get(text, "a", "x"), Some("2"));
        assert_eq!(set(text, "a", "x", Some("3")), "[a]\nx=3\nw=0\n");
        assert_eq!(set(text, "a", "x", None), "[a]\nw=0\n");
        assert_eq!(get("#[a]\nx=1\n[b\nx=2", "a", "x"), None);
    }

    #[test]
    fn lists_keep_an_escaped_semicolon() {
        assert_eq!(list("a;b\\;c; ;d;"), ["a", "b;c", "d"]);
        assert_eq!(list(";"), [] as [String; 0]);
    }

    #[test]
    fn whatever_the_file_says_only_what_is_set_changes() {
        const LINES: [&str; 14] = [
            "[a]", " [a] ", "[b]", "[a", "[]", "x=1", " x = 2", "x", "=", "#x=3", "y=2;", "[a]=x",
            "", "x=y=z",
        ];
        maia_testkit::cases(500, |dice| {
            let text = dice.several(9, |dice| *dice.one_of(&LINES)).join("\n");
            let others = |text: &str| -> Vec<String> {
                let lines = entries(text).filter(|(group, key, _)| (*group, *key) != ("a", "x"));
                lines.map(|line| format!("{line:?}")).collect()
            };
            for value in [Some("v;"), None] {
                let now = set(&text, "a", "x", value);
                assert_eq!(get(&now, "a", "x"), value, "of {text:?}");
                assert_eq!(others(&now), others(&text), "of {text:?}");
                assert_eq!(set(&now, "a", "x", value), now, "twice of {text:?}");
            }
        });
    }
}
