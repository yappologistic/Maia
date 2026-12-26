use maia_base::uri::unescape;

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

    #[test]
    fn no_part_can_be_mistaken_for_something_else() {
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
