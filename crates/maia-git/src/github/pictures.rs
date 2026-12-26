//! People's pictures from GitHub, each fetched once and kept for a week.
//!
//! One of GitHub's own addresses says whose picture it is. Any other author is looked up once,
//! through a commit of theirs, and only when the work tree came from github.com. That there is
//! no picture is kept as well, so nobody is asked about more than once a week.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use maia_base::Wake;
use maia_base::files::{read_start, write_whole};
use maia_base::tool::Tools;
use maia_base::work::{Cancel, Pool, lock};
use serde_json::Value;

use super::address::{self, SIZE, Source, is_known, source};
use super::web::{Reply, get};
use crate::git::Git;
use crate::hash::name_of;
use crate::job::{Job, Outcome};
use crate::repository::Repository;

/// How long an answer holds, a picture or none.
const HOLDS: Duration = Duration::from_hours(7 * 24);
/// Files that nobody looked at for so long are deleted.
const FORGOTTEN: Duration = Duration::from_hours(60 * 24);
/// Questions at once.
const AT_ONCE: usize = 3;
/// A picture at the sizes asked for is a tenth of this at most.
const LARGEST: usize = 1 << 20;
/// GitHub answers about sixty questions an hour to a stranger. Once it says no it is left
/// alone for so long; pictures themselves still come.
const LEFT_ALONE: Duration = Duration::from_mins(20);
/// People in memory: many screens of authors at some kilobytes each.
const MOST_KNOWN: usize = 1_000;
/// Those who wait for their turn. What scrolled past long ago is asked for again when it is
/// back in sight.
const MOST_WAITING: usize = 200;
/// Work trees whose remote is known.
const MOST_ORIGINS: usize = 64;

#[derive(Debug)]
enum State {
    Asked,
    There(Arc<[u8]>),
    /// There is none, or none to be had now.
    Missing,
}

#[derive(Debug, PartialEq, Eq)]
enum Found {
    Picture(Vec<u8>),
    /// GitHub says that there is none.
    None,
    /// Not now. It is asked again the next time Maia runs.
    Failed,
    /// GitHub says that these are too many questions.
    TooMany,
}

type Origin = Option<(String, String)>;

#[derive(Debug)]
enum Origins {
    Asked(Job<Origin>),
    Known(Origin),
}

impl Origins {
    /// Takes in the answer. True when it has just come.
    fn is_known_now(&mut self) -> bool {
        let Self::Asked(job) = self else { return false };
        *self = match job.take() {
            Outcome::Working => return false,
            Outcome::Done(known) => Self::Known(known),
            Outcome::Lost => Self::Known(None),
        };
        true
    }
}

/// Pictures by author or by address. Off until switched on; while off it reads nothing and
/// asks nothing.
#[derive(Debug)]
pub struct Pictures {
    folder: PathBuf,
    tools: Tools,
    wake: Wake,
    pool: Pool,
    is_on: bool,
    /// Ends every question of the time before it was last switched off.
    until_off: Cancel,
    known: HashMap<String, State>,
    origins: HashMap<PathBuf, Origins>,
    found: Arc<Mutex<Vec<(String, Found)>>>,
    /// Something came since [`Self::poll`] was last asked.
    is_new: bool,
    /// Until when no question about a commit is asked.
    left_alone: Arc<Mutex<Option<Instant>>>,
}

impl Pictures {
    /// `folder` keeps the pictures, by names that don't say whose they are.
    pub fn new(folder: PathBuf, tools: &Tools, wake: Wake) -> Self {
        Self {
            folder,
            tools: tools.clone(),
            wake,
            pool: Pool::new("pictures", AT_ONCE),
            is_on: false,
            until_off: Cancel::new(),
            known: HashMap::new(),
            origins: HashMap::new(),
            found: Arc::default(),
            is_new: false,
            left_alone: Arc::default(),
        }
    }

    /// Switches it on or off. Off, every question stops at once and the pictures go from the
    /// memory; the files stay, so that on again nothing new is asked.
    pub fn switch(&mut self, on: bool) {
        if on == self.is_on {
            return;
        }
        self.is_on = on;
        if on {
            let folder = self.folder.clone();
            self.pool
                .run(move || forget_old(&folder, SystemTime::now()));
        } else {
            self.pool.clear();
            self.until_off.cancel();
            self.until_off = Cancel::new();
            self.found = Arc::default();
            self.left_alone = Arc::default();
            self.known.clear();
            self.origins.clear();
        }
    }

    /// Whether it is on.
    pub fn is_on(&self) -> bool {
        self.is_on
    }

    /// The picture of a commit's author, as a file's bytes, once there is one; asked for when
    /// it is wanted for the first time. Cheap enough for every row of every frame.
    pub fn of_author(
        &mut self,
        email: &str,
        commit: &str,
        repository: &Repository,
    ) -> Option<Arc<[u8]>> {
        if !self.is_on || email.trim().is_empty() {
            return None;
        }
        self.take_in();
        let key = name_of(email.trim().to_lowercase().as_bytes());
        if !self.known.contains_key(&key) {
            let source = if is_known(email) {
                source(email, commit, None)
            } else {
                source(email, commit, self.origin(repository)?.as_ref())
            }?;
            if matches!(source, Source::Commit(_)) && self.is_left_alone() {
                return None;
            }
            self.ask(&key, source);
        }
        self.there(&key)
    }

    /// The picture at an address that GitHub gave, `size` pixels across.
    pub fn at(&mut self, address: &str, size: u32) -> Option<Arc<[u8]>> {
        if !self.is_on {
            return None;
        }
        self.take_in();
        let address = address::sized(address, size)?;
        let key = name_of(address.as_bytes());
        if !self.known.contains_key(&key) {
            self.ask(&key, Source::Picture(address));
        }
        self.there(&key)
    }

    fn there(&self, key: &str) -> Option<Arc<[u8]>> {
        match self.known.get(key) {
            Some(State::There(picture)) => Some(picture.clone()),
            _ => None,
        }
    }

    fn is_left_alone(&self) -> bool {
        lock(&self.left_alone).is_some_and(|until| Instant::now() < until)
    }

    /// Takes in what has come. True when someone whose picture was asked for may have one now.
    pub fn poll(&mut self) -> bool {
        self.take_in();
        for origin in self.origins.values_mut() {
            self.is_new |= origin.is_known_now();
        }
        std::mem::take(&mut self.is_new)
    }

    fn take_in(&mut self) {
        let found = std::mem::take(&mut *lock(&self.found));
        self.is_new |= !found.is_empty();
        for (key, found) in found {
            let state = match found {
                Found::Picture(picture) => State::There(picture.into()),
                Found::None | Found::Failed => State::Missing,
                // Forgotten, so that it is asked for when it is in sight after the wait.
                Found::TooMany => {
                    self.known.remove(&key);
                    continue;
                }
            };
            self.known.insert(key, state);
        }
    }

    /// Where a work tree came from, once that is known.
    fn origin(&mut self, repository: &Repository) -> Option<Origin> {
        let root = repository.root();
        if !self.origins.contains_key(root) {
            if self.origins.len() >= MOST_ORIGINS {
                self.origins.clear();
            }
            let of = repository.clone();
            let job = Job::ask("git origin", &self.wake, move |cancel| {
                origin(&of.until(cancel))
            });
            self.origins.insert(root.to_owned(), Origins::Asked(job));
        }
        let origin = self.origins.get_mut(root)?;
        self.is_new |= origin.is_known_now();
        match origin {
            Origins::Known(known) => Some(known.clone()),
            Origins::Asked(_) => None,
        }
    }

    fn ask(&mut self, key: &str, source: Source) {
        if self.known.len() >= MOST_KNOWN {
            self.known.retain(|_, state| matches!(state, State::Asked));
        }
        if self.pool.waiting() >= MOST_WAITING {
            self.pool.clear();
            self.known.retain(|_, state| !matches!(state, State::Asked));
        }
        self.known.insert(key.to_owned(), State::Asked);
        let (key, folder, tools) = (key.to_owned(), self.folder.clone(), self.tools.clone());
        let (off, wake) = (self.until_off.clone(), self.wake.clone());
        let (found, left_alone) = (self.found.clone(), self.left_alone.clone());
        self.pool.run_first(move || {
            let get = |address: &str| {
                let is_question = address.starts_with("https://api.");
                let until = *lock(&left_alone);
                if is_question && until.is_some_and(|until| Instant::now() < until) {
                    return Reply::Status(429);
                }
                get(&tools, address, LARGEST, &off)
            };
            let picture = find(&folder, &key, &source, &get, SystemTime::now());
            if picture == Found::TooMany {
                *lock(&left_alone) = Some(Instant::now() + LEFT_ALONE);
            }
            if !off.is_cancelled() {
                lock(&found).push((key, picture));
                wake.wake();
            }
        });
    }
}

/// The repository on github.com that a work tree came from.
pub(super) fn origin(repository: &Repository) -> Origin {
    let git = Git::open(repository).ok()?;
    let told = git.line(["remote", "get-url", "origin"]).ok()??;
    address::repository(&told)
}

/// The two files that an answer is kept in: the picture, or that there is none.
fn kept(folder: &Path, key: &str) -> [PathBuf; 2] {
    [
        folder.join(format!("{key}.img")),
        folder.join(format!("{key}.none")),
    ]
}

/// Whether a file's answer still holds. A clock that was set back doesn't make it hold longer.
fn holds(path: &Path, now: SystemTime) -> bool {
    age(path, now).is_some_and(|age| age < HOLDS)
}

/// How far a file's time is from now, in either direction.
fn age(path: &Path, now: SystemTime) -> Option<Duration> {
    let written = fs::symlink_metadata(path).ok()?.modified().ok()?;
    let age = now.duration_since(written);
    Some(age.unwrap_or_else(|ahead| ahead.duration()))
}

/// Finds one picture: kept, or asked for and kept.
fn find(
    folder: &Path,
    key: &str,
    source: &Source,
    get: &dyn Fn(&str) -> Reply,
    now: SystemTime,
) -> Found {
    let [picture, none] = kept(folder, key);
    if holds(&none, now) {
        return Found::None;
    }
    let old = read_start(&picture, LARGEST as u64).filter(|bytes| is_picture(bytes));
    if let Some(old) = &old
        && holds(&picture, now)
    {
        return Found::Picture(old.clone());
    }
    match ask(source, get) {
        Found::Picture(new) => {
            // Without a place to keep it, it is still a picture.
            let _ = write_whole(&picture, &new);
            let _ = fs::remove_file(&none);
            Found::Picture(new)
        }
        Found::None => {
            let _ = write_whole(&none, b"");
            let _ = fs::remove_file(&picture);
            Found::None
        }
        // A picture of last week is better than none.
        other => old.map_or(other, Found::Picture),
    }
}

fn ask(source: &Source, get: &dyn Fn(&str) -> Reply) -> Found {
    let address = match source {
        Source::Picture(address) => address.clone(),
        Source::Commit(question) => match get(question) {
            Reply::Found(answer) => match of_commit(&answer) {
                Ok(Some(address)) => address,
                Ok(None) => return Found::None,
                Err(NoAnswer) => return Found::Failed,
            },
            Reply::Status(403 | 429) => return Found::TooMany,
            // GitHub doesn't have the commit: it was never sent, or the repository is private.
            Reply::Status(404 | 409 | 422) => return Found::None,
            _ => return Found::Failed,
        },
    };
    match get(&address) {
        Reply::Found(picture) if is_picture(&picture) => Found::Picture(picture),
        Reply::Status(404) => Found::None,
        _ => Found::Failed,
    }
}

/// It is not about a commit.
#[derive(Debug, PartialEq, Eq)]
struct NoAnswer;

/// The picture of the author in GitHub's answer about a commit; `None` when no account has the
/// address.
fn of_commit(answer: &[u8]) -> Result<Option<String>, NoAnswer> {
    let answer: Value = serde_json::from_slice(answer).map_err(|_| NoAnswer)?;
    let commit = answer.get(0).unwrap_or(&answer);
    commit.get("sha").ok_or(NoAnswer)?;
    let address = commit.pointer("/author/avatar_url").and_then(Value::as_str);
    Ok(address.and_then(|address| address::sized(address, SIZE)))
}

/// Whether the bytes begin like a picture of the kinds GitHub has, and not like a page that
/// says what went wrong.
fn is_picture(bytes: &[u8]) -> bool {
    let starts: [&[u8]; 3] = [b"\x89PNG\r\n\x1a\n", b"\xff\xd8\xff", b"GIF8"];
    starts.iter().any(|start| bytes.starts_with(start))
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
}

/// Deletes what was not asked for again in a long time.
fn forget_old(folder: &Path, now: SystemTime) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let is_ours = path.extension().is_some_and(|e| e == "img" || e == "none");
        if is_ours && age(&path, now).is_some_and(|age| age > FORGOTTEN) {
            // One that stays is tried again the next time.
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::testing::Fixture;

    const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n and the rest";
    const DAY: Duration = Duration::from_hours(24);

    fn answer(author: &str) -> Vec<u8> {
        format!(r#"[{{"sha":"0123abc","author":{author}}}]"#).into_bytes()
    }

    #[test]
    fn the_answer_about_a_commit_names_the_picture() {
        let named = answer(r#"{"avatar_url":"https://avatars.githubusercontent.com/u/7?v=4"}"#);
        let address = "https://avatars.githubusercontent.com/u/7?v=4&s=96";
        assert_eq!(of_commit(&named), Ok(Some(address.into())));
        assert_eq!(
            of_commit(&answer("null")),
            Ok(None),
            "nobody has that address"
        );
        let elsewhere = answer(r#"{"avatar_url":"https://example.com/me.png"}"#);
        assert_eq!(of_commit(&elsewhere), Ok(None));
        for other in [
            r#"{"message":"API rate limit"}"#,
            "[]",
            "no json",
            "null",
            "\"x\"",
        ] {
            assert_eq!(of_commit(other.as_bytes()), Err(NoAnswer), "{other}");
        }
    }

    #[test]
    fn a_picture_is_asked_for_once_a_week() {
        let at = Fixture::new();
        let folder = at.outside("cache");
        let source = Source::Picture("https://avatars.githubusercontent.com/u/1?s=96".into());
        let (asked, reply) = (RefCell::new(0), RefCell::new(PICTURE.to_vec()));
        let get = |_: &str| {
            *asked.borrow_mut() += 1;
            match &**reply.borrow() {
                b"" => Reply::Nothing,
                other => Reply::Found(other.to_vec()),
            }
        };
        let now = SystemTime::now();
        let find_at = |now| find(&folder, "key", &source, &get, now);
        let there = Found::Picture(PICTURE.to_vec());
        assert_eq!(find_at(now), there);
        assert_eq!(find_at(now + 6 * DAY), there);
        assert_eq!(*asked.borrow(), 1);
        // Old, and nobody answers: better than none.
        *reply.borrow_mut() = Vec::new();
        assert_eq!(find_at(now + 8 * DAY), there);
        assert_eq!(find_at(now - 8 * DAY), there, "the clock was set back");
        assert_eq!(*asked.borrow(), 3);
        *reply.borrow_mut() = b"<html>Sign in to this network</html>".to_vec();
        assert_eq!(find(&folder, "other", &source, &get, now), Found::Failed);
        assert_eq!(
            fs::read_dir(&folder).unwrap().count(),
            1,
            "that is not kept"
        );
        forget_old(&folder, now + 59 * DAY);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        forget_old(&folder, now + 61 * DAY);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    }

    #[test]
    fn that_there_is_none_is_kept_and_a_refusal_is_not() {
        let at = Fixture::new();
        let folder = at.outside("cache");
        let source = Source::Commit("https://api.github.com/x".into());
        let now = SystemTime::now();
        for (reply, found, is_kept) in [
            (Some(403), Found::TooMany, false),
            (Some(429), Found::TooMany, false),
            (Some(500), Found::Failed, false),
            (None, Found::Failed, false),
            (Some(422), Found::None, true),
        ] {
            let get = |_: &str| reply.map_or(Reply::Nothing, Reply::Status);
            assert_eq!(find(&folder, "key", &source, &get, now), found);
            assert_eq!(kept(&folder, "key")[1].exists(), is_kept);
        }
        let never = |_: &str| -> Reply { panic!("it was known") };
        assert_eq!(find(&folder, "key", &source, &never, now), Found::None);
    }

    /// `curl` that answers from a table, and keeps what it was asked.
    fn curl(at: &Fixture, answers: &str) {
        let asked = crate::paths::text(&at.outside("asked"));
        let script = format!(
            "for address; do :; done; echo \"$address\" >> '{asked}'\n\
             case $address in\n{answers}\n*) printf '\\n000';; esac"
        );
        at.program("curl", &script);
    }

    fn asked(at: &Fixture) -> Vec<String> {
        let asked = fs::read_to_string(at.outside("asked")).unwrap_or_default();
        asked.lines().map(str::to_owned).collect()
    }

    fn wait(pictures: &mut Pictures, mut ask: impl FnMut(&mut Pictures) -> bool) {
        let begun = Instant::now();
        while !ask(pictures) {
            assert!(begun.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn authors_get_their_pictures_and_only_when_asked_to() {
        let at = Fixture::new();
        let hash = at.commit("a.txt", "a\n", "Start");
        at.git(&[
            "remote",
            "add",
            "origin",
            "git@github.com:octo-org/demo.git",
        ]);
        curl(
            &at,
            "*api.github.com*) printf '%s\\n200' '[{\"sha\":\"1\",\"author\":{\"avatar_url\":\
             \"https://avatars.githubusercontent.com/u/7\"}}]';;\n\
             *avatars*) printf '\\211PNG\\r\\n\\032\\n %s\\n200' \"$address\";;",
        );
        let repository = at.repository();
        let mut pictures = Pictures::new(at.outside("cache"), &at.tools(), Wake::none());
        let ada = |p: &mut Pictures| p.of_author("Ada@example.com", &hash, &repository);
        for _ in 0..3 {
            assert_eq!(ada(&mut pictures), None);
        }
        assert!(
            asked(&at).is_empty() && !at.outside("cache").exists(),
            "it is off"
        );
        pictures.switch(true);
        wait(&mut pictures, |p| ada(p).is_some());
        assert_eq!(asked(&at).len(), 2);
        assert!(asked(&at)[0].contains(&format!("/octo-org/demo/commits?sha={hash}")));
        let own = "7+x@users.noreply.github.com";
        wait(&mut pictures, |p| {
            p.of_author(own, "", &repository).is_some()
        });
        let sized = "https://avatars.githubusercontent.com/u/9";
        while pictures.poll() {}
        assert_eq!(pictures.at(sized, 64), None);
        wait(&mut pictures, Pictures::poll);
        assert!(pictures.at(sized, 64).is_some());
        assert!(!pictures.poll(), "that was told already");
        assert!(asked(&at).contains(&format!("{sized}?s=64")));
        assert_eq!(pictures.at("https://example.com/x.png", 64), None);
        let before = asked(&at).len();
        pictures.switch(false);
        assert_eq!(ada(&mut pictures), None);
        pictures.switch(true);
        wait(&mut pictures, |p| ada(p).is_some());
        assert_eq!(asked(&at).len(), before, "it was kept");
    }

    #[test]
    fn github_is_left_alone_when_it_says_so() {
        let at = Fixture::new();
        let hash = at.commit("a.txt", "a\n", "Start");
        at.git(&[
            "remote",
            "add",
            "origin",
            "https://github.com/octo-org/demo",
        ]);
        curl(&at, "*api.github.com*) printf 'no\\n403';;");
        let repository = at.repository();
        let mut pictures = Pictures::new(at.outside("cache"), &at.tools(), Wake::none());
        pictures.switch(true);
        // Everyone in view is asked for at once, and those still waiting then are let be.
        let all = |p: &mut Pictures| {
            for name in 'a'..='m' {
                let email = format!("{name}@example.com");
                assert_eq!(p.of_author(&email, &hash, &repository), None);
            }
        };
        wait(&mut pictures, |p| {
            all(p);
            p.is_left_alone()
        });
        all(&mut pictures);
        wait(&mut pictures, |p| {
            p.take_in();
            !p.known.values().any(|state| matches!(state, State::Asked))
        });
        assert!(asked(&at).len() <= AT_ONCE, "{:?}", asked(&at));
    }
}
