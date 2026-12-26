//! Links to files on a project's website.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::say;
use maia_base::uri::escape;

use crate::git::{Git, settled};
use crate::paths::{AT_ONCE, list_from_git, to_git};
use crate::repository::{Repository, odd};

/// Something in a work tree to link to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// Its path from the top of the work tree; empty for the top itself.
    pub path: PathBuf,
    /// Whether it is a folder.
    pub is_folder: bool,
    /// The line to link to, from 1.
    pub line: Option<u32>,
}

/// Links that were made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Links {
    /// One a line.
    pub text: String,
    /// Why one may not open yet.
    pub caution: Option<String>,
}

/// The kinds of websites, by how they write a link to a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Forge {
    GitHub,
    GitLab,
    /// Forgejo too, which Codeberg is.
    Gitea,
    Bitbucket,
    SourceHut,
}

/// Links to places of the commit that is checked out. Blocks: for a worker.
pub fn links(repository: &Repository, places: &[Place]) -> io::Result<Links> {
    let git = Git::open(repository)?;
    let commit = git.commit("HEAD")?;
    let commit = commit.ok_or_else(|| odd("The repository has no commits yet"))?;
    let remote = remote(&git)?;
    let address = git.line(["remote", "get-url", &remote])?;
    let address = address.ok_or_else(|| odd("The remote has no address"))?;
    let (site, forge) = website(&address)?;
    let links = places
        .iter()
        .map(|place| link(&site, forge, &commit, place));
    let text = links.collect::<Vec<_>>().join("\n");
    let caution = match missing(&git, places)?.as_slice() {
        [] => {
            let at = format!("--contains={commit}");
            let on_remotes = git.line(["for-each-ref", "--count=1", &at, "refs/remotes"])?;
            let is_there = on_remotes.is_some_and(|name| !name.is_empty());
            (!is_there)
                .then(|| "this commit isn't pushed, so the link won't open until it is".to_owned())
        }
        [one] => Some(format!("{one} isn't committed, so its link won't open yet")),
        several => Some(format!(
            "{} aren't committed, so their links won't open yet",
            say::count(several.len(), "file", "files")
        )),
    };
    Ok(Links { text, caution })
}

/// The remote the branch follows, else `origin`, else the first.
fn remote(git: &Git) -> io::Result<String> {
    let remotes = git.settings.remotes();
    let followed = git.branch()?.and_then(|branch| {
        let remote = git.settings.value(&format!("branch.{branch}.remote"))?;
        Some(remote.to_owned())
    });
    let is_there = |name: &str| remotes.iter().any(|remote| remote == name);
    followed
        .filter(|name| is_there(name))
        .or_else(|| is_there("origin").then(|| "origin".to_owned()))
        .or_else(|| remotes.first().cloned())
        .filter(|name| !name.starts_with('-'))
        .ok_or_else(|| odd("The repository has no remote"))
}

/// The places that the commit doesn't have.
fn missing(git: &Git, places: &[Place]) -> io::Result<Vec<String>> {
    let wanted: Vec<&PathBuf> = places
        .iter()
        .map(|place| &place.path)
        .filter(|path| !path.as_os_str().is_empty())
        .collect();
    let mut missing = Vec::new();
    for some in wanted.chunks(AT_ONCE) {
        let tool = git
            .read()?
            .args(["ls-tree", "-z", "--name-only", "--full-tree", "HEAD", "--"]);
        let told = settled(tool.args(some).run()?)?;
        let there: HashSet<PathBuf> = list_from_git(&told).collect();
        let gone = some.iter().filter(|path| !there.contains(**path));
        missing.extend(gone.map(|path| path.to_string_lossy().into_owned()));
    }
    Ok(missing)
}

/// The website of a remote: `https://github.com/owner/name` and its kind.
fn website(address: &str) -> io::Result<(String, Forge)> {
    let parts = parts_of(address.trim());
    let (scheme, host, path) = parts.ok_or_else(|| odd("The remote is a folder, not a website"))?;
    // Before the @ is a user, or a password, which goes into no link.
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let (host, port) = host.split_once(':').unwrap_or((host, ""));
    let mut host = host.to_ascii_lowercase();
    // Another port for ssh says nothing about the website.
    let is_port = scheme.starts_with("http") && port.parse::<u16>().is_ok();
    let port = if is_port {
        format!(":{port}")
    } else {
        String::new()
    };
    let path = path.trim_matches('/');
    let path = path
        .strip_suffix(".git")
        .unwrap_or(path)
        .trim_end_matches('/');
    let is_host = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_');
    let is_path = |byte: u8| byte.is_ascii_graphic() && !matches!(byte, b'?' | b'#' | b'\\');
    if host.is_empty()
        || path.is_empty()
        || !host.bytes().all(is_host)
        || !path.bytes().all(is_path)
    {
        return Err(odd("The remote's address names no repository"));
    }
    // Names from the settings of ssh for a second account: "github.com-work".
    for known in ["github.com", "gitlab.com", "codeberg.org", "bitbucket.org"] {
        let alias = host.strip_prefix(known);
        if alias.is_some_and(|rest| rest.starts_with(['-', '_'])) {
            known.clone_into(&mut host);
        }
    }
    let forge = forge_of(&host);
    let forge = forge.ok_or_else(|| odd(format!("No web page is known for {host}")))?;
    let web = if scheme == "http" { "http" } else { "https" };
    Ok((format!("{web}://{host}{port}/{path}"), forge))
}

/// The scheme, host and path of a remote's address. `None` for a folder.
fn parts_of(address: &str) -> Option<(String, &str, &str)> {
    // On Windows its colon would make a host of the letter of the drive.
    if Path::new(address).is_absolute() {
        return None;
    }
    if let Some((scheme, rest)) = address.split_once("://") {
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let scheme = scheme.to_ascii_lowercase();
        return (scheme != "file").then_some((scheme, host, path));
    }
    // "git@github.com:owner/name"
    let (host, path) = address.split_once(':')?;
    (!host.is_empty() && !host.contains('/')).then(|| ("ssh".to_owned(), host, path))
}

/// What runs the website of a host, by its name.
fn forge_of(host: &str) -> Option<Forge> {
    let has = |word: &str| host.contains(word);
    Some(match host {
        "codeberg.org" => Forge::Gitea,
        "git.sr.ht" => Forge::SourceHut,
        _ if has("github") => Forge::GitHub,
        _ if has("gitlab") => Forge::GitLab,
        _ if has("gitea") || has("forgejo") => Forge::Gitea,
        _ if has("bitbucket") => Forge::Bitbucket,
        _ => return None,
    })
}

fn link(site: &str, forge: Forge, commit: &str, place: &Place) -> String {
    // No name has a slash in it, so every escaped one is between two.
    let path = escape(&to_git(&place.path)).replace("%2F", "/");
    let is_folder = place.is_folder || path.is_empty();
    let path = if path.is_empty() {
        path
    } else {
        format!("/{path}")
    };
    let mut link = match (forge, is_folder) {
        (Forge::GitHub, false) => format!("{site}/blob/{commit}{path}"),
        (Forge::GitHub, true) => format!("{site}/tree/{commit}{path}"),
        (Forge::GitLab, false) => format!("{site}/-/blob/{commit}{path}"),
        (Forge::GitLab, true) => format!("{site}/-/tree/{commit}{path}"),
        (Forge::Gitea, _) => format!("{site}/src/commit/{commit}{path}"),
        (Forge::Bitbucket, _) => format!("{site}/src/{commit}{path}"),
        (Forge::SourceHut, _) => format!("{site}/tree/{commit}/item{path}"),
    };
    if let Some(line) = place.line.filter(|_| !is_folder) {
        let sign = if forge == Forge::Bitbucket {
            "#lines-"
        } else {
            "#L"
        };
        link += sign;
        link += &line.to_string();
    }
    link
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Fixture;

    fn place(path: &str, is_folder: bool, line: Option<u32>) -> Place {
        Place {
            path: path.into(),
            is_folder,
            line,
        }
    }

    #[test]
    fn remotes_have_their_websites() {
        let github = ("https://github.com/acme/tide", Forge::GitHub);
        for (address, (site, forge)) in [
            ("git@github.com:acme/tide.git", github),
            ("https://github.com/acme/tide", github),
            ("https://user:password@github.com/acme/tide.git/", github),
            ("ssh://git@github.com:22/acme/tide.git", github),
            ("git@github.com-work:acme/tide.git", github),
            (
                "git@gitlab.com:group/sub/tide.git",
                ("https://gitlab.com/group/sub/tide", Forge::GitLab),
            ),
            (
                "https://gitlab.example.com:8443/a/tide",
                ("https://gitlab.example.com:8443/a/tide", Forge::GitLab),
            ),
            (
                "https://codeberg.org/ana/notes.git",
                ("https://codeberg.org/ana/notes", Forge::Gitea),
            ),
            (
                "git@bitbucket.org:team/tide.git",
                ("https://bitbucket.org/team/tide", Forge::Bitbucket),
            ),
            (
                "https://git.sr.ht/~ana/notes",
                ("https://git.sr.ht/~ana/notes", Forge::SourceHut),
            ),
        ] {
            assert_eq!(
                website(address).unwrap(),
                (site.to_owned(), forge),
                "{address}"
            );
        }
        let folder = std::env::temp_dir().join("notes.git");
        for (address, why) in [
            (
                folder.to_str().unwrap(),
                "The remote is a folder, not a website",
            ),
            (
                "/srv/git/notes.git",
                "The remote is a folder, not a website",
            ),
            (
                "file:///srv/git/notes.git",
                "The remote is a folder, not a website",
            ),
            (
                "git@example.com:x/y.git",
                "No web page is known for example.com",
            ),
            ("ext::sh -c x", "The remote's address names no repository"),
            (
                "https://github.com/a b",
                "The remote's address names no repository",
            ),
        ] {
            assert_eq!(website(address).unwrap_err().to_string(), why, "{address}");
        }
    }

    #[test]
    fn every_website_writes_links_its_own_way() {
        let line = place("a #2.rs", false, Some(3));
        for (forge, expected) in [
            (Forge::GitHub, "S/blob/C/a%20%232.rs#L3"),
            (Forge::GitLab, "S/-/blob/C/a%20%232.rs#L3"),
            (Forge::Gitea, "S/src/commit/C/a%20%232.rs#L3"),
            (Forge::Bitbucket, "S/src/C/a%20%232.rs#lines-3"),
            (Forge::SourceHut, "S/tree/C/item/a%20%232.rs#L3"),
        ] {
            assert_eq!(link("S", forge, "C", &line), expected);
        }
        let folder = place("src", true, Some(3));
        assert_eq!(link("S", Forge::GitHub, "C", &folder), "S/tree/C/src");
        assert_eq!(link("S", Forge::GitHub, "C", &Place::default()), "S/tree/C");
    }

    #[test]
    fn links_say_when_they_do_not_open_yet() {
        let at = Fixture::new();
        let hash = at.commit("src/a.rs", "a\n", "Start");
        let file = [place("src/a.rs", false, Some(2))];
        let links = |places: &[Place]| links(&at.repository(), places);
        let none = links(&file).unwrap_err();
        assert_eq!(none.to_string(), "The repository has no remote");
        at.git(&["remote", "add", "origin", "git@github.com:acme/tide.git"]);
        let found = links(&file).unwrap();
        let site = "https://github.com/acme/tide";
        assert_eq!(found.text, format!("{site}/blob/{hash}/src/a.rs#L2"));
        assert!(
            found
                .caution
                .unwrap()
                .starts_with("this commit isn't pushed")
        );
        at.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        let several = [place("src", true, None), Place::default()];
        let found = links(&several).unwrap();
        assert_eq!(
            found.text,
            format!("{site}/tree/{hash}/src\n{site}/tree/{hash}")
        );
        assert_eq!(found.caution, None);
        at.write("src/new.rs", "x\n");
        at.git(&["add", "src/new.rs"]);
        let found = links(&[place("src/new.rs", false, None)]).unwrap();
        let expected = "src/new.rs isn't committed, so its link won't open yet";
        assert_eq!(found.caution.as_deref(), Some(expected));
    }
}
