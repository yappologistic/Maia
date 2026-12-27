//! What becomes of a paste when the clipboard has no files: a picture copied in a browser or taken
//! by a screenshot tool becomes a picture file, copied text a text file, both named after the time.

use maia_base::time;

/// The kinds of picture to ask the clipboard for, best first, and the ending each gets. They are
/// taken as they are offered, so a photo keeps its quality.
pub const PICTURES: [(&str, &str); 6] = [
    ("image/png", "png"),
    ("image/jpeg", "jpg"),
    ("image/webp", "webp"),
    ("image/avif", "avif"),
    ("image/gif", "gif"),
    ("image/bmp", "bmp"),
];

/// The kinds of text to ask for when there is no picture.
pub const TEXTS: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

/// The name of the file for `bytes`, which the clipboard gave as `kind`, for a
/// [`Task::Paste`](crate::Task::Paste). `None` when there is nothing in them worth a file.
pub fn name(kind: &str, bytes: &[u8]) -> Option<String> {
    let picture = PICTURES.iter().find(|(known, _)| *known == kind);
    let ending = match picture {
        Some((_, ending)) => (!bytes.is_empty()).then_some(*ending),
        None => TEXTS
            .contains(&kind)
            .then(|| !bytes.iter().all(u8::is_ascii_whitespace))
            .and_then(|written| written.then_some("txt")),
    }?;
    let now = time::format(time::now(), "%Y-%m-%d %H.%M");
    Some(format!("Pasted {now}.{ending}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Fixture;
    use crate::job::Task;

    #[test]
    fn a_picture_or_text_becomes_a_file_named_after_the_time() {
        let named = |kind, bytes: &[u8]| name(kind, bytes).unwrap_or_default();
        let picture = named("image/jpeg", b"\xff\xd8");
        assert!(picture.starts_with("Pasted 20") && picture.contains(".jpg"));
        assert_eq!(picture.len(), "Pasted 2026-10-18 14.22.jpg".len());
        assert!(named("text/plain", b"hello").contains(".txt"));
        for (kind, bytes) in [
            ("image/png", &b""[..]),
            ("text/plain", b" \n"),
            ("x/y", b"x"),
        ] {
            assert_eq!(name(kind, bytes), None);
        }
    }

    #[test]
    fn a_paste_lands_beside_what_is_there() {
        let f = Fixture::new("paste");
        f.write("Pasted.txt", "there");
        let paste = |name: &str| {
            f.run(Task::Paste {
                into: f.root().into(),
                name: name.into(),
                bytes: b"new".as_slice().into(),
            })
        };
        let outcome = paste("Pasted.txt");
        assert_eq!(outcome.made, [f.path("Pasted (1).txt")]);
        assert_eq!(f.tree(), ["Pasted (1).txt: new", "Pasted.txt: there"]);
        assert!(outcome.record.is_some());
        assert_eq!(paste("a/b").problems.len(), 1);
    }
}
