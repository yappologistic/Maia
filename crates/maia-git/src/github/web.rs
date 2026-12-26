//! One question over the web, asked with curl.

use std::time::Duration;

use maia_base::tool::Tools;
use maia_base::work::Cancel;

/// What came back.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Reply {
    /// The whole answer.
    Found(Vec<u8>),
    /// An answer with another status than 200.
    Status(u16),
    /// None: no network, too slow, too large, no curl.
    Nothing,
}

/// Fetches an https address, at most `most` bytes. Nothing of the person's goes along: no
/// settings, no passwords, no cookies.
pub(super) fn get(tools: &Tools, address: &str, most: usize, cancel: &Cancel) -> Reply {
    if !address.starts_with("https://") {
        return Reply::Nothing;
    }
    let Ok(tool) = tools.tool("curl") else {
        return Reply::Nothing;
    };
    // -q has to be the first, or the person's own settings are read before it.
    let tool = tool
        .args(["-q", "--silent", "--location", "--max-redirs", "5"])
        .args(["--proto", "=https", "--proto-redir", "=https", "--globoff"])
        .args(["--connect-timeout", "5", "--max-time", "10"])
        .args(["--user-agent", "Maia", "--max-filesize"])
        .arg(most.to_string())
        .args(["--write-out", "\n%{http_code}"]);
    let tool = if address.starts_with("https://api.github.com/") {
        tool.args(["--header", "Accept: application/vnd.github+json"])
    } else {
        tool
    };
    let answer = tool
        .args(["--url", address])
        .timeout(Duration::from_secs(12))
        .most_output(most + 16)
        .cancel(cancel)
        .run();
    answer.map_or(Reply::Nothing, |answer| read(answer.out))
}

/// The answer, whose last line is its status.
fn read(mut out: Vec<u8>) -> Reply {
    let Some(end) = memchr::memrchr(b'\n', &out) else {
        return Reply::Nothing;
    };
    let status = out.get(end + 1..).unwrap_or_default();
    match std::str::from_utf8(status).map(str::parse) {
        Ok(Ok(200)) => {
            out.truncate(end);
            Reply::Found(out)
        }
        Ok(Ok(status)) if status > 0 => Reply::Status(status),
        _ => Reply::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Fixture;

    #[test]
    fn the_status_is_split_from_the_answer() {
        let picture = b"\x89PNG\n\0data".to_vec();
        assert_eq!(
            read(b"\x89PNG\n\0data\n200".to_vec()),
            Reply::Found(picture)
        );
        assert_eq!(
            read(b"{\"message\":\"rate\"}\n403".to_vec()),
            Reply::Status(403)
        );
        for nothing in ["\n000", "", "cut short", "cut\nshort"] {
            assert_eq!(read(nothing.into()), Reply::Nothing, "{nothing}");
        }
    }

    #[test]
    fn nothing_of_the_persons_goes_along() {
        let at = Fixture::new();
        let asked = at.outside("asked");
        let script = format!(
            "printf '%s\\n' \"$@\" > '{}'; printf 'x\\n200'",
            crate::paths::text(&asked)
        );
        at.program("curl", &script);
        let get = |address| get(&at.tools(), address, 1 << 20, &Cancel::new());
        let address = "https://api.github.com/x?a=[1-9]";
        assert_eq!(get(address), Reply::Found(b"x".to_vec()));
        let told = std::fs::read_to_string(&asked).unwrap();
        let told: Vec<&str> = told.lines().collect();
        assert_eq!((told[0], told.last()), ("-q", Some(&address)));
        for needed in ["=https", "--globoff", "1048576", "--max-time"] {
            assert!(told.contains(&needed), "{needed}");
        }
        std::fs::remove_file(&asked).unwrap();
        assert_eq!(get("http://api.github.com/x"), Reply::Nothing);
        assert!(!asked.exists());
    }
}
