//! Where a download came from: browsers write the address it was fetched from, and the page that
//! linked to it, in attributes of the file.

use std::path::Path;

use maia_base::Wake;

use crate::learn::{Learned, attribute};

/// What the browser wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// The address it was fetched from.
    pub address: Option<String>,
    /// The page that linked to it.
    pub page: Option<String>,
    /// The site it is grouped under: the address's, else the page's.
    pub site: Option<String>,
}

impl Origin {
    /// Works out the site.
    pub fn new(address: Option<String>, page: Option<String>) -> Self {
        let site = [&address, &page]
            .into_iter()
            .flatten()
            .find_map(|address| host(address));
        Self {
            address,
            page,
            site,
        }
    }
}

/// What was written on the file, if anything.
pub fn read(path: &Path) -> Option<Origin> {
    let address = attribute(path, "user.xdg.origin.url");
    let page = attribute(path, "user.xdg.referrer.url");
    (address.is_some() || page.is_some()).then(|| Origin::new(address, page))
}

/// The part after "://"; an address a page made itself ("blob:https://...") counts as the page's.
fn after_scheme(address: &str) -> Option<&str> {
    address
        .strip_prefix("blob:")
        .unwrap_or(address)
        .split_once("://")
        .map(|(_, rest)| rest)
}

/// The host of an address, without "www.".
pub fn host(address: &str) -> Option<String> {
    let place = after_scheme(address)?.split(['/', '?', '#']).next()?;
    let place = place.rsplit_once('@').map_or(place, |(_, place)| place);
    let host = if place.starts_with('[') {
        // An IPv6 address has colons of its own.
        place.split_inclusive(']').next()?
    } else {
        place.split(':').next()?
    };
    let host = host.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    (!host.is_empty()).then(|| host.to_owned())
}

/// An address to read at a glance: host and path, no scheme, query or fragment.
pub fn short(address: &str) -> String {
    let rest = after_scheme(address).unwrap_or(address);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    rest.strip_prefix("www.")
        .unwrap_or(rest)
        .trim_end_matches('/')
        .to_owned()
}

/// Whether the address may be given to the browser: a web address, not a file or a script that
/// someone wrote into the attribute.
pub fn is_web(address: &str) -> bool {
    let address = address.to_ascii_lowercase();
    address.starts_with("https://") || address.starts_with("http://")
}

/// Origins as far as they were read. `wake` is called as more are.
pub fn origins(wake: Wake) -> Learned<Origin> {
    Learned::new("origins", read, wake)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_read_out_of_addresses() {
        for (address, site) in [
            ("https://www.Example.com:8080/a", Some("example.com")),
            ("blob:https://app.example.org/x-1", Some("app.example.org")),
            ("http://me:secret@example.net/", Some("example.net")),
            ("http://[::1]:80/x", Some("[::1]")),
            ("about:blank", None),
            ("https:///x", None),
        ] {
            assert_eq!(host(address).as_deref(), site, "{address}");
        }
        assert_eq!(
            short("https://www.example.com/a/b.pdf?key=1#x"),
            "example.com/a/b.pdf"
        );
    }

    #[test]
    fn the_page_stands_in_for_an_address_that_says_nothing() {
        let page = Some("https://example.com/list".to_owned());
        let origin = Origin::new(Some("data:text/plain,x".into()), page);
        assert_eq!(origin.site.as_deref(), Some("example.com"));
        assert!(is_web("HTTPS://example.com") && !is_web("file:///etc/passwd"));
        assert!(!is_web("javascript:alert(1)//https://"));
    }
}
