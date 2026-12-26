use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

/// What the name of a variable begins with.
pub(crate) const VARIABLE: char = '$';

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
