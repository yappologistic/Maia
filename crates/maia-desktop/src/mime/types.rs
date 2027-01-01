use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use maia_base::files::read_start;

use super::magic::Magic;
use super::{FOLDER, UNKNOWN, known};
use crate::glob::Glob;
use crate::place::Folders;
use crate::sys::program::is_executable;

/// The largest table of the database read. The real ones are under 100 KB.
const LONGEST_TABLE: u64 = 8 << 20;
/// The description of one type, in some ninety languages, takes some 10 KB.
const LONGEST_DESCRIPTION: u64 = 512 << 10;
/// A file of an unknown name is known by its start.
const START: u64 = 8 << 10;

/// What is known about a file without opening it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "they say it themselves")]
pub enum Shape {
    Folder,
    File,
    Executable,
}

/// A name in the database and how much it counts against another.
#[derive(Clone, Copy, Debug)]
struct Rule {
    kind: u32,
    weight: u16,
}

#[derive(Debug)]
struct Kind {
    mime: Box<str>,
    /// Both read when first asked for: a window shows a dozen of some thousand types.
    description: OnceLock<Box<str>>,
    short: OnceLock<Box<str>>,
}

/// The shared MIME database of this computer, or what Maia knows where there is none.
#[derive(Debug, Default)]
pub struct Types {
    kinds: Vec<Kind>,
    by_mime: HashMap<Box<str>, u32>,
    /// By extension without the first dot, lower case; `tar.gz` is one.
    extensions: HashMap<Box<str>, Rule>,
    /// By the whole name, lower case.
    names: HashMap<Box<str>, Rule>,
    /// Those that tell upper from lower case, `*.C` and the like: the extension.
    exact: HashMap<Box<str>, Rule>,
    /// Anything else, with the length of the pattern.
    patterns: Vec<(Glob, usize, Rule)>,
    /// What a type is a kind of, and its other names.
    parents: HashMap<Box<str>, Vec<Box<str>>>,
    magic: Magic,
    folders: Vec<PathBuf>,
}

impl Types {
    /// Reads the database. Blocks for a few milliseconds.
    pub fn load(folders: &Folders) -> Self {
        let mut types = Self {
            folders: folders.all_data().map(|data| data.join("mime")).collect(),
            ..Self::default()
        };
        let mut hidden = HashSet::new();
        for folder in types.folders.clone() {
            let read = |name: &str| read_start(&folder.join(name), LONGEST_TABLE);
            let text = |name: &str| read(name).map(|bytes| lossy(&bytes)).unwrap_or_default();
            types.add_names(&text("globs2"), &mut hidden);
            types.add_parents(&text("subclasses"));
            types.add_parents(&text("aliases"));
            types.magic.add(&read("magic").unwrap_or_default());
        }
        if types.kinds.is_empty() {
            types.add_known();
        }
        types
    }

    /// Takes in what Maia knows by itself.
    fn add_known(&mut self) {
        const RULE: u16 = 50;
        for (mime, words, endings, parent) in known::TYPES {
            let kind = self.kind(mime);
            if let Some(about) = self.about(kind) {
                about.description.get_or_init(|| (*words).into());
            }
            let rule = Rule { kind, weight: RULE };
            let endings = endings.split(' ').map(|ending| (ending.into(), rule));
            self.extensions.extend(endings);
            if !parent.is_empty() {
                self.parents.insert((*mime).into(), vec![(*parent).into()]);
            }
        }
        for (name, mime) in known::NAMES {
            let kind = self.kind(mime);
            self.names
                .insert((*name).into(), Rule { kind, weight: RULE });
        }
        self.magic.add_starts(known::STARTS);
    }

    /// Takes in one `globs2`: `weight:type:pattern[:flags]` lines. Those already there come
    /// from a folder that counts for more. `hidden` are types whose names further folders do
    /// not add to.
    fn add_names(&mut self, table: &str, hidden: &mut HashSet<String>) {
        let mut newly_hidden = Vec::new();
        for line in table.lines().filter(|line| !line.starts_with('#')) {
            let mut fields = line.split(':');
            let (Some(weight), Some(mime), Some(pattern)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            if hidden.contains(mime) {
                continue;
            }
            if pattern == "__NOGLOBS__" {
                newly_hidden.push(mime.to_owned());
                continue;
            }
            let rule = Rule {
                kind: self.kind(mime),
                weight: weight.parse().unwrap_or(50),
            };
            let exact = fields.next().is_some_and(|flags| flags.contains("cs"));
            let wild = |text: &str| text.contains(['*', '?', '[']);
            let extension = pattern.strip_prefix("*.").filter(|rest| !wild(rest));
            let (table, key) = match extension {
                Some(extension) if exact => (&mut self.exact, extension.to_owned()),
                Some(extension) => (&mut self.extensions, extension.to_lowercase()),
                None if !wild(pattern) => (&mut self.names, pattern.to_lowercase()),
                None => {
                    let glob = Glob::new(&pattern.to_lowercase());
                    self.patterns.push((glob, pattern.len(), rule));
                    continue;
                }
            };
            let there = table.entry(key.into()).or_insert(rule);
            if there.weight < rule.weight {
                *there = rule;
            }
        }
        hidden.extend(newly_hidden);
    }

    fn add_parents(&mut self, table: &str) {
        for (kind, parent) in table.lines().filter_map(|line| line.split_once(' ')) {
            let parents = self.parents.entry(kind.into()).or_default();
            if !parents.iter().any(|known| **known == *parent) {
                parents.push(parent.into());
            }
        }
    }

    fn kind(&mut self, mime: &str) -> u32 {
        if let Some(&kind) = self.by_mime.get(mime) {
            return kind;
        }
        let kind = u32::try_from(self.kinds.len()).unwrap_or_default();
        self.kinds.push(Kind {
            mime: mime.into(),
            description: OnceLock::new(),
            short: OnceLock::new(),
        });
        self.by_mime.insert(mime.into(), kind);
        kind
    }

    /// The rule for a name: the one that weighs most, of those the longest.
    fn rule(&self, name: &str) -> Option<Rule> {
        let lower: Cow<'_, str> = if name.bytes().any(|b| b.is_ascii_uppercase() || b > 127) {
            name.to_lowercase().into()
        } else {
            name.into()
        };
        let whole = self.names.get(&*lower).map(|rule| (name.len(), *rule));
        let mut best = whole;
        let mut better = |length: usize, rule: Rule| {
            if best.is_none_or(|(most, best)| (rule.weight, length) > (best.weight, most)) {
                best = Some((length, rule));
            }
        };
        // The longest extension there is a rule for: `tar.gz` before `gz`.
        for (at, _) in lower.match_indices('.') {
            let Some(extension) = lower.get(at + 1..) else {
                break;
            };
            let exact = name.get(at + 1..).and_then(|own| self.exact.get(own));
            if let Some(rule) = exact.or_else(|| self.extensions.get(extension)) {
                better(extension.len() + 2, *rule);
                break;
            }
        }
        for (glob, length, rule) in &self.patterns {
            if glob.matches(&lower) {
                better(*length, *rule);
            }
        }
        best.map(|(_, rule)| rule)
    }

    /// The MIME type a file's name says it has, without touching the disk.
    pub fn of_name(&self, name: &str, shape: Shape) -> &str {
        if shape == Shape::Folder {
            return FOLDER;
        }
        let kind = self.rule(name).and_then(|rule| self.about(rule.kind));
        match kind {
            Some(kind) => &kind.mime,
            None if shape == Shape::Executable => "application/x-executable",
            None => UNKNOWN,
        }
    }

    /// The MIME type of what is at `path`: by its name, else by how it starts. Blocks.
    pub fn of_path(&self, path: &Path) -> &str {
        if !path.exists() {
            return UNKNOWN;
        }
        let shape = Self::shape_of(path);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if shape == Shape::Folder || self.rule(&name).is_some() {
            return self.of_name(&name, shape);
        }
        let start = read_start(path, START).unwrap_or_default();
        let known = self.magic.of(&start);
        match known {
            Some(known) => known,
            None if shape == Shape::Executable => "application/x-executable",
            None if looks_like_text(&start) => "text/plain",
            None => UNKNOWN,
        }
    }

    /// What is at `path`. What is not there is a file like any other.
    pub(crate) fn shape_of(path: &Path) -> Shape {
        match path.metadata() {
            Ok(about) if about.is_dir() => Shape::Folder,
            Ok(about) if is_executable(&about) => Shape::Executable,
            _ => Shape::File,
        }
    }

    /// Whether a file of this name has a type of its own ("Makefile"), whatever its extension:
    /// then its label is not its extension's.
    pub fn is_named(&self, name: &str) -> bool {
        self.names.contains_key(&*name.to_lowercase())
    }

    /// Whether there are words for what a file of this name is, past its extension.
    pub fn has_words(&self, name: &str) -> bool {
        let kind = self.rule(name).and_then(|rule| self.about(rule.kind));
        kind.is_some_and(|kind| !self.description_of(kind).is_empty())
    }

    /// A type in full: "Folder", the description of the database, "XYZ File" for an extension
    /// nobody knows, "File" without one. The first time for a type reads its description.
    pub fn label(&self, name: &str, shape: Shape) -> Cow<'_, str> {
        self.words(name, shape, |types, kind| types.description_of(kind))
    }

    /// A type as a row has room for: "Text", "Markdown", "PNG image", "Spreadsheet".
    pub fn short(&self, name: &str, shape: Shape) -> Cow<'_, str> {
        self.words(name, shape, |types, kind| {
            let short = || short_kind(&kind.mime, types.description_of(kind)).into();
            kind.short.get_or_init(short)
        })
    }

    fn words<'a>(
        &'a self,
        name: &str,
        shape: Shape,
        of: impl Fn(&'a Self, &'a Kind) -> &'a str,
    ) -> Cow<'a, str> {
        if shape == Shape::Folder {
            return "Folder".into();
        }
        let kind = match self.rule(name) {
            Some(rule) => self.about(rule.kind),
            None if shape == Shape::Executable => self
                .by_mime
                .get("application/x-executable")
                .and_then(|&kind| self.about(kind)),
            None => None,
        };
        match kind.map(|kind| of(self, kind)) {
            Some(words) if !words.is_empty() => words.into(),
            _ => {
                let at = maia_base::names::extension_at(name.as_bytes());
                match name.get(at..).filter(|extension| !extension.is_empty()) {
                    Some(extension) => format!("{} File", extension.to_uppercase()).into(),
                    None => "File".into(),
                }
            }
        }
    }

    /// The description of a type, "Shell script"; empty when the database has none.
    pub fn description(&self, mime: &str) -> &str {
        let kind = self.by_mime.get(mime).and_then(|&kind| self.about(kind));
        kind.map_or("", |kind| self.description_of(kind))
    }

    fn description_of<'a>(&self, kind: &'a Kind) -> &'a str {
        kind.description
            .get_or_init(|| self.read_description(&kind.mime).into())
    }

    fn read_description(&self, mime: &str) -> String {
        // The name comes from a table on this disk, and still makes no path out of the folder.
        if mime.split('/').any(|part| matches!(part, "" | "." | "..")) {
            return String::new();
        }
        let found = self.folders.iter().find_map(|folder| {
            let bytes = read_start(&folder.join(format!("{mime}.xml")), LONGEST_DESCRIPTION)?;
            let text = lossy(&bytes);
            // The one without a language is the English one.
            let (_, rest) = text.split_once("<comment>")?;
            let (words, _) = rest.split_once("</comment>")?;
            Some(plain_text(words.trim())).filter(|words| !words.is_empty())
        });
        let found = found.unwrap_or_default();
        let mut chars = found.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => found,
        }
    }

    fn about(&self, kind: u32) -> Option<&Kind> {
        self.kinds.get(kind as usize)
    }

    /// `mime` itself and everything it is a kind of, nearest first: a C source is a text. Its
    /// other names are among them.
    pub(crate) fn lineage(&self, mime: &str) -> Vec<String> {
        /// The longest real one has six.
        const MOST: usize = 32;
        let mut found = vec![mime.to_ascii_lowercase()];
        let mut at = 0;
        while let Some(one) = found.get(at).cloned()
            && found.len() < MOST
        {
            let mut add = |parent: &str| {
                if !found.iter().any(|known| known == parent) {
                    found.push(parent.to_owned());
                }
            };
            for parent in self.parents.get(one.as_str()).into_iter().flatten() {
                add(parent);
            }
            // Every text is plain text underneath; the tables leave it out.
            if one.starts_with("text/") {
                add("text/plain");
            }
            at += 1;
        }
        found
    }

    /// Whether a file of type `mime` is what `wanted` asks for: `image/*`, `text/plain`, `*`.
    pub(crate) fn is_a(&self, mime: &str, wanted: &str) -> bool {
        let family = wanted.strip_suffix("/*");
        if matches!(wanted, "*" | "*/*") || mime == wanted {
            return true;
        }
        self.lineage(mime).iter().any(|one| match family {
            Some(family) => one.split('/').next() == Some(family),
            None => one == wanted,
        })
    }
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Text of an XML element with its entities resolved.
fn plain_text(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// No control characters at the start, as the specification has it.
fn looks_like_text(start: &[u8]) -> bool {
    let start = start.get(..start.len().min(128)).unwrap_or_default();
    let odd = |byte: &u8| *byte < 32 && !b"\t\n\r\x0c\x1b".contains(byte);
    !start.is_empty() && !start.iter().any(odd)
}

/// A description shortened for a row. Office formats go by what they hold, whoever's format it
/// is; the rest lose the words most descriptions end with ("Markdown document", "Rust source
/// code") and any aside in brackets.
pub(crate) fn short_kind(mime: &str, long: &str) -> String {
    const SHEET: &str = "Spreadsheet";
    const DOCUMENT: &str = "Document";
    const SLIDES: &str = "Presentation";
    let known = match mime {
        "text/plain" => "Text",
        "application/pdf" => "PDF",
        "text/html" => "Web page",
        "text/csv"
        | "text/tab-separated-values"
        | "application/vnd.oasis.opendocument.spreadsheet"
        | "application/vnd.ms-excel"
        | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => SHEET,
        "application/vnd.oasis.opendocument.text"
        | "application/msword"
        | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        | "application/rtf" => DOCUMENT,
        "application/vnd.oasis.opendocument.presentation"
        | "application/vnd.ms-powerpoint"
        | "application/vnd.openxmlformats-officedocument.presentationml.presentation" => SLIDES,
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    let short = long.split(" (").next().unwrap_or(long);
    let without = |end: &str| short.strip_suffix(end).filter(|rest| !rest.is_empty());
    let short = match (without(" document"), without(" source code")) {
        (Some(rest), _) => rest.to_owned(),
        (_, Some(rest)) => format!("{rest} source"),
        _ => short.to_owned(),
    };
    if short.is_empty() {
        long.to_owned()
    } else {
        short
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{folder, put};

    #[test]
    fn descriptions_are_cut_to_their_point() {
        for (mime, long, short) in [
            ("text/plain", "Plain text document", "Text"),
            ("text/markdown", "Markdown document", "Markdown"),
            ("text/csv", "CSV document", "Spreadsheet"),
            ("text/rust", "Rust source code", "Rust source"),
            ("image/png", "PNG image", "PNG image"),
            ("x/y", "Disk image (raw)", "Disk image"),
            ("x/y", " document", " document"),
        ] {
            assert_eq!(short_kind(mime, long), short);
        }
    }

    #[test]
    fn without_a_database_common_files_are_known() {
        let at = folder("known-types");
        let types = Types::load(&Folders::below(&at));
        for (name, mime, short) in [
            ("photo.JPG", "image/jpeg", "JPEG image"),
            ("a.tar.gz", "application/x-compressed-tar", "Tar archive"),
            ("notes.md", "text/markdown", "Markdown"),
            ("main.rs", "text/rust", "Rust source"),
            ("Makefile", "text/x-makefile", "Makefile"),
            (
                "setup.exe",
                "application/vnd.microsoft.portable-executable",
                "Program for Windows",
            ),
            ("x.unknown", UNKNOWN, "UNKNOWN File"),
        ] {
            assert_eq!(types.of_name(name, Shape::File), mime);
            assert_eq!(types.short(name, Shape::File), short);
        }
        assert!(types.is_a("text/rust", "text/plain") && types.is_a("image/png", "image/*"));
        let picture = at.join("picture");
        put(&picture, b"\x89PNG\r\n\x1a\n...");
        assert_eq!(types.of_path(&picture), "image/png");
        let text = at.join("text");
        put(&text, "hello\n");
        assert_eq!(types.of_path(&text), "text/plain");
        assert_eq!(types.of_path(&at.join("none")), UNKNOWN);
    }
}
