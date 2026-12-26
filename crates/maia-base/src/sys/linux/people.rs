use std::path::Path;

/// The most read of a list; one of a big network might be long, and is not read whole then.
const MOST: u64 = 4 << 20;

pub(crate) fn users() -> Vec<(u32, String)> {
    read(Path::new("/etc/passwd"))
}

pub(crate) fn groups() -> Vec<(u32, String)> {
    read(Path::new("/etc/group"))
}

/// Names and their numbers, from a file as `/etc/passwd` is.
fn read(file: &Path) -> Vec<(u32, String)> {
    let bytes = crate::files::read_start(file, MOST).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let one = |line: &str| {
        let mut parts = line.split(':');
        let name = parts.next().filter(|name| !name.is_empty())?;
        Some((parts.nth(1)?.parse().ok()?, name.to_owned()))
    };
    text.lines().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_that_make_no_sense_are_passed_over() {
        let file = std::env::temp_dir().join(format!("maia-people-{}", std::process::id()));
        std::fs::write(
            &file,
            "root:x:0:0::/root:/bin/sh\n\n:x:4\nbad\nann:x:1000:1000\nx:y:z\n",
        )
        .unwrap();
        let list = read(&file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(list, [(0, "root".into()), (1000, "ann".into())]);
    }
}
