//! Addresses of shares and devices.

use maia_base::uri::unescape;

use super::{Kind, Login};
use crate::secret::Secret;

/// What GVFS and the others open, and what kind of thing each leads to.
const SCHEMES: [(&str, Kind); 13] = [
    ("smb", Kind::Share),
    ("sftp", Kind::Share),
    ("ssh", Kind::Share),
    ("ftp", Kind::Share),
    ("ftps", Kind::Share),
    ("ftpis", Kind::Share),
    ("dav", Kind::Share),
    ("davs", Kind::Share),
    ("afp", Kind::Share),
    ("nfs", Kind::Share),
    ("mtp", Kind::Phone),
    // The files that apps of an iPhone share.
    ("afc", Kind::Phone),
    ("gphoto2", Kind::Camera),
];

/// Such a device in the addresses of its own places, with its port: "<usb-mtp://1-2>".
pub(crate) const PHONE: &str = "usb-mtp://";
pub(crate) const CAMERA: &str = "usb-ptp://";

/// What `address` leads to when it is one of these.
fn plugged_kind(address: &str) -> Option<Kind> {
    if address.starts_with(PHONE) {
        Some(Kind::Phone)
    } else {
        address.starts_with(CAMERA).then_some(Kind::Camera)
    }
}

pub(crate) fn is_plugged(address: &str) -> bool {
    plugged_kind(address).is_some()
}

impl Kind {
    /// What `address` leads to, if it is one that can be opened.
    pub(crate) fn of(address: &str) -> Option<Self> {
        if let Some(kind) = plugged_kind(address) {
            Some(kind)
        } else {
            let (scheme, rest) = address.split_once("://")?;
            let known = SCHEMES
                .iter()
                .find(|(name, _)| scheme.eq_ignore_ascii_case(name))?;
            let is_whole = !rest.trim().is_empty() && !rest.contains(char::is_control);
            is_whole.then_some(known.1)
        }
    }
}

/// Whether `text` is the address of a share: `smb://nas/media`, `sftp://me@host`.
pub fn is_address(text: &str) -> bool {
    Kind::of(text.trim()).is_some() && !is_plugged(text.trim())
}

/// An address the way it is opened, and who asks. A password in what was typed goes into the
/// login: an address is shown, remembered and given to programs. `None` when it is none.
pub fn typed(text: &str) -> Option<(String, Login)> {
    let text = text.trim();
    if !is_address(text) {
        return None;
    }
    let (scheme, rest) = text.split_once("://")?;
    let scheme = match scheme.to_ascii_lowercase() {
        scheme if scheme == "ssh" => "sftp".to_owned(),
        scheme => scheme,
    };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let mut login = Login::default();
    let Some((user, host)) = host.rsplit_once('@') else {
        return Some((format!("{scheme}://{rest}"), login));
    };
    let (user, password) = user.split_once(':').unwrap_or((user, ""));
    let readable = |part: &str| String::from_utf8_lossy(&unescape(part)).into_owned();
    login.user = readable(user);
    login.password = Secret::new(readable(password));
    Some((format!("{scheme}://{user}@{host}{path}"), login))
}

/// A short name for an address: "media on nas", "me@host", or the host.
pub fn label(address: &str) -> String {
    let Some((scheme, rest)) = address.split_once("://") else {
        return address.to_owned();
    };
    let rest = String::from_utf8_lossy(&unescape(rest.trim_end_matches('/'))).into_owned();
    let (host, path) = rest.split_once('/').unwrap_or((&rest, ""));
    let share = path.split('/').next().filter(|share| !share.is_empty());
    match share {
        Some(share) if matches!(scheme, "smb" | "afp" | "nfs") => format!("{share} on {host}"),
        _ => host.to_owned(),
    }
}

/// The parts of an address that a program wants one by one, unescaped.
pub(crate) struct Parts {
    pub(crate) scheme: String,
    pub(crate) user: String,
    pub(crate) host: String,
    pub(crate) port: Option<u16>,
    /// Without a slash at its beginning.
    pub(crate) path: String,
}

impl Parts {
    /// `None` when a part could be mistaken for something else: an option, or a second line.
    pub(crate) fn of(address: &str) -> Option<Self> {
        let (scheme, rest) = address.split_once("://")?;
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (user, host) = host.rsplit_once('@').unwrap_or(("", host));
        // An address of IPv6 is in brackets and has colons of its own.
        let (host, port) = match host.rsplit_once(':') {
            Some((name, port)) if !port.contains(']') => (name, Some(port.parse().ok()?)),
            _ => (host, None),
        };
        let readable = |part: &str| String::from_utf8(unescape(part)).ok();
        let parts = Self {
            scheme: scheme.to_ascii_lowercase(),
            user: readable(user)?,
            host: readable(host)?,
            port,
            path: readable(path.trim_end_matches('/'))?,
        };
        let is_odd = |part: &str| part.starts_with('-') || part.contains(char::is_control);
        let is_host = !parts.host.is_empty()
            && parts
                .host
                .chars()
                .all(|c| c.is_alphanumeric() || "-._[]:%".contains(c));
        let is_odd = is_odd(&parts.user) || is_odd(&parts.host) || is_odd(&parts.path);
        (is_host && !is_odd).then_some(parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::Secret;

    #[test]
    fn addresses_are_told_from_paths_and_names() {
        for text in [
            "smb://nas/media",
            "SFTP://me@host",
            " dav://host/x ",
            "mtp://Pixel/",
        ] {
            assert!(is_address(text), "{text}");
        }
        for text in [
            "/home/me",
            "smb://",
            "http://x",
            "file:///x",
            "usb-mtp://1-2",
            "smb://a\nb",
            "--help",
        ] {
            assert!(!is_address(text), "{text}");
        }
        assert_eq!(
            typed(" ssh://me@host/srv ").unwrap().0,
            "sftp://me@host/srv"
        );
        let (address, login) = typed("SMB://me:p%40ss:w@nas/media").unwrap();
        assert_eq!(address, "smb://me@nas/media", "the password is not in it");
        assert!(login.user == "me" && login.password == Secret::new("p@ss:w".into()));
        assert_eq!(typed("smb://nas/a@b").unwrap().0, "smb://nas/a@b");
        assert_eq!(label("smb://nas/my%20media/"), "my media on nas");
        assert_eq!(label("sftp://me@host/srv"), "me@host");
        let parts = Parts::of("dav://me@[fe80::1]:8080/a%20b/").unwrap();
        assert_eq!(
            (parts.host.as_str(), parts.port, parts.path.as_str()),
            ("[fe80::1]", Some(8080), "a b")
        );
        for odd in [
            "sftp://-oProxyCommand=x/",
            "sftp://-x@host/",
            "sftp://ho st/",
            "sftp://h:x/",
            "ftp://h/%0Ax",
        ] {
            assert!(Parts::of(odd).is_none(), "{odd}");
        }
    }
}
