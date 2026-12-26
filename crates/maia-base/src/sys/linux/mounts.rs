use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

/// Where something is mounted.
pub(crate) fn points() -> Vec<PathBuf> {
    let list = crate::files::read_start(Path::new("/proc/self/mountinfo"), 16 << 20);
    let list = list.unwrap_or_default();
    let lines = list.split(|&byte| byte == b'\n');
    let points = lines.filter_map(|line| line.split(|&byte| byte == b' ').nth(4));
    points
        .map(|point| OsString::from_vec(plain(point)).into())
        .collect()
}

/// A path as the kernel lists it, where a space is written "\040".
fn plain(listed: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(listed.len());
    let mut rest = listed;
    while let Some((&byte, after)) = rest.split_first() {
        let digits = after.get(..3).filter(|_| byte == b'\\');
        let code = digits
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        plain.push(code.unwrap_or(byte));
        rest = code.and_then(|_| after.get(3..)).unwrap_or(after);
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::mounted_within;

    #[test]
    fn what_is_mounted_below_a_folder_is_found() {
        assert_eq!(plain(b"/media/a\\040b\\134c\\9"), b"/media/a b\\c\\9");
        assert_eq!(mounted_within(Path::new("/proc")), Some("/proc".into()));
        let at = std::env::temp_dir().join(format!("maia-mounts-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        std::os::unix::fs::symlink("/", at.join("top")).unwrap();
        // Through a link to the folder above, but not through one that is itself meant.
        let proc = at.join("top/proc");
        assert_eq!(mounted_within(&proc), Some("/proc".into()));
        assert_eq!(mounted_within(&at.join("top")), None);
        assert_eq!(mounted_within(&at), None);
        std::fs::remove_dir_all(at).unwrap();
    }
}
