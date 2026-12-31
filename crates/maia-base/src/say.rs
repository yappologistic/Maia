//! Numbers and errors in words a person reads.

/// A size in thousands, as drives and downloads are labelled: a 4.7 GB film reads "4.7 GB".
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["KB", "MB", "GB", "TB", "PB", "EB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = "B";
    for next in UNITS {
        // 999.96 KB would round to "1000 KB": it is said in the next unit instead.
        if value < 999.5 {
            break;
        }
        value /= 1000.0;
        unit = next;
    }
    if value >= 100.0 {
        format!("{value:.0} {unit}")
    } else {
        format!("{value:.1} {unit}")
    }
}

/// "1 file", "2 files", "1,024 files".
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", number(n as u64), if n == 1 { one } else { many })
}

/// A whole number with its thousands apart: "12,345".
pub fn number(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// An error without what only a programmer reads: std ends its errors in " (os error 13)".
pub fn error(error: &impl ToString) -> String {
    let mut text = error.to_string();
    if let Some(at) = text.rfind(" (os error ")
        && text.ends_with(')')
    {
        text.truncate(at);
    }
    text
}

/// Why a folder cannot be read, and where the person changes that when it is the system that keeps
/// us out.
pub fn unread(error: &std::io::Error) -> String {
    crate::sys::folder::kept_out(error).map_or_else(|| self::error(error), str::to_owned)
}

/// Permission bits as `ls` writes them: "drwxr-xr-x".
pub fn mode(mode: u32, folder: bool) -> String {
    let mut out = String::with_capacity(10);
    out.push(if folder { 'd' } else { '-' });
    for shift in [6, 3, 0] {
        for (bit, letter) in [(4, 'r'), (2, 'w'), (1, 'x')] {
            out.push(if (mode >> shift) & bit == 0 {
                '-'
            } else {
                letter
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_round_into_the_next_unit() {
        for (bytes, said) in [
            (0, "0 B"),
            (999, "999 B"),
            (1000, "1.0 KB"),
            (4_700_000_000, "4.7 GB"),
            (999_960, "1.0 MB"),
            (123_456_789, "123 MB"),
            (u64::MAX, "18.4 EB"),
        ] {
            assert_eq!(size(bytes), said);
        }
    }

    #[test]
    fn counts_and_numbers() {
        assert_eq!(count(1, "file", "files"), "1 file");
        assert_eq!(count(1_234_567, "file", "files"), "1,234,567 files");
        assert_eq!(number(100), "100");
    }

    #[test]
    fn errors_lose_their_number_and_nothing_else() {
        let denied = std::io::Error::from_raw_os_error(13);
        let said = error(&denied);
        assert!(!said.is_empty() && denied.to_string() == format!("{said} (os error 13)"));
        assert_eq!(error(&"plain (words)"), "plain (words)");
    }

    #[test]
    fn whoever_the_system_keeps_out_learns_where_to_change_it() {
        // By the rights of the folder, and by what macOS asks the person about.
        let [rights, privacy] = [13, 1].map(std::io::Error::from_raw_os_error);
        assert_eq!(unread(&rights), error(&rights));
        let is_told = unread(&privacy).contains("System Settings > Privacy & Security");
        assert_eq!(is_told, cfg!(target_os = "macos"));
        assert!(is_told || unread(&privacy) == error(&privacy));
    }

    #[test]
    fn modes_read_as_in_a_listing() {
        assert_eq!(mode(0o40755, true), "drwxr-xr-x");
        assert_eq!(mode(0o100_640, false), "-rw-r-----");
    }
}
