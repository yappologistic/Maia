//! Which account an e-mail address belongs to, which repository a remote is, and where the
//! pictures are.

/// Pictures of authors are asked for at this size: twice the largest drawn at usual scales.
pub(super) const SIZE: u32 = 96;
const PICTURES: &str = "https://avatars.githubusercontent.com/";

/// Where a picture comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// Its address.
    Picture(String),
    /// The address of an answer about a commit, which names the picture of its author.
    Commit(String),
}

fn is_account(name: &str) -> bool {
    (1..=39).contains(&name.len())
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// The picture that one of GitHub's own addresses names: `ID+name@users.noreply.github.com` by
/// the account's number, `name@users.noreply.github.com` by its name.
fn of_own_address(email: &str) -> Option<String> {
    let (local, domain) = email.trim().rsplit_once('@')?;
    if !domain.eq_ignore_ascii_case("users.noreply.github.com") {
        return None;
    }
    match local.split_once('+') {
        Some((id, _)) => {
            let is_id = (1..=12).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
            is_id.then(|| format!("{PICTURES}u/{id}?s={SIZE}"))
        }
        None => is_account(local).then(|| format!("{PICTURES}{local}?s={SIZE}")),
    }
}

/// Whether the address alone says whose picture it is, so that nobody has to be asked.
pub(super) fn is_known(email: &str) -> bool {
    of_own_address(email).is_some()
}

/// The way to an author's picture: their address, else one of their commits in the repository
/// on github.com that it was made in, else none.
pub(super) fn source(email: &str, commit: &str, on: Option<&(String, String)>) -> Option<Source> {
    if let Some(picture) = of_own_address(email) {
        return Some(Source::Picture(picture));
    }
    let (owner, name) = on?;
    let is_hash = commit.len() >= 7 && commit.bytes().all(|byte| byte.is_ascii_hexdigit());
    // The list that starts at the commit has the same author, without the changed files, which
    // of a large commit are megabytes.
    (is_hash && email.contains('@')).then(|| {
        Source::Commit(format!(
            "https://api.github.com/repos/{owner}/{name}/commits?sha={commit}&per_page=1"
        ))
    })
}

/// A picture's address with the size to be drawn. Only GitHub's own host for pictures is
/// asked, whatever an answer says.
pub(super) fn sized(address: &str, size: u32) -> Option<String> {
    let rest = address.strip_prefix(PICTURES)?;
    let is_plain = |byte: u8| byte.is_ascii_graphic() && !matches!(byte, b'#' | b'\\' | b'@');
    if rest.is_empty() || !rest.bytes().all(is_plain) {
        return None;
    }
    let sign = if address.contains('?') { '&' } else { '?' };
    Some(format!("{address}{sign}s={size}"))
}

/// Owner and name of a remote on github.com, in any form git has for one. Any other host is
/// `None`, a company's own GitHub too: github.com knows nothing about its people.
pub(crate) fn repository(remote: &str) -> Option<(String, String)> {
    let remote = remote.trim();
    let (host, path) = match remote.split_once("://") {
        Some((scheme, rest)) => {
            let scheme = scheme.to_ascii_lowercase();
            let known = ["https", "http", "ssh", "git", "git+ssh", "ssh+git"];
            if !known.contains(&&*scheme) {
                return None;
            }
            rest.split_once('/')?
        }
        // "git@github.com:owner/name"
        None => remote
            .split_once(':')
            .filter(|(host, _)| !host.is_empty() && !host.contains('/'))?,
    };
    // What is before an @ is a user, or a password that someone left there.
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = match host.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => host,
        _ => host,
    };
    let hosts = ["github.com", "www.github.com", "ssh.github.com"];
    if !hosts.iter().any(|known| host.eq_ignore_ascii_case(known)) {
        return None;
    }
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    (is_name(owner) && is_name(name)).then(|| (owner.to_owned(), name.to_owned()))
}

/// Whether it can be part of an address as it is, and is one part.
fn is_name(name: &str) -> bool {
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.');
    !matches!(name, "" | "." | "..") && name.bytes().all(is_plain)
}

/// Whether it is "owner/name".
pub(super) fn is_repository(full: &str) -> bool {
    full.split_once('/')
        .is_some_and(|(owner, name)| is_name(owner) && is_name(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn githubs_own_addresses_name_the_picture() {
        let by_id = Some("https://avatars.githubusercontent.com/u/12345?s=96".to_owned());
        assert_eq!(of_own_address("12345+octo@users.noreply.github.com"), by_id);
        assert_eq!(
            of_own_address(" 12345+octo@Users.NoReply.GitHub.com "),
            by_id
        );
        let by_name = Some("https://avatars.githubusercontent.com/octo-cat?s=96".to_owned());
        assert_eq!(of_own_address("octo-cat@users.noreply.github.com"), by_name);
        for other in [
            "octo@example.com",
            "octo@noreply.github.com",
            "octo@users.noreply.github.com.example.com",
            "x1+octo@users.noreply.github.com",
            "+octo@users.noreply.github.com",
            "-octo@users.noreply.github.com",
            "oc/to@users.noreply.github.com",
            "@users.noreply.github.com",
            "users.noreply.github.com",
            "",
        ] {
            assert_eq!(of_own_address(other), None, "{other}");
        }
    }

    #[test]
    fn others_are_found_through_a_commit_on_github() {
        let on = ("octo-org".to_owned(), "demo".to_owned());
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let own = source("1+o@users.noreply.github.com", hash, Some(&on));
        assert!(
            matches!(own, Some(Source::Picture(_))),
            "no question needed"
        );
        let asked =
            format!("https://api.github.com/repos/octo-org/demo/commits?sha={hash}&per_page=1");
        let found = source("ada@example.com", hash, Some(&on));
        assert_eq!(found, Some(Source::Commit(asked)));
        assert_eq!(source("ada@example.com", hash, None), None);
        assert_eq!(source("ada@example.com", "no hash&x=", Some(&on)), None);
        assert_eq!(source("no address", hash, Some(&on)), None);
    }

    #[test]
    fn pictures_come_from_one_host() {
        let sized = |address| sized(address, 64);
        assert_eq!(
            sized("https://avatars.githubusercontent.com/u/1?v=4").as_deref(),
            Some("https://avatars.githubusercontent.com/u/1?v=4&s=64")
        );
        for other in [
            "https://example.com/me.png",
            "http://avatars.githubusercontent.com/u/1",
            "https://avatars.githubusercontent.com/",
            "https://avatars.githubusercontent.com/u/1 --output x",
            "https://avatars.githubusercontent.com/@example.com/",
        ] {
            assert_eq!(sized(other), None, "{other}");
        }
    }

    #[test]
    fn remotes_on_github_are_known_in_every_form() {
        let demo = Some(("octo-org".to_owned(), "demo".to_owned()));
        for remote in [
            "https://github.com/octo-org/demo.git",
            "https://GitHub.com/octo-org/demo/",
            "https://www.github.com/octo-org/demo",
            "https://someone:password@github.com/octo-org/demo.git",
            "git@github.com:octo-org/demo.git",
            "github.com:octo-org/demo",
            "ssh://git@ssh.github.com:443/octo-org/demo.git",
            "git://github.com/octo-org/demo.git",
            "  https://github.com/octo-org/demo.git\n",
        ] {
            assert_eq!(repository(remote), demo, "{remote}");
        }
        for other in [
            "https://github.example.com/octo-org/demo.git",
            "git@github.example.com:octo-org/demo.git",
            "https://github.com.example.com/octo-org/demo.git",
            "https://notgithub.com/octo-org/demo.git",
            "https://example.com/github.com/octo-org/demo.git",
            "https://github.com@example.com/octo-org/demo.git",
            "file:///srv/github.com/octo-org/demo.git",
            "/srv/git/demo.git",
            "../demo.git",
            "https://github.com/octo-org",
            "https://github.com/octo-org/demo/tree/main",
            "https://github.com/../demo",
            "https://github.com/octo org/demo",
            "",
        ] {
            assert_eq!(repository(other), None, "{other}");
        }
    }
}
