//! The files of a release and the sums that they must have.

use serde::Deserialize;

use crate::update::Release;
use crate::update::fetch::Fetch;

/// The sums of every download.
pub(crate) const SUMS: &str = "SHA256SUMS";

/// A file as an answer lists it.
#[derive(Deserialize)]
pub(crate) struct Listed {
    pub(crate) name: String,
    #[serde(rename = "browser_download_url")]
    pub(crate) address: String,
    size: Option<u64>,
    digest: Option<String>,
}

/// A file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Download {
    pub(crate) name: String,
    pub(crate) address: String,
    /// What the server says of it, when it does.
    pub(crate) size: Option<u64>,
    pub(crate) sum: Option<String>,
}

impl From<Listed> for Download {
    fn from(file: Listed) -> Self {
        let digest = file.digest.as_deref();
        Self {
            sum: digest.and_then(|digest| sum(digest.strip_prefix("sha256:")?)),
            size: file.size,
            name: file.name,
            address: file.address,
        }
    }
}

/// The files of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Files(pub(crate) Vec<Download>);

impl Files {
    pub(crate) fn of(files: impl Iterator<Item = Listed>) -> Self {
        Self(files.map(Into::into).collect())
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Download> {
        self.0.iter().find(|file| file.name == name)
    }
}

/// The sum `file` must have. The release says it in up to three places: beside the file, in
/// the list of all, and in what the server knows of it. One of the first two has to be
/// there, and none may say anything else.
pub(crate) fn wanted(release: &Release, file: &Download, fetch: &Fetch) -> Result<String, String> {
    let unreadable = || "The release's checksum couldn't be read".to_owned();
    let mut found: Option<String> = None;
    for list in [format!("{}.sha256", file.name), SUMS.to_owned()] {
        let Some(list) = release.files.get(&list) else {
            continue;
        };
        let text = fetch(&list.address, None)?;
        let sum = sum_of(&String::from_utf8_lossy(&text), &file.name).ok_or_else(unreadable)?;
        if found
            .replace(sum.clone())
            .is_some_and(|before| before != sum)
        {
            return Err("The release's checksums contradict each other".into());
        }
    }
    let found = found.ok_or_else(unreadable)?;
    if file.sum.as_ref().is_some_and(|sum| *sum != found) {
        return Err("The release's checksums contradict each other".into());
    }
    Ok(found)
}

/// A SHA-256 in hexadecimal, in lower case.
pub(crate) fn sum(text: &str) -> Option<String> {
    let fits = text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
    fits.then(|| text.to_ascii_lowercase())
}

/// The bytes of a sum as the releases write it.
#[cfg(not(target_os = "linux"))]
pub(crate) fn hex(bytes: &[u8]) -> String {
    let digit = |half: u8| char::from_digit(half.into(), 16).unwrap_or_default();
    let digits = bytes.iter().flat_map(|byte| [byte >> 4, byte & 15]);
    digits.map(digit).collect()
}

/// The sum that a list as `sha256sum` writes it has for the file called `name`.
pub(crate) fn sum_of(list: &str, name: &str) -> Option<String> {
    list.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        let (first, second) = (words.next()?, words.next()?);
        let names = second.strip_prefix('*').unwrap_or(second) == name && words.next().is_none();
        names.then(|| sum(first)).flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sum_belongs_to_a_name() {
        let hex = "Ab".repeat(32);
        let list = format!("{}  other\n{hex}  maia\n{hex} *star\n", "c".repeat(64));
        assert_eq!(sum_of(&list, "maia"), Some(hex.to_lowercase()));
        assert_eq!(sum_of(&list, "star"), Some(hex.to_lowercase()));
        assert_eq!(sum_of(&list, "mai"), None);
        assert_eq!(sum_of("abc  maia", "maia"), None);
        assert_eq!(sum(&"g".repeat(64)), None);
    }
}
