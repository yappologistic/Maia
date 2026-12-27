//! Commits as they are kept: many in one piece of text, a few numbers for each.

use super::lanes::Row;

/// Commits of one page. Few enough that the first is there at once, many enough that scrolling
/// does not wait for each.
pub(super) const PAGE: usize = 256;
/// The most that is kept of a name, an address or a subject: a line of any screen.
const LONGEST: usize = 1000;
/// The names of the branches and tags on one commit.
const LONGEST_REFS: usize = 16 << 10;

/// What git is asked to say of a commit: its name, its parents, its time and refs, then what a
/// person wrote, which may hold anything. The message after the subject only for a search.
pub(crate) const FORMAT: &str = "--format=%H%x1f%P%x1f%at%x1f%D%x1f%an%x1f%ae%x1f%s";
pub(super) const FORMAT_WITH_BODY: &str =
    "--format=%H%x1f%P%x1f%at%x1f%D%x1f%an%x1f%ae%x1f%s%x1f%b";

/// Where each part of a commit ends in the page's text.
#[derive(Debug)]
struct Place {
    hash: u32,
    hash_ends: u32,
    parents_end: u32,
    refs_end: u32,
    author_ends: u32,
    email_ends: u32,
    subject_ends: u32,
    time: i64,
    row: Row,
}

/// Some commits of a list, in its order.
#[derive(Debug, Default)]
pub(crate) struct Page {
    text: String,
    commits: Vec<Place>,
}

/// One record of git, not yet kept.
pub(crate) struct Record<'a> {
    pub(crate) hash: &'a [u8],
    pub(crate) parents: &'a [u8],
    pub(crate) time: i64,
    refs: &'a [u8],
    pub(crate) author: &'a [u8],
    pub(crate) email: &'a [u8],
    pub(crate) subject: &'a [u8],
    /// The rest of the message, where it was asked for.
    pub(crate) body: &'a [u8],
}

impl<'a> Record<'a> {
    pub(crate) fn parse(record: &'a [u8]) -> Option<Self> {
        let mut parts = record.trim_ascii_start().splitn(8, |&byte| byte == 0x1f);
        let mut next = || parts.next();
        let hash = next()?;
        if hash.len() < 40 || !hash.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        Some(Self {
            hash,
            parents: next()?,
            time: std::str::from_utf8(next()?).ok()?.parse().unwrap_or(0),
            refs: next()?,
            author: next()?,
            email: next()?,
            subject: next()?,
            body: next().unwrap_or_default(),
        })
    }

    pub(crate) fn parent_names(&self) -> impl Iterator<Item = &'a str> + use<'a> {
        let names = std::str::from_utf8(self.parents).unwrap_or_default();
        names.split_ascii_whitespace()
    }

    pub(crate) fn name(&self) -> &'a str {
        std::str::from_utf8(self.hash).unwrap_or_default()
    }
}

/// The records in the output of a `git log -z` that has ended.
pub(crate) fn records(out: &[u8]) -> impl Iterator<Item = Record<'_>> {
    out.split(|&byte| byte == 0).filter_map(Record::parse)
}

impl Page {
    pub(crate) fn len(&self) -> usize {
        self.commits.len()
    }

    pub(crate) fn push(&mut self, record: &Record<'_>, row: Row) {
        let hash = self.text.len() as u32;
        let hash_ends = self.keep(record.hash, LONGEST);
        // An octopus of a thousand arms is a joke; its first arms are enough to draw.
        let parents_end = self.keep(record.parents, 65 * 64);
        let refs_end = self.keep(record.refs, LONGEST_REFS);
        let author_ends = self.keep(record.author, LONGEST);
        let email_ends = self.keep(record.email, LONGEST);
        let subject_ends = self.keep(record.subject, LONGEST);
        self.commits.push(Place {
            hash,
            hash_ends,
            parents_end,
            refs_end,
            author_ends,
            email_ends,
            subject_ends,
            time: record.time,
            row,
        });
    }

    /// Adds the start of `part` to the text and says where it ends.
    fn keep(&mut self, part: &[u8], most: usize) -> u32 {
        let cut = part.len() > most;
        let part = String::from_utf8_lossy(part.get(..most).unwrap_or(part));
        self.text.push_str(&part);
        if cut {
            self.text.push('\u{2026}');
        }
        self.text.len() as u32
    }

    /// The place of the commit called `hash`.
    pub(crate) fn position(&self, hash: &str) -> Option<usize> {
        (0..self.commits.len()).find(|&at| self.get(at).is_some_and(|c| c.hash() == hash))
    }

    pub(crate) fn get(&self, at: usize) -> Option<Commit<'_>> {
        Some(Commit {
            page: &self.text,
            place: self.commits.get(at)?,
        })
    }
}

/// A commit of a list, still in the page it was read into.
#[derive(Clone, Copy, Debug)]
pub struct Commit<'a> {
    page: &'a str,
    place: &'a Place,
}

impl<'a> Commit<'a> {
    fn part(self, from: u32, to: u32) -> &'a str {
        self.page
            .get(from as usize..to as usize)
            .unwrap_or_default()
    }

    /// Its full name.
    pub fn hash(self) -> &'a str {
        self.part(self.place.hash, self.place.hash_ends)
    }

    /// The names of its parents, the one it was made on first.
    pub fn parents(self) -> impl Iterator<Item = &'a str> {
        self.part(self.place.hash_ends, self.place.parents_end)
            .split_ascii_whitespace()
    }

    /// Whether it has more than one parent.
    pub fn is_merge(self) -> bool {
        self.parents().nth(1).is_some()
    }

    /// Who wrote it.
    pub fn author(self) -> &'a str {
        self.part(self.place.refs_end, self.place.author_ends)
    }

    /// Their address.
    pub fn email(self) -> &'a str {
        self.part(self.place.author_ends, self.place.email_ends)
    }

    /// The first line of its message.
    pub fn subject(self) -> &'a str {
        self.part(self.place.email_ends, self.place.subject_ends)
    }

    /// When it was written, in seconds since 1970.
    pub fn time(self) -> i64 {
        self.place.time
    }

    /// Its row of the graph.
    pub fn row(self) -> Row {
        self.place.row
    }

    /// The branches and tags on it, the one HEAD is on first.
    pub fn refs(self) -> impl Iterator<Item = Ref<'a>> {
        self.part(self.place.parents_end, self.place.refs_end)
            .split(", ")
            .filter_map(Ref::parse)
    }

    /// Its refs as few labels: a branch and the remote's branch of the same name on the same
    /// commit are one.
    pub fn labels(self) -> Vec<Label<'a>> {
        let refs: Vec<Ref<'a>> = self.refs().collect();
        let is_local = |at: &Ref<'_>| matches!(at.kind, RefKind::Head | RefKind::Branch);
        let remote_of = |at: &Ref<'a>, branch: &str| {
            let (remote, name) = at.name.split_once('/')?;
            (at.kind == RefKind::Remote && name == branch).then_some(remote)
        };
        let stands_alone = |at: &&Ref<'a>| {
            !refs
                .iter()
                .any(|local| is_local(local) && remote_of(at, local.name).is_some())
        };
        let label = |at: &Ref<'a>| Label {
            at: *at,
            on_remotes: if is_local(at) {
                refs.iter().filter_map(|r| remote_of(r, at.name)).collect()
            } else {
                Vec::new()
            },
        };
        refs.iter().filter(stands_alone).map(label).collect()
    }
}

/// What a name on a commit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefKind {
    /// The branch HEAD is on, or "HEAD" itself when it is on none.
    Head,
    /// A local branch.
    Branch,
    /// A remote's branch, as last fetched: "origin/main".
    Remote,
    /// A tag.
    Tag,
}

/// A name on a commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ref<'a> {
    /// What it is.
    pub kind: RefKind,
    /// Its short name.
    pub name: &'a str,
}

impl<'a> Ref<'a> {
    fn parse(told: &'a str) -> Option<Self> {
        let (kind, name) = if let Some(branch) = told.strip_prefix("HEAD -> refs/heads/") {
            (RefKind::Head, branch)
        } else if told == "HEAD" {
            (RefKind::Head, told)
        } else if let Some(tag) = told.strip_prefix("tag: refs/tags/") {
            (RefKind::Tag, tag)
        } else if let Some(branch) = told.strip_prefix("refs/heads/") {
            (RefKind::Branch, branch)
        } else {
            // The stash and notes are no places in the history, nor is a remote's HEAD.
            let branch = told.strip_prefix("refs/remotes/")?;
            if branch.ends_with("/HEAD") {
                return None;
            }
            (RefKind::Remote, branch)
        };
        Some(Self { kind, name })
    }
}

/// A ref to show, with the remotes that say the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label<'a> {
    /// The ref itself.
    pub at: Ref<'a>,
    /// The remotes whose branch of the same name is on the same commit: "origin".
    pub on_remotes: Vec<&'a str>,
}
