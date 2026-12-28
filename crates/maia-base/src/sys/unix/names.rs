use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

/// What the name of a variable begins with.
pub(crate) const VARIABLE: char = '$';

/// Whether a name can have a double quote in it.
pub(crate) const QUOTES_IN_NAMES: bool = true;

/// What a word of a shell is in quotes for.
pub(crate) const SPEAKS: &str = "'\"$`\\!*?&;|<>()[]{}#~";

pub(crate) fn quote(path: &str) -> String {
    crate::names::shell_word(path)
}

/// Whether `typed` begins with a drive. There is one tree here for all of them.
pub(crate) fn begins_drive(_: &str) -> bool {
    false
}

/// `path` with every part of it written, as it is already.
pub(crate) fn whole(path: PathBuf) -> PathBuf {
    path
}

/// `text` with the variables that it names, as `$NAME`, replaced by what they hold.
pub(crate) fn expand(text: &str) -> OsString {
    let mut pieces = text.split('$');
    let mut out = OsString::from(pieces.next().unwrap_or_default());
    for piece in pieces {
        let end = piece
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(piece.len());
        let (name, after) = piece.split_at(end);
        match env::var_os(name) {
            Some(value) if !name.is_empty() => out.push(value),
            _ => {
                out.push("$");
                out.push(name);
            }
        }
        out.push(after);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::expand;
    use crate::names::path_word;

    #[test]
    fn a_path_is_quoted_when_a_shell_would_read_something_in_it() {
        assert_eq!(path_word("/srv/a-b_c.txt"), "/srv/a-b_c.txt");
        assert_eq!(path_word("/a b"), "'/a b'");
        assert_eq!(path_word("/it's $5"), r"'/it'\''s $5'");
        assert_eq!(path_word(r"/x\'; ls"), r"'/x'\\''\''; ls'");
        assert_eq!(path_word("/new\nline"), "'/new\nline'");
    }

    #[test]
    fn names_that_are_known_are_replaced() {
        let home = std::env::var("HOME").unwrap();
        assert_eq!(expand("$HOME/x"), format!("{home}/x").as_str());
        assert_eq!(
            expand("/a/$NOT_A_NAME_ANYONE_SET/b"),
            "/a/$NOT_A_NAME_ANYONE_SET/b"
        );
    }
}
