//! What is beside the history: a commit, or two of them compared, with the files that changed
//! and their changes, and a file as it was.

mod as_of;
mod bar;
mod head;
mod keys;
mod menu;
mod rows;

use maia_base::{Wake, say};
use maia_git::Repository;
use maia_git::changed::ChangedFile;
use maia_git::commit::{Between, Details, details, files_between, is_picture};
use maia_git::compare::{Comparison, Order, Since, compare};
use maia_git::history::{Commit, RefKind};
use maia_git::job::{Job, Outcome};
use maia_git::tree::{Tree, TreeRow};

pub use as_of::AsOf;
pub use bar::{Around, BAR};
pub use keys::scroll_lines;
pub use menu::{act, danger, lead_to, tell_of};
pub use rows::{Place, counts, file_name, in_words, letter, sign, view};

use super::diff::Seen;

/// Changes that stay open at once. Past them the first that was opened folds.
const MOST_OPEN: usize = 24;

/// The pictures of a commit that are open from the start.
const MOST_PICTURES: usize = 4;

/// The commits of one side of a comparison that are listed.
const MOST_COMMITS: usize = 200;

/// More commits than this are folded at first.
const FEW_COMMITS: usize = 10;

/// What is known of a commit from the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub hash: String,
    pub subject: String,
    pub author: String,
    pub email: String,
    pub time: i64,
    pub parents: Vec<String>,
    /// The names that stand on it, such as branches.
    pub refs: Vec<Ref>,
}

/// A name of a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ref {
    pub kind: RefKind,
    pub name: String,
    /// The remotes that have it at the same place.
    pub on_remotes: Vec<String>,
}

impl Told {
    /// What the list says of `commit`.
    pub fn of(commit: Commit<'_>) -> Self {
        Self {
            hash: commit.hash().to_owned(),
            subject: commit.subject().to_owned(),
            author: commit.author().to_owned(),
            email: commit.email().to_owned(),
            time: commit.time(),
            parents: commit.parents().map(str::to_owned).collect(),
            refs: refs(commit),
        }
    }
}

/// The names that stand on `commit`.
pub fn refs(commit: Commit<'_>) -> Vec<Ref> {
    let labels = commit.labels().into_iter();
    labels
        .map(|label| Ref {
            kind: label.at.kind,
            name: label.at.name.to_owned(),
            on_remotes: label.on_remotes.iter().map(|&it| it.to_owned()).collect(),
        })
        .collect()
}

/// Two commits that are compared.
pub struct Two {
    /// What the person called them, the old one first.
    pub names: [String; 2],
    known: Option<Result<Comparison, String>>,
    reading: Option<Job<std::io::Result<Comparison>>>,
    since: Since,
    /// Whether the commits of the old side and of the new one are folded.
    folded: [bool; 2],
}

/// What is shown.
pub enum About {
    /// A commit.
    One(Told),
    /// Everything between two.
    Two(Box<Two>),
}

/// A file whose change is open.
struct Open {
    file: usize,
    seen: Option<Seen>,
    reading: Option<Job<Seen>>,
}

/// A row of what is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// Everything above the files.
    Head,
    /// The heading of the commits only the new side has, or the old one.
    Side(bool),
    /// One of them.
    Of(bool, usize),
    /// Some of them are not listed.
    More(bool),
    /// How many files there are, and how they are shown.
    Files,
    /// A folder of them and how deep it lies.
    Folder(usize, u16),
    File(usize, u16),
    /// A row of the change of a file.
    Change(usize, usize),
    /// Room below a change.
    Gap(usize),
}

/// What is beside the history.
pub struct Reader {
    repository: Repository,
    wake: Wake,
    /// What it is about.
    pub about: About,
    between: Option<Between>,
    details: Option<Result<Details, String>>,
    reading: Option<Job<std::io::Result<Details>>>,
    tree: Option<Tree>,
    is_by_folder: bool,
    /// The file the keyboard is at.
    at: usize,
    open: Vec<Open>,
    /// The file whose change has all the room.
    large: Option<usize>,
    /// A file as it was, over everything else.
    pub as_of: Option<AsOf>,
    is_side: bool,
    wraps: bool,
    /// How far lines are moved to the left, and how far they could be.
    across: f32,
    lines: Vec<Line>,
    /// Counts what changes the rows.
    version: u64,
}

impl Reader {
    fn new(repository: &Repository, wake: &Wake, about: About, is_side: bool) -> Self {
        Self {
            repository: repository.clone(),
            wake: wake.clone(),
            about,
            between: None,
            details: None,
            reading: None,
            tree: None,
            is_by_folder: true,
            at: 0,
            open: Vec::new(),
            large: None,
            as_of: None,
            is_side,
            wraps: false,
            across: 0.0,
            lines: vec![Line::Head],
            version: 0,
        }
    }

    /// Opens a commit of the list.
    pub fn commit(of: &Repository, wake: &Wake, commit: Commit<'_>, is_side: bool) -> Self {
        let mut reader = Self::new(of, wake, About::One(Told::of(commit)), is_side);
        reader.read(Between::commit(commit));
        reader
    }

    /// Compares two commits by the names a person gave them, the one of `order` first.
    pub fn compare(
        of: &Repository,
        wake: &Wake,
        names: [String; 2],
        order: Order,
        is_side: bool,
    ) -> Self {
        let (repository, [old, new]) = (of.clone(), names.clone());
        let job = Job::ask("compare", wake, move |cancel| {
            compare(&repository.until(cancel), &old, &new, order)
        });
        let two = Two {
            names,
            known: None,
            reading: Some(job),
            since: Since::TheSplit,
            folded: [false; 2],
        };
        Self::new(of, wake, About::Two(Box::new(two)), is_side)
    }

    /// The commit that is shown, unless it is a comparison.
    pub fn told(&self) -> Option<&Told> {
        match &self.about {
            About::One(told) => Some(told),
            About::Two(_) => None,
        }
    }

    /// Asks which files changed between two commits.
    fn read(&mut self, between: Between) {
        let (repository, of) = (self.repository.clone(), between.clone());
        let is_one = self.told().is_some();
        self.reading = Some(Job::ask("commit", &self.wake, move |cancel| {
            let repository = repository.until(cancel);
            if is_one {
                details(&repository, &of)
            } else {
                files_between(&repository, &of)
            }
        }));
        self.between = Some(between);
        self.open.clear();
        self.large = None;
        self.at = 0;
    }

    /// Takes in what was read. True when there was anything.
    pub fn poll(&mut self) -> bool {
        let mut news = false;
        if let About::Two(two) = &mut self.about
            && let Some(done) = finished(&mut two.reading)
        {
            news = true;
            let known = done.map_err(|why| say::error(&why));
            let between = known.as_ref().ok().map(|known| {
                two.folded = [&known.old, &known.new].map(|side| side.count > FEW_COMMITS);
                if known.is_swapped {
                    two.names.reverse();
                }
                if !known.has_split() {
                    two.since = Since::TheOldSide;
                }
                known.between(two.since)
            });
            two.known = Some(known);
            if let Some(between) = between {
                self.read(between);
            }
        }
        if let Some(done) = finished(&mut self.reading) {
            news = true;
            let known = done.map_err(|why| say::error(&why));
            self.tree = known.as_ref().ok().and_then(|it| Tree::of(&it.files));
            self.details = Some(known);
            self.unfold_first();
        }
        for open in &mut self.open {
            if let Some(mut seen) = finished(&mut open.reading) {
                seen.turn(self.is_side);
                open.seen = Some(seen);
                news = true;
            }
        }
        news |= self.as_of.as_mut().is_some_and(AsOf::poll);
        if news {
            self.lay();
        }
        news
    }

    /// Whether something is still being read.
    #[cfg(any(test, feature = "pictures"))]
    pub fn is_busy(&self) -> bool {
        let is_comparing = matches!(&self.about, About::Two(two) if two.reading.is_some());
        is_comparing
            || self.reading.is_some()
            || self.open.iter().any(|open| open.reading.is_some())
            || self.as_of.as_ref().is_some_and(AsOf::is_busy)
    }

    fn found(&self) -> Option<&Details> {
        self.details.as_ref()?.as_ref().ok()
    }

    /// The file the keyboard is at.
    pub fn at(&self) -> usize {
        self.at
    }

    fn file(&self, at: usize) -> Option<&ChangedFile> {
        self.found()?.files.get(at)
    }

    fn comparison(&self) -> Option<&Comparison> {
        match &self.about {
            About::Two(two) => two.known.as_ref()?.as_ref().ok(),
            About::One(_) => None,
        }
    }

    fn seen(&self, file: usize) -> Option<&Seen> {
        let open = self.open.iter().find(|open| open.file == file)?;
        open.seen.as_ref()
    }

    /// Lists the rows anew.
    fn lay(&mut self) {
        self.version += 1;
        let mut lines = Vec::new();
        if let Some(large) = self.large {
            self.lay_change(large, &mut lines);
            self.lines = lines;
            return;
        }
        lines.push(Line::Head);
        if let About::Two(two) = &self.about
            && let Some(Ok(known)) = &two.known
        {
            for (is_new, folded) in [(true, two.folded[1]), (false, two.folded[0])] {
                let side = if is_new { &known.new } else { &known.old };
                if side.count == 0 {
                    continue;
                }
                lines.push(Line::Side(is_new));
                if folded {
                    continue;
                }
                let listed = side.commits().take(MOST_COMMITS).count();
                lines.extend((0..listed).map(|at| Line::Of(is_new, at)));
                if listed < side.count {
                    lines.push(Line::More(is_new));
                }
            }
        }
        if let Some(found) = self.found() {
            lines.push(Line::Files);
            let tree = self.tree.as_ref().filter(|_| self.is_by_folder);
            let rows = match tree {
                Some(tree) => tree.rows(),
                None => (0..found.files.len())
                    .map(|at| (TreeRow::File(at), 0))
                    .collect(),
            };
            for (row, depth) in rows {
                match row {
                    TreeRow::Folder(at) => lines.push(Line::Folder(at, depth)),
                    TreeRow::File(at) => {
                        lines.push(Line::File(at, depth));
                        self.lay_change(at, &mut lines);
                    }
                }
            }
        }
        self.lines = lines;
    }

    fn lay_change(&self, file: usize, lines: &mut Vec<Line>) {
        let Some(seen) = self.seen(file) else { return };
        lines.extend((0..seen.rows()).map(|row| Line::Change(file, row)));
        lines.push(Line::Gap(file));
    }

    fn is_open(&self, file: usize) -> bool {
        self.open.iter().any(|open| open.file == file)
    }

    /// Reads the change of a file, unless that is done or under way.
    fn unfold(&mut self, file: usize) {
        if self.is_open(file) {
            return;
        }
        let of = self.file(file).cloned().zip(self.between.clone());
        let Some((changed, between)) = of else { return };
        if self.open.len() >= MOST_OPEN {
            self.open.remove(0);
        }
        let (repository, is_side) = (self.repository.clone(), self.is_side);
        let job = Job::ask("change", &self.wake, move |cancel| {
            Seen::read(&repository.until(cancel), &between, &changed, is_side)
        });
        self.open.push(Open {
            file,
            seen: None,
            reading: Some(job),
        });
    }

    /// Opens what the person would open first: the only change there is, and the first few
    /// pictures, which say at once what became of them.
    fn unfold_first(&mut self) {
        let files = self.order();
        let is_only = files.len() == 1;
        let is_first = |it: &ChangedFile| is_only || is_picture(&it.path);
        let first = files
            .into_iter()
            .filter(|&at| self.file(at).is_some_and(is_first));
        for file in first.take(MOST_PICTURES).collect::<Vec<_>>() {
            self.unfold(file);
        }
    }

    /// Opens the change of a file below it, or folds it.
    fn toggle(&mut self, file: usize) {
        self.at = file;
        if self.is_open(file) {
            self.open.retain(|open| open.file != file);
        } else {
            self.unfold(file);
        }
        self.lay();
    }

    /// Gives the change of a file all the room, or takes it back.
    fn show_large(&mut self, file: Option<usize>) {
        if let Some(file) = file {
            self.at = file;
            self.unfold(file);
        }
        self.large = file;
        self.across = 0.0;
        self.lay();
    }

    /// Whether the change of one file has all the room.
    pub fn is_large(&self) -> bool {
        self.large.is_some() || self.as_of.is_some()
    }

    /// Shows changes side by side, or in one column.
    pub fn turn(&mut self, is_side: bool) {
        if self.is_side == is_side {
            return;
        }
        self.is_side = is_side;
        self.across = 0.0;
        for open in &mut self.open {
            if let Some(seen) = &mut open.seen {
                seen.turn(is_side);
            }
        }
        self.lay();
    }

    /// Whether everything a comparison finds is shown, or only what came since the split.
    fn show_since(&mut self, since: Since) {
        let About::Two(two) = &mut self.about else {
            return;
        };
        if two.since == since {
            return;
        }
        two.since = since;
        let between = two.known.as_ref().and_then(|known| known.as_ref().ok());
        if let Some(between) = between.map(|known| known.between(since)) {
            self.read(between);
            self.lay();
        }
    }

    fn fold_side(&mut self, is_new: bool) {
        if let About::Two(two) = &mut self.about
            && let Some(folded) = two.folded.get_mut(usize::from(is_new))
        {
            *folded = !*folded;
        }
        self.lay();
    }

    fn group(&mut self, by_folder: bool) {
        self.is_by_folder = by_folder;
        self.lay();
    }

    fn fold(&mut self, folder: usize) {
        if let Some(tree) = &mut self.tree {
            tree.toggle(folder);
        }
        self.lay();
    }

    fn wrap(&mut self) {
        self.wraps = !self.wraps;
        self.across = 0.0;
        self.version += 1;
    }

    /// The files in the order they are listed.
    fn order(&self) -> Vec<usize> {
        match self.tree.as_ref().filter(|_| self.is_by_folder) {
            Some(tree) => tree.files().collect(),
            None => (0..self.found().map_or(0, |it| it.files.len())).collect(),
        }
    }

    /// The file that comes `by` places after the one the keyboard is at.
    fn neighbour(&self, by: isize) -> Option<usize> {
        let order = self.order();
        let now = order.iter().position(|&at| at == self.at)?;
        order.get(now.checked_add_signed(by)?).copied()
    }
}

/// Takes a job's result, once it is there. One that was lost only leaves its place.
fn finished<T: Send + 'static>(place: &mut Option<Job<T>>) -> Option<T> {
    match place.as_mut()?.take() {
        Outcome::Working => None,
        Outcome::Lost => {
            *place = None;
            None
        }
        Outcome::Done(result) => {
            *place = None;
            Some(result)
        }
    }
}

#[cfg(any(test, feature = "pictures"))]
impl Reader {
    /// Opens the change of the first file whose name ends with `name`.
    pub fn open_named(&mut self, name: &str) {
        let files = self.found().map_or(&[][..], |found| &found.files);
        let is_it = |file: &ChangedFile| file.path.to_string_lossy().ends_with(name);
        if let Some(at) = files.iter().position(is_it) {
            self.toggle(at);
        }
    }

    /// Gives the change of the file the keyboard is at all the room.
    pub fn enlarge(&mut self) {
        self.show_large(Some(self.at));
    }

    /// Shows the file the keyboard is at as of the commit.
    pub fn look_back(&mut self) {
        self.show_as_of(self.at);
    }
}
