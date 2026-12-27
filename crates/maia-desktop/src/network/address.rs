//! Addresses of shares and devices.

use maia_base::can;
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

/// Whether `text` is the address of a share: `smb://nas/media`, `sftp://me@host`. None is where
/// Maia opens no shares.
pub fn is_address(text: &str) -> bool {
    can::NETWORK_PLACES && Kind::of(text.trim()).is_some() && !is_plugged(text.trim())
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
            assert_eq!(is_address(text), can::NETWORK_PLACES, "{text}");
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
        assert_eq!(label("smb://nas/my%20media/"), "my media on nas");
        assert_eq!(label("sftp://me@host/srv"), "me@host");
        if !can::NETWORK_PLACES {
            return;
        }
        assert_eq!(
            typed(" ssh://me@host/srv ").unwrap().0,
            "sftp://me@host/srv"
        );
        let (address, login) = typed("SMB://me:p%40ss:w@nas/media").unwrap();
        assert_eq!(address, "smb://me@nas/media", "the password is not in it");
        assert!(login.user == "me" && login.password == Secret::new("p@ss:w".into()));
        assert_eq!(typed("smb://nas/a@b").unwrap().0, "smb://nas/a@b");
    }
}
