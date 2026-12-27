//! Lines of code in one file.

use memchr::memmem;

use crate::language::Comments;

/// Lines with code on them: neither blank nor only a comment.
///
/// A comment that opens after code on its line is not followed: the same characters in a string
/// (`"src/*"`) would hide everything below.
pub(super) fn of(text: &[u8], marks: Comments) -> u64 {
    let mut count = 0;
    let mut is_inside = false;
    let mut rest = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    while !rest.is_empty() {
        let end = memchr::memchr(b'\n', rest).unwrap_or(rest.len());
        let (line, after) = rest.split_at(end);
        rest = after.get(1..).unwrap_or_default();
        count += u64::from(has_code(line.trim_ascii(), marks, &mut is_inside));
    }
    count
}

fn has_code(mut line: &[u8], marks: Comments, is_inside: &mut bool) -> bool {
    loop {
        if *is_inside {
            let Some((_, close)) = marks.block else {
                return false;
            };
            let Some(at) = memmem::find(line, close.as_bytes()) else {
                return false;
            };
            *is_inside = false;
            line = after(line, at + close.len());
        }
        // Before the line comments: in Lua the one starts with the other.
        match marks.block {
            Some((open, _)) if line.starts_with(open.as_bytes()) => {
                *is_inside = true;
                line = after(line, open.len());
            }
            _ => {
                let is_comment = |mark: &&str| line.starts_with(mark.as_bytes());
                return !line.is_empty() && !marks.line.iter().any(is_comment);
            }
        }
    }
}

fn after(line: &[u8], at: usize) -> &[u8] {
    line.get(at..).unwrap_or_default().trim_ascii_start()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::comments;

    #[test]
    fn blank_lines_and_comments_are_no_code() {
        let count = |language, text: &str| of(text.as_bytes(), comments(language));
        let rust = "fn a() {}\n\n// note\n   \n/* one\n two */ let x = 1;\nlet s = \"src/*\";\nlet t = 2;\n";
        assert_eq!(count("rust", rust), 4);
        let rust = "/* a */ /* b */\n/*\n*/\ncode /* trailing\nmore\n";
        assert_eq!(count("rust", rust), 2);
        assert_eq!(count("rust", "/*/ still inside\n*/\r\nx"), 1);
        assert_eq!(count("python", "# py\nx = 1  # note\n\n"), 1);
        assert_eq!(
            count("lua", "--[[ a\nb\n]]\n-- c\nx = 1\n--[[ d ]] y = 2"),
            2
        );
        assert_eq!(count("none", "a\n# b"), 2);
        assert_eq!(count("rust", ""), 0);
    }
}
