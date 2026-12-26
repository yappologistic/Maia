//! What is known of the files: the fingerprints of their passages, with what is shown of each and
//! the words in them. It is kept in one file in the cache folder.

use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::files;

use super::files::Candidate;
use super::ollama::DIMS;
use super::text::MOST_PASSAGES;

/// How the file begins. It changes with what is in it, and one of another kind is not read: then
/// everything is made anew.
const MAGIC: &[u8; 8] = b"MAIAMNG5";
/// The longest file that is read back: about a million passages.
const LONGEST: u64 = 1 << 30;

/// A file whose meaning is known.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Known {
    pub(super) file: Candidate,
    /// Where each passage is in the text, and its length. A picture has one, of nothing.
    pub(super) passages: Vec<(u32, u32)>,
    /// The beginning of each, to be shown.
    pub(super) previews: Vec<String>,
    /// Every word of the text once, in lower case.
    pub(super) words: String,
    pub(super) prints: Prints,
}

/// Fingerprints, each [`DIMS`] numbers. Copies of a picture share them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Prints {
    numbers: Arc<[i8]>,
    lengths: Arc<[f32]>,
}

impl Prints {
    pub(super) fn new(numbers: Vec<i8>) -> Self {
        let lengths = numbers.as_chunks::<DIMS>().0;
        let lengths = lengths.iter().map(|one| dot(one, one).sqrt());
        Self {
            // None is as long as nothing, or a division by it would follow.
            lengths: lengths.map(|length| length.max(1.0)).collect(),
            numbers: numbers.into(),
        }
    }

    /// Each fingerprint and its length.
    pub(super) fn each(&self) -> impl Iterator<Item = (&[i8], f32)> {
        let lengths = self.lengths.iter().copied();
        let numbers = self.numbers.as_chunks::<DIMS>().0;
        numbers.iter().map(<[i8; DIMS]>::as_slice).zip(lengths)
    }

    pub(super) fn count(&self) -> usize {
        self.lengths.len()
    }
}

/// The sum of the products.
pub(super) fn dot(a: &[i8], b: &[i8]) -> f32 {
    let products = a.iter().zip(b).map(|(&a, &b)| i32::from(a) * i32::from(b));
    products.sum::<i32>() as f32
}

/// A fingerprint in bytes: its largest number becomes 127, so that the whole range of a byte is
/// used. The angle between two does not change with their lengths.
pub(super) fn in_bytes(print: &[f32]) -> Vec<i8> {
    let top = print.iter().fold(1e-9_f32, |top, x| top.max(x.abs()));
    print
        .iter()
        .map(|x| (x / top * 127.0).round() as i8)
        .collect()
}

/// All files whose meaning is known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Index {
    pub(super) files: Vec<Arc<Known>>,
}

impl Index {
    /// How many files.
    pub fn files(&self) -> usize {
        self.files.len()
    }

    /// How many passages of them, pictures counted as one.
    pub fn passages(&self) -> usize {
        self.files.iter().map(|known| known.prints.count()).sum()
    }

    /// Writes it to the file at `path`.
    pub(super) fn save(&self, path: &Path) -> io::Result<()> {
        let short = |n: usize| u32::try_from(n).map_err(io::Error::other);
        let mut out = Vec::with_capacity(self.passages() * (DIMS + 512));
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&short(DIMS)?.to_le_bytes());
        out.extend_from_slice(&short(self.files.len())?.to_le_bytes());
        let text = |out: &mut Vec<u8>, text: &[u8]| {
            out.extend_from_slice(&short(text.len())?.to_le_bytes());
            out.extend_from_slice(text);
            io::Result::Ok(())
        };
        for known in &self.files {
            text(&mut out, known.file.path.as_os_str().as_bytes())?;
            out.extend_from_slice(&known.file.modified.to_le_bytes());
            out.extend_from_slice(&known.file.size.to_le_bytes());
            out.extend_from_slice(&short(known.passages.len())?.to_le_bytes());
            for (start, length) in &known.passages {
                out.extend_from_slice(&start.to_le_bytes());
                out.extend_from_slice(&length.to_le_bytes());
            }
            out.extend(known.prints.numbers.iter().map(|n| n.cast_unsigned()));
            for preview in &known.previews {
                text(&mut out, preview.as_bytes())?;
            }
            text(&mut out, known.words.as_bytes())?;
        }
        files::write_whole(path, &out)
    }

    /// Reads the file at `path`; nothing is known when there is none, or it is damaged.
    pub(super) fn load(path: &Path) -> Self {
        let bytes = files::read_start(path, LONGEST).unwrap_or_default();
        let files = Reader(&bytes).index().unwrap_or_default();
        Self { files }
    }
}

/// Takes a file apart from its beginning on. `None` is said when it ends too early.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn short(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }

    fn long(&mut self) -> Option<[u8; 8]> {
        self.bytes(8)?.try_into().ok()
    }

    fn text(&mut self) -> Option<&'a [u8]> {
        let length = self.short()?;
        self.bytes(length as usize)
    }

    fn words(&mut self) -> Option<String> {
        Some(String::from_utf8_lossy(self.text()?).into_owned())
    }

    fn index(&mut self) -> Option<Vec<Arc<Known>>> {
        if self.bytes(MAGIC.len())? != MAGIC || self.short()? as usize != DIMS {
            return None;
        }
        let count = self.short()?;
        (0..count).map(|_| self.known().map(Arc::new)).collect()
    }

    fn known(&mut self) -> Option<Known> {
        let file = Candidate {
            path: PathBuf::from(OsStr::from_bytes(self.text()?)),
            modified: i64::from_le_bytes(self.long()?),
            size: u64::from_le_bytes(self.long()?),
        };
        let count = self.short()? as usize;
        if count > MOST_PASSAGES {
            return None;
        }
        let passages = (0..count).map(|_| Some((self.short()?, self.short()?)));
        let passages = passages.collect::<Option<_>>()?;
        let numbers = self.bytes(count * DIMS)?;
        let previews = (0..count).map(|_| self.words()).collect::<Option<_>>()?;
        Some(Known {
            file,
            passages,
            previews,
            words: self.words()?,
            prints: Prints::new(numbers.iter().map(|n| n.cast_signed()).collect()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Tree;

    fn known(path: &str, passages: u32) -> Arc<Known> {
        let numbers = (0..passages as usize * DIMS).map(|n| (n % 255) as u8 as i8);
        Arc::new(Known {
            file: Candidate {
                path: path.into(),
                modified: -5,
                size: 1 << 40,
            },
            passages: (0..passages).map(|n| (n * 100, 120)).collect(),
            previews: (0..passages).map(|n| format!("passage {n} é")).collect(),
            words: "some words".into(),
            prints: Prints::new(numbers.collect()),
        })
    }

    #[test]
    fn it_comes_back_as_it_was_kept() {
        let tree = Tree::new("meaning-index");
        let path = tree.path("maia/meaning.idx");
        let index = Index {
            files: vec![known("/a", 3), known("/b", 1), known("/c", 0)],
        };
        assert_eq!(Index::load(&path), Index::default());
        index.save(&path).unwrap();
        assert_eq!(Index::load(&path), index);
        assert_eq!((index.files(), index.passages()), (3, 4));
    }

    #[test]
    fn a_damaged_file_is_no_index() {
        let tree = Tree::new("meaning-damaged");
        let path = tree.path("idx");
        Index {
            files: vec![known("/a", 2)],
        }
        .save(&path)
        .unwrap();
        let whole = std::fs::read(&path).unwrap();
        for end in [0, 7, 12, 16, 20, 40, 800, whole.len() - 1] {
            tree.file("idx", &whole[..end]);
            assert_eq!(Index::load(&path), Index::default(), "{end}");
        }
        for at in 0..60 {
            let mut other = whole.clone();
            other[at] ^= 0xff;
            tree.file("idx", &other);
            // Whatever it makes of it, it neither fails nor asks for memory without end.
            let _ = Index::load(&path);
        }
    }

    #[test]
    fn fingerprints_keep_their_angle_in_bytes() {
        let print: Vec<f32> = (0..DIMS).map(|n| (n as f32 * 0.7).sin() * 0.03).collect();
        let bytes = in_bytes(&print);
        assert_eq!(bytes.iter().map(|n| n.unsigned_abs()).max(), Some(127));
        let same: f32 = print
            .iter()
            .zip(&bytes)
            .map(|(&a, &b)| a * f32::from(b))
            .sum();
        let length = print.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!(same / (length * dot(&bytes, &bytes).sqrt()) > 0.999);
        assert_eq!(in_bytes(&[0.0, 0.0]), [0, 0]);
    }
}
