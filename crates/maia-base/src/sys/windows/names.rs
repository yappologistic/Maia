//! What a file cannot be called on Windows.

/// Signs that mean something in a path.
const SIGNS: [char; 8] = ['<', '>', ':', '"', '\\', '|', '?', '*'];

/// Names of devices, also with something after a dot. A number follows the last two.
const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
const NUMBERED: [&str; 2] = ["COM", "LPT"];

/// Whether `name` is longer than a disk takes.
pub(crate) fn is_too_long(name: &str) -> bool {
    const LONGEST: usize = 255;
    name.encode_utf16().count() > LONGEST
}

/// What this system has against `name` besides what every other has.
pub(crate) fn wrong(name: &str) -> Option<&'static str> {
    if name.contains(SIGNS) || name.contains(|letter: char| letter.is_ascii_control()) {
        return Some("A name on Windows cannot have any of < > : \" \\ | ? * in it");
    }
    if name.ends_with(['.', ' ']) {
        return Some("A name on Windows cannot end with a dot or a space");
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let is_numbered = |device: &&str| {
        let number = stem.strip_prefix(*device);
        number.is_some_and(|number| matches!(number.as_bytes(), [b'1'..=b'9']))
    };
    (DEVICES.contains(&stem.as_str()) || NUMBERED.iter().any(is_numbered))
        .then_some("Windows keeps this name for a device")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_the_system_keeps_or_cannot_store_are_refused() {
        for name in [
            "a:b",
            "what?",
            "a\\b",
            "tab\there",
            "end.",
            "end ",
            "con",
            "NUL.txt",
            "Com1",
            "lpt9.log",
        ] {
            assert!(wrong(name).is_some(), "{name}");
        }
        for name in [
            "console", "com", "com10", "COM0", "a.b", ".hidden", "nul e", "über",
        ] {
            assert_eq!(wrong(name), None, "{name}");
        }
    }
}
