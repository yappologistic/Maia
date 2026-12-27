use std::ffi::OsString;
use std::path::PathBuf;

/// The person's shell, as `$SHELL` names it; `/bin/sh` when that is not a full path.
pub(super) fn named(variable: Option<OsString>) -> PathBuf {
    let named = variable
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    named.unwrap_or_else(|| "/bin/sh".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_that_is_no_path_is_not_run() {
        let path = |variable: Option<&str>| named(variable.map(OsString::from));
        assert_eq!(path(Some("/usr/bin/fish")), PathBuf::from("/usr/bin/fish"));
        assert_eq!(
            [path(None), path(Some("")), path(Some("zsh"))],
            ["/bin/sh"; 3].map(PathBuf::from)
        );
    }
}
