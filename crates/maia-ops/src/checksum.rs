//! Checksums of a file, by what the system has for them, and a pasted one to compare with: how long
//! it is says which kind it is.

use std::fs;
use std::io;
use std::path::Path;

use maia_base::files::open_plain;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use crate::sys;

/// A kind of checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "they are known by these names")]
pub enum Kind {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

impl Kind {
    /// Every kind, the ones download pages have most in the middle.
    pub const ALL: [Self; 4] = [Self::Md5, Self::Sha1, Self::Sha256, Self::Sha512];

    /// "SHA-256".
    pub fn label(self) -> &'static str {
        match self {
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA-1",
            Self::Sha256 => "SHA-256",
            Self::Sha512 => "SHA-512",
        }
    }

    fn digits(self) -> usize {
        match self {
            Self::Md5 => 32,
            Self::Sha1 => 40,
            Self::Sha256 => 64,
            Self::Sha512 => 128,
        }
    }

    /// The kind that `checksum` is, by its length.
    pub fn of(checksum: &str) -> Option<Self> {
        if !checksum.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let long = |kind: &Self| kind.digits() == checksum.len();
        Self::ALL.into_iter().find(long)
    }
}

/// The digits of a pasted checksum, in lower case: "SHA256 (x.iso) = AB…", "sha256:ab…", "ab…  x.iso",
/// and groups or lines of them all come down to them. Of several it is the one of the strongest
/// kind.
///
/// Where there is none, or it could be read in two ways, all that was pasted comes back, which is
/// of no kind: it is better to say so than to call a good file a wrong one.
pub fn digits(pasted: &str) -> String {
    let pasted = pasted.trim().to_ascii_lowercase();
    let lines: Vec<String> = pasted.lines().map(without_name).collect();
    let mut found = Found::default();
    let mut run = Run::default();
    // What was said last of what follows, and whether anything followed it yet.
    let (mut named, mut is_used) = (None, false);
    for line in &lines {
        let mut of_line = None;
        for word in line.split_whitespace() {
            if word.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                if run.words.is_empty() {
                    run.named = named;
                }
                run.words.push(word);
                if word.len() >= GROUP {
                    is_used = true;
                    of_line = Some(named);
                }
                continue;
            }
            found.add(&std::mem::take(&mut run));
            if let Some(name) = name(word) {
                // After several names nobody can tell which of them a checksum is.
                let is_clear = is_used || named.is_none_or(|known| known == name);
                named = Some(name.filter(|_| is_clear));
                is_used = false;
            }
        }
        if let Some(of_line) = of_line {
            // What came after the last one was the name of its file.
            (named, is_used) = (of_line, true);
        }
    }
    found.add(&run);
    found.strongest().unwrap_or(pasted)
}

/// From so many digits on a word is one of a checksum, or a group of one.
const GROUP: usize = 8;

/// What a checksum is said to be: a kind that is known here, or `None` for any other.
type Named = Option<Kind>;

/// Words of hexadecimal digits with only spaces and ends of lines between them.
#[derive(Default)]
struct Run<'a> {
    words: Vec<&'a str>,
    named: Option<Named>,
}

/// The checksums in what was pasted.
#[derive(Default)]
struct Found(Vec<String>);

impl Found {
    /// Adds what is certain to be a checksum in `run`.
    fn add(&mut self, run: &Run<'_>) {
        let words = &run.words;
        let longest = words.iter().map(|word| word.len()).max();
        let mut whole = words.iter().filter(|word| Kind::of(word).is_some());
        if let Some(named) = run.named {
            let known = self.0.len();
            let named = whole.filter(|word| Kind::of(word) == named);
            self.0.extend(named.map(|word| (*word).to_owned()));
            if self.0.len() > known {
                return;
            }
        } else if let Some(one) = whole.next() {
            // Several are the lines of one, or one each of several files, and one that is not the
            // longest can be the end of another.
            if whole.next().is_none() && Some(one.len()) == longest {
                self.0.push((*one).to_owned());
            }
            return;
        }
        // One in lines or groups: all are as long as the first, and the last may be shorter.
        let Some(((last, others), first)) = words.split_last().zip(words.first()) else {
            return;
        };
        let is_even = others.iter().all(|word| word.len() == first.len());
        let digits = words.concat();
        let kind = Kind::of(&digits);
        let is_it = kind.is_some() && run.named.is_none_or(|named| named == kind);
        if is_it && is_even && last.len() <= first.len() {
            self.0.push(digits);
        }
    }

    /// The one of the strongest kind, unless there are two.
    fn strongest(self) -> Option<String> {
        let long = self.0.iter().map(String::len).max()?;
        let mut strongest = self.0.into_iter().filter(|digits| digits.len() == long);
        let first = strongest.next()?;
        strongest.all(|digits| digits == first).then_some(first)
    }
}

/// `line` with every sign as a word of its own, and "sha256 (x.iso) = ab…" without the name of the
/// file, which can look like a checksum itself.
fn without_name(line: &str) -> String {
    let around = line.split_once('(').and_then(|(before, rest)| {
        let (_, after) = rest.rsplit_once(')')?;
        after
            .trim_start()
            .starts_with('=')
            .then_some([before, after].concat())
    });
    let line = around.unwrap_or_else(|| line.to_owned());
    line.replace([':', '=', '(', ')'], " : ")
}

/// What `word`, in small letters, says that a checksum is, if it does: "sha-256", "md5sum",
/// "blake2b".
fn name(word: &str) -> Option<Named> {
    let word = word.trim_end_matches('s').trim_end_matches("sum");
    let of = |is_it: fn(&char) -> bool| word.chars().filter(is_it).collect::<String>();
    let digits = of(char::is_ascii_digit);
    match (of(char::is_ascii_alphabetic).as_str(), digits.as_str()) {
        ("md", "5") => Some(Some(Kind::Md5)),
        ("sha", "1") => Some(Some(Kind::Sha1)),
        ("sha", "256" | "2256") => Some(Some(Kind::Sha256)),
        ("sha", "512" | "2512") => Some(Some(Kind::Sha512)),
        // Not one of them by itself.
        ("sha", "" | "2") | ("md", "") => None,
        // They have as many digits as others.
        (
            "md" | "sha" | "blake" | "blakeb" | "blakes" | "b" | "ripemd" | "rmd" | "whirlpool"
            | "sm" | "xxh" | "xxhash" | "streebog" | "gost" | "keccak" | "skein" | "shake"
            | "tiger",
            _,
        ) => Some(None),
        _ => None,
    }
}

/// Works out the checksum of the file at `path`, which takes as long as reading all of it.
pub fn of_file(path: &Path, kind: Kind, tools: &Tools, cancel: &Cancel) -> io::Result<String> {
    // Opened here, so that no name is ever taken for an option, nor escaped in the answer.
    let Some(file) = open_plain(path) else {
        // Why not: it is gone, it is a folder or a pipe, or it may not be read.
        return Err(match fs::metadata(path) {
            Err(error) => error,
            Ok(about) if !about.is_file() => io::Error::other("only files have checksums"),
            Ok(_) => io::ErrorKind::PermissionDenied.into(),
        });
    };
    let digits = sys::checksum::digits(file, kind, tools, cancel)?;
    if cancel.is_cancelled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if Kind::of(&digits) == Some(kind) {
        Ok(digits.to_ascii_lowercase())
    } else {
        Err(io::Error::other("its tool gave no checksum"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Fixture;

    const ABC: [(Kind, &str); 4] = [
        (Kind::Md5, "900150983cd24fb0d6963f7d28e17f72"),
        (Kind::Sha1, "a9993e364706816aba3e25717850c26c9cd0d89d"),
        (
            Kind::Sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            Kind::Sha512,
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
             2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        ),
    ];

    #[test]
    fn known_values_come_out() {
        let f = Fixture::new("checksum");
        let name = f.odd("-we\nird\\ name.txt", "-weird name.txt");
        let odd = f.write(name, "abc");
        let (tools, cancel) = (Tools::system(), Cancel::new());
        for (kind, digits) in ABC {
            assert_eq!(Kind::of(digits), Some(kind));
            assert_eq!(of_file(&odd, kind, &tools, &cancel).unwrap(), digits);
        }
        let error = |path: &str| of_file(&f.path(path), Kind::Md5, &tools, &cancel).unwrap_err();
        assert_eq!(error("gone").kind(), io::ErrorKind::NotFound);
        assert!(error("").to_string().contains("only files"));
        cancel.cancel();
        assert!(of_file(&odd, Kind::Md5, &tools, &cancel).is_err());
    }

    #[test]
    fn a_pasted_one_comes_down_to_its_digits() {
        let (_, sha) = ABC[2];
        let groups = sha.as_bytes().chunks(8);
        let groups: Vec<&str> = groups.map(|group| str::from_utf8(group).unwrap()).collect();
        for pasted in [
            format!("  {}  ", sha.to_uppercase()),
            format!("{sha}  ubuntu.iso"),
            format!("SHA256 (ubuntu.iso) = {sha}"),
            format!("sha256:{sha}"),
            format!("SHA-256: {sha}"),
            format!("{sha}  a = b.iso"),
            groups.join(" "),
        ] {
            assert_eq!(digits(&pasted), sha);
        }
        assert_eq!(Kind::of(&digits("not a checksum")), None);
        assert_eq!(digits(" 12 AB "), "12 ab");
        assert_eq!(digits(" "), "");
        assert_eq!(Kind::of(&"x".repeat(32)), None);
    }

    #[test]
    fn the_strongest_of_several_is_taken() {
        let [(_, md5), (_, sha1), (_, sha), (_, long)] = ABC;
        let (half, rest) = long.split_at(64);
        let lines = |text: &str, width| {
            let lines = text.as_bytes().chunks(width);
            let lines: Vec<&str> = lines.map(|line| str::from_utf8(line).unwrap()).collect();
            lines.join("\n  ")
        };
        for (pasted, expected) in [
            (format!("MD5: {md5} SHA-256: {sha}"), sha),
            (format!("SHA-256: {sha}\nMD5: {md5}"), sha),
            (format!("SHA1 (x) = {sha1}\nMD5 (x) = {md5}"), sha1),
            // What is behind the sign counts, not a name that looks like a checksum.
            (format!("SHA1 ({sha} x.iso) = {sha1}"), sha1),
            (format!("SHA1 (a {sha} b) = {sha1}"), sha1),
            (format!("SHA2-256(a = b.iso)= {sha}"), sha),
            (format!("{sha}  a = beef"), sha),
            // One that is broken into lines or groups, where that is certain.
            (format!("SHA512 (x.iso) = {half}\n    {rest}"), long),
            (format!("SHA-512:\n{half}\n{rest}"), long),
            (format!("sha512sum: {}", lines(long, 32)), long),
            (format!("SHA1: {}", lines(sha1, 32)), sha1),
            (lines(long, 72), long),
            (lines(sha, 8), sha),
            // What comes after one can be written with the same letters: how large the file is,
            // or its name.
            (format!(" {md5} 12345678 net optional x.deb"), md5),
            (format!("{md5}  deadbeef"), md5),
            (format!("{md5}\n352441c2"), md5),
            (format!("{sha}  cafe"), sha),
            // Others have as many digits.
            (format!("BLAKE2B {long} SHA256 {sha}"), sha),
            (
                format!(
                    "DIST x.tar 12345 BLAKE2B {long} SHA512 {}",
                    long.replace('a', "b")
                ),
                &long.replace('a', "b"),
            ),
            (
                format!("SHA3-256: {}\nSHA-256: {sha}", sha.replace('a', "b")),
                sha,
            ),
            (format!("SHA256 (blake3) = {sha}"), sha),
            (format!("{sha}  blake3.tar.gz"), sha),
            (format!("BLAKE3: {}\nSHA256: {sha}", lines(sha, 8)), sha),
            (
                format!("SHA256 and BLAKE3:\n{half}  x\n{rest}  x\nMD5: {md5}"),
                md5,
            ),
        ] {
            assert_eq!(digits(&pasted), expected, "{pasted}");
        }
    }

    /// A good file must not be called a wrong one.
    #[test]
    fn what_can_be_read_in_two_ways_is_no_checksum() {
        let [(_, md5), (_, sha1), (_, sha), (_, long)] = ABC;
        let (half, rest) = long.split_at(64);
        let broken = |at| {
            let (first, last) = long.split_at(at);
            format!("{first}\n{last}")
        };
        for pasted in [
            format!("{md5}\n{}", md5.replace('9', "8")),
            format!("{md5} {sha1}"),
            format!("{half}\n{rest}"),
            // As a SHA-384 comes in lines.
            format!("{sha}\n{md5}"),
            format!("SHA512: {half}"),
            format!("{sha}  x.iso\n{half}  y.iso"),
            format!("SHA256 (x) = {sha}\nSHA256 (y) = {half}"),
            format!("BLAKE2b-512 (x) = {long}"),
            format!("RIPEMD-160: {sha1}"),
            format!("SHA3-256\n{sha}"),
            format!("SHA3-256:\n{half}  x.iso\n{sha}  y.iso"),
            format!("XXH128 (x) = {md5}"),
            // The end of a SHA-512.
            broken(96),
            broken(88),
            // Which is which is not said.
            format!("| SHA256 | BLAKE3 |\n| --- | --- |\n| {sha} | {half} |"),
            format!("SHA256 and SHA3-256:\n{sha}  x.iso\n{half}  x.iso"),
            format!("SHA3-256 and SHA256:\n{sha}  x.iso\n{half}  x.iso"),
            format!("SHA256, BLAKE3: {sha}"),
        ] {
            let digits = digits(&pasted);
            assert!(
                !digits.is_empty() && Kind::of(&digits).is_none(),
                "{pasted}"
            );
        }
        // The same one twice is one.
        assert_eq!(digits(&format!("{sha}  x\nSHA256 (x) = {sha}")), sha);
    }
}
