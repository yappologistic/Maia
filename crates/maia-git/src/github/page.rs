//! The page of the person's own profile: what was kept of the last time at once, and what
//! GitHub says now as soon as it answers.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use maia_base::Wake;
use maia_base::files::{read_start, write_whole};
use maia_base::paths::home;
use maia_base::tool::{Answer, Tools};
use maia_base::work::Cancel;
use serde_json::Value;

use super::address::is_repository;
use super::badges::{self, Badge};
use super::pictures::origin;
use super::profile::{Item, LATELY, Profile, WHO};
use super::web::{Reply, get};
use crate::changed::files;
use crate::git::Git;
use crate::job::{Job, Outcome, take};
use crate::paths;
use crate::people::ago;
use crate::repository::Repository;

/// Answers older than this are asked for again when the page is shown.
const OLD: Duration = Duration::from_mins(5);
/// The page with the badges is read once a day.
const BADGES_HOLD: Duration = Duration::from_hours(24);
/// An answer of GitHub's is some hundred kilobytes.
const LARGEST_ANSWER: usize = 16 << 20;
const LARGEST_PAGE: usize = 4 << 20;
/// Commits whose files are remembered.
const MOST_FILES: usize = 32;
/// Files of one commit that are remembered; the page shows eight and how many more.
const MOST_OF_ONE: usize = 3_000;

/// Why there is no profile, or no new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trouble {
    /// GitHub's `gh` isn't installed.
    NoProgram,
    /// Nobody is signed in with it.
    SignedOut,
    /// GitHub didn't answer.
    Unreachable,
}

impl Trouble {
    /// What to say in place of the page: what is wrong, and what helps.
    pub fn explained(self) -> [&'static str; 2] {
        match self {
            Self::NoProgram => [
                "Your GitHub profile shows here once GitHub's gh is installed",
                "and signed in with gh auth login.",
            ],
            Self::SignedOut => [
                "Sign in to GitHub with gh auth login",
                "then come back here.",
            ],
            Self::Unreachable => ["GitHub couldn't be reached", "Refresh (F5) to try again."],
        }
    }
}

/// A file that a commit in the timeline changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemFile {
    /// Its path in the repository.
    pub path: String,
    /// Lines added.
    pub added: u32,
    /// Lines removed.
    pub removed: u32,
}

#[derive(Debug)]
enum Files {
    Asked(Job<Vec<ItemFile>>),
    There(Vec<ItemFile>),
}

/// The state of the page.
#[derive(Debug)]
pub struct Page {
    folder: PathBuf,
    tools: Tools,
    wake: Wake,
    profile: Option<Arc<Profile>>,
    trouble: Option<Trouble>,
    updated: Option<SystemTime>,
    asked_at: Option<Instant>,
    reading: Option<Job<Option<(Profile, SystemTime)>>>,
    asking: Option<Job<Result<Profile, Trouble>>>,
    files: HashMap<String, Files>,
}

impl Page {
    /// `folder` keeps the last answers, for the person's eyes only: names of private
    /// repositories are in them.
    pub fn new(folder: PathBuf, tools: &Tools, wake: Wake) -> Self {
        Self {
            folder,
            tools: tools.clone(),
            wake,
            profile: None,
            trouble: None,
            updated: None,
            asked_at: None,
            reading: None,
            asking: None,
            files: HashMap::new(),
        }
    }

    /// The profile, once there is one.
    pub fn profile(&self) -> Option<&Arc<Profile>> {
        self.profile.as_ref()
    }

    /// What went wrong the last time. There may be an older profile all the same.
    pub fn trouble(&self) -> Option<Trouble> {
        self.trouble
    }

    /// Whether GitHub is being asked.
    pub fn is_busy(&self) -> bool {
        self.asking.is_some()
    }

    /// Asks GitHub again. `projects` are the work trees on this computer, among which the
    /// person's repositories are looked for.
    pub fn refresh(&mut self, projects: &[PathBuf]) {
        if self.asking.is_some() {
            return;
        }
        self.asked_at = Some(Instant::now());
        let (folder, tools) = (self.folder.clone(), self.tools.clone());
        let projects = projects.to_vec();
        if self.profile.is_none() {
            let (folder, tools, projects) = (folder.clone(), tools.clone(), projects.clone());
            self.reading = Some(Job::ask("profile kept", &self.wake, move |cancel| {
                let mut profile = read_kept(&folder)?;
                profile.0.clones = clones(&projects, &tools, cancel);
                Some(profile)
            }));
        }
        self.asking = Some(Job::ask("profile", &self.wake, move |cancel| {
            let mut profile = ask(&folder, &tools, cancel)?;
            profile.clones = clones(&projects, &tools, cancel);
            Ok(profile)
        }));
    }

    /// Takes in what has arrived, and asks when that is some minutes ago. To be called while
    /// the page is shown. True when something changed.
    pub fn poll(&mut self, projects: &[PathBuf]) -> bool {
        if self.asked_at.is_none_or(|at| at.elapsed() > OLD) {
            self.refresh(projects);
        }
        let mut is_new = false;
        if let Some(kept) = take(&mut self.reading).flatten()
            && self.profile.is_none()
        {
            self.profile = Some(Arc::new(kept.0));
            self.updated = Some(kept.1);
            is_new = true;
        }
        match take(&mut self.asking) {
            Some(Ok(profile)) => {
                self.profile = Some(Arc::new(profile));
                self.updated = Some(SystemTime::now());
                self.trouble = None;
                // Answers that failed may not fail again.
                self.files.retain(|_, files| match files {
                    Files::Asked(_) => true,
                    Files::There(files) => !files.is_empty(),
                });
                is_new = true;
            }
            Some(Err(trouble)) => {
                self.trouble = Some(trouble);
                is_new = true;
            }
            None => {}
        }
        is_new
    }

    /// The line under the page: "Updated 3 minutes ago".
    pub fn status(&self, now: i64) -> String {
        let (Some(_), Some(updated)) = (&self.profile, self.updated) else {
            return String::new();
        };
        let when = ago(maia_base::time::seconds(updated), now);
        if self.is_busy() {
            "Updating\u{2026}".into()
        } else if self.trouble == Some(Trouble::Unreachable) {
            format!("GitHub couldn't be reached \u{b7} showing what it said {when}")
        } else {
            format!("Updated {when}")
        }
    }

    /// The files that a commit in the timeline changed: from its work tree here if there is
    /// one, else from GitHub. `None` while they are on their way, and for what is no commit.
    pub fn files(&mut self, item: &Item) -> Option<&[ItemFile]> {
        let hash = item.hash.clone()?;
        if !self.files.contains_key(&hash) {
            if self.files.len() >= MOST_FILES {
                self.files.clear();
            }
            let here = self.profile.as_ref()?.clone_of(&item.repository);
            let (here, tools) = (here.map(Path::to_owned), self.tools.clone());
            let (repository, commit) = (item.repository.clone(), hash.clone());
            let job = Job::ask("profile files", &self.wake, move |cancel| {
                let here = here.and_then(|root| {
                    let repository = Repository::around(&root, &tools)?.until(cancel);
                    files_here(&repository, &commit)
                });
                let found = here.or_else(|| files_there(&tools, &repository, &commit, cancel));
                found.unwrap_or_default()
            });
            self.files.insert(hash.clone(), Files::Asked(job));
        }
        let files = self.files.get_mut(&hash)?;
        if let Files::Asked(job) = files {
            match job.take() {
                Outcome::Working => return None,
                Outcome::Done(found) => *files = Files::There(found),
                Outcome::Lost => *files = Files::There(Vec::new()),
            }
        }
        match files {
            Files::There(files) => Some(files),
            Files::Asked(_) => None,
        }
    }
}

/// Asks `gh`. It never asks back, and tells nobody that there is a newer one.
fn gh(tools: &Tools, args: &[&str], cancel: &Cancel) -> Option<Answer> {
    let tool = tools
        .tool("gh")
        .ok()?
        .args(args)
        // Not in a work tree, whose settings it would read.
        .within(home().ancestors().last().unwrap_or(&home()))
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1")
        .timeout(Duration::from_secs(30))
        .most_output(LARGEST_ANSWER)
        .cancel(cancel);
    tool.run().ok()
}

/// One question in GitHub's own language, with the account it is about.
fn question(tools: &Tools, text: &str, id: Option<&str>, cancel: &Cancel) -> Option<Answer> {
    let text = format!("query={text}");
    let id = id.map(|id| format!("id={id}"));
    let mut args = vec!["api", "graphql", "--hostname", "github.com", "-f", &text];
    if let Some(id) = &id {
        // As the text it is: with -F, one that starts with an @ would be read from a file.
        args.extend(["-f", id]);
    }
    gh(tools, &args, cancel)
}

fn json(answer: &Answer) -> Option<Value> {
    serde_json::from_slice(&answer.out).ok()
}

fn kept_json(folder: &Path, name: &str) -> Option<Value> {
    let bytes = read_start(&folder.join(name), LARGEST_ANSWER as u64)?;
    serde_json::from_slice(&bytes).ok()
}

fn keep(folder: &Path, name: &str, value: &Value) {
    // Only there to be faster the next time.
    let _ = write_whole(&folder.join(name), value.to_string().as_bytes());
}

fn kept_badges(folder: &Path) -> Vec<Badge> {
    let kept = kept_json(folder, "badges.json");
    let kept = kept
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    kept.filter_map(Badge::from_json).collect()
}

/// The answers of the last time, and when that was.
fn read_kept(folder: &Path) -> Option<(Profile, SystemTime)> {
    let who = kept_json(folder, "who.json")?;
    let lately = kept_json(folder, "lately.json");
    let when = fs::metadata(folder.join("who.json"))
        .ok()?
        .modified()
        .ok()?;
    Some((
        Profile::of(&who, lately.as_ref(), kept_badges(folder))?,
        when,
    ))
}

fn ask(folder: &Path, tools: &Tools, cancel: &Cancel) -> Result<Profile, Trouble> {
    if !tools.have("gh") {
        return Err(Trouble::NoProgram);
    }
    let answer = question(tools, WHO, None, cancel).ok_or(Trouble::Unreachable)?;
    let who = json(&answer).filter(|who| Profile::of(who, None, Vec::new()).is_some());
    let Some(who) = who else {
        // Only now: someone can be signed in by a token that gh's settings don't show.
        let user = gh(
            tools,
            &["config", "get", "user", "-h", "github.com"],
            cancel,
        );
        let is_known = user.is_some_and(|user| !user.text().trim().is_empty());
        return Err(if is_known && !answer.complaint.contains("HTTP 401") {
            Trouble::Unreachable
        } else {
            Trouble::SignedOut
        });
    };
    let id = who.pointer("/data/viewer/id").and_then(Value::as_str);
    let lately = question(tools, LATELY, Some(id.unwrap_or_default()), cancel)
        .and_then(|answer| json(&answer))
        .filter(|lately| lately.pointer("/data/viewer/repositories").is_some())
        // One failed question doesn't empty the timeline.
        .or_else(|| kept_json(folder, "lately.json"));
    keep(folder, "who.json", &who);
    if let Some(lately) = &lately {
        keep(folder, "lately.json", lately);
    }
    let badges = badges(folder, &who, tools, cancel);
    Profile::of(&who, lately.as_ref(), badges).ok_or(Trouble::Unreachable)
}

/// The badges as kept, or from the page when that was yesterday.
fn badges(folder: &Path, who: &Value, tools: &Tools, cancel: &Cancel) -> Vec<Badge> {
    let written = fs::metadata(folder.join("badges.json")).and_then(|about| about.modified());
    let is_fresh = written.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < BADGES_HOLD));
    let login = who.pointer("/data/viewer/login").and_then(Value::as_str);
    let (false, Some(login)) = (is_fresh, login) else {
        return kept_badges(folder);
    };
    let address = format!("https://github.com/{login}?tab=achievements");
    let Reply::Found(page) = get(tools, &address, LARGEST_PAGE, cancel) else {
        return kept_badges(folder);
    };
    let found = badges::read(&String::from_utf8_lossy(&page));
    let list = found.iter().map(Badge::to_json).collect();
    keep(folder, "badges.json", &Value::Array(list));
    found
}

/// The work trees by the repository on github.com they came from, in small letters.
fn clones(projects: &[PathBuf], tools: &Tools, cancel: &Cancel) -> HashMap<String, PathBuf> {
    let mut found = HashMap::new();
    for project in projects {
        if cancel.is_cancelled() {
            break;
        }
        let Some(repository) = Repository::around(project, tools) else {
            continue;
        };
        let repository = repository.until(cancel);
        if let Some((owner, name)) = origin(&repository) {
            let full = format!("{owner}/{name}").to_lowercase();
            found
                .entry(full)
                .or_insert_with(|| repository.root().to_owned());
        }
    }
    found
}

/// The files of a commit that is in a work tree here.
fn files_here(repository: &Repository, hash: &str) -> Option<Vec<ItemFile>> {
    let git = Git::open(repository).ok()?;
    let commit = git.commit(hash).ok()??;
    let args = [
        "diff-tree",
        "--no-commit-id",
        "--root",
        "-m",
        "--first-parent",
    ];
    let args: Vec<&str> = args.into_iter().chain([&*commit]).collect();
    let files = files(&git, &args).ok()?.into_iter().take(MOST_OF_ONE);
    let file = |file: crate::changed::ChangedFile| ItemFile {
        added: file.lines.map_or(0, |lines| lines.added),
        removed: file.lines.map_or(0, |lines| lines.removed),
        path: paths::text(&file.path),
    };
    Some(files.map(file).collect())
}

/// The files of a commit as GitHub tells them.
fn files_there(
    tools: &Tools,
    repository: &str,
    hash: &str,
    cancel: &Cancel,
) -> Option<Vec<ItemFile>> {
    let is_hash = hash.len() >= 7 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_repository(repository) || !is_hash {
        return None;
    }
    let path = format!("repos/{repository}/commits/{hash}");
    let answer = gh(tools, &["api", "--hostname", "github.com", &path], cancel)?;
    let answer = json(&answer)?;
    let files = answer.get("files")?.as_array()?;
    let file = |file: &Value| {
        let lines = |of: &str| {
            let lines = file.get(of).and_then(Value::as_u64).unwrap_or(0);
            lines.try_into().unwrap_or(u32::MAX)
        };
        Some(ItemFile {
            path: file.get("filename")?.as_str()?.to_owned(),
            added: lines("additions"),
            removed: lines("deletions"),
        })
    };
    Some(files.iter().take(MOST_OF_ONE).filter_map(file).collect())
}

#[cfg(test)]
mod tests {
    use maia_base::folder::Rights;

    use super::*;
    use crate::github::tests::{BADGES, LATELY_ANSWER, WHO_ANSWER};
    use crate::testing::Fixture;

    /// `gh` and `curl` that answer like GitHub does, and keep what they were asked.
    fn stand_ins(at: &Fixture) {
        for (name, text) in [
            ("who", WHO_ANSWER),
            ("lately", LATELY_ANSWER),
            ("page", BADGES),
            (
                "files",
                r#"{"files":[{"filename":"a/b.rs","additions":3,"deletions":1}]}"#,
            ),
        ] {
            fs::write(at.outside(name), text).unwrap();
        }
        let folder = at.outside("");
        let folder = paths::text(&folder);
        at.program(
            "gh",
            &format!(
                "cd '{folder}'; echo \"$*\" | cut -c1-90 >> asked\n\
                 case $* in\n\
                 'config get user'*) cat user 2>/dev/null || exit 1;;\n\
                 *'id=U_example') cat lately;;\n\
                 *graphql*) [ -e offline ] && {{ cat offline >&2; exit 1; }}; cat who;;\n\
                 *repos/ana-lima/lamp/commits/abc*) cat files;;\n\
                 *) exit 1;; esac"
            ),
        );
        at.program(
            "curl",
            &format!("cd '{folder}'; echo curl >> asked; cat page; printf '\\n200'"),
        );
    }

    fn page(at: &Fixture) -> Page {
        Page::new(at.outside("cache"), &at.tools(), Wake::none())
    }

    fn wait(page: &mut Page, projects: &[PathBuf], until: impl Fn(&Page) -> bool) {
        let begun = Instant::now();
        while !until(page) {
            assert!(begun.elapsed() < Duration::from_secs(20), "{page:?}");
            page.poll(projects);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn the_page_is_there_at_once_the_second_time() {
        let at = Fixture::new();
        stand_ins(&at);
        let mut first = page(&at);
        wait(&mut first, &[], |page| page.profile().is_some());
        let profile = first.profile().unwrap().clone();
        assert_eq!((profile.items.len(), profile.badges.len()), (5, 3));
        assert_eq!(first.status(maia_base::time::now()), "Updated just now");
        // Private names are in it: nobody else can read it.
        for name in ["who.json", "lately.json", "badges.json"] {
            let about = crate::versions::look(&at.outside("cache").join(name)).unwrap();
            let is_private = |rights: Rights| rights.mode & 0o777 == 0o600;
            assert!(about.rights.is_none_or(is_private), "{name}");
        }
        fs::write(at.outside("offline"), "error connecting to api.github.com").unwrap();
        fs::write(at.outside("user"), "ana-lima\n").unwrap();
        let mut second = page(&at);
        wait(&mut second, &[], |page| page.trouble().is_some());
        wait(&mut second, &[], |page| page.profile().is_some());
        assert_eq!(second.profile(), Some(&profile));
        assert_eq!(second.trouble(), Some(Trouble::Unreachable));
        let status = second.status(maia_base::time::now());
        assert!(
            status.starts_with("GitHub couldn't be reached \u{b7} showing"),
            "{status}"
        );
        let asked = fs::read_to_string(at.outside("asked")).unwrap();
        assert_eq!(asked.matches("curl").count(), 1, "badges once a day");
    }

    #[test]
    fn what_is_missing_is_said() {
        let at = Fixture::new();
        let trouble = |at: &Fixture| {
            let mut page = page(at);
            wait(&mut page, &[], |page| page.trouble().is_some());
            page.trouble().unwrap()
        };
        assert_eq!(trouble(&at), Trouble::NoProgram);
        stand_ins(&at);
        fs::write(
            at.outside("offline"),
            "To get started, please run: gh auth login",
        )
        .unwrap();
        assert_eq!(trouble(&at), Trouble::SignedOut);
        fs::write(at.outside("user"), "ana-lima\n").unwrap();
        assert_eq!(trouble(&at), Trouble::Unreachable);
        fs::write(at.outside("offline"), "gh: Bad credentials (HTTP 401)").unwrap();
        assert_eq!(trouble(&at), Trouble::SignedOut);
    }

    #[test]
    fn files_of_a_commit_come_from_here_or_from_github() {
        let at = Fixture::new();
        stand_ins(&at);
        let hash = at.commit("here.txt", "a\nb\n", "Here");
        at.git(&[
            "remote",
            "add",
            "origin",
            "git@github.com:Ana-Lima/Lamp.git",
        ]);
        let mut page = page(&at);
        let projects = [at.root().to_owned(), at.outside("gone")];
        wait(&mut page, &projects, |page| page.profile().is_some());
        let profile = page.profile().unwrap().clone();
        assert_eq!(profile.clone_of("ana-lima/lamp"), Some(at.root()));
        let mut files = |item: &Item| {
            let begun = Instant::now();
            loop {
                if let Some(files) = page.files(item) {
                    return files.to_vec();
                }
                assert!(begun.elapsed() < Duration::from_secs(20));
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        // Not in the clone yet, so GitHub is asked.
        let there = ItemFile {
            path: "a/b.rs".into(),
            added: 3,
            removed: 1,
        };
        assert_eq!(files(&profile.items[0]), [there]);
        let own = Item {
            hash: Some(hash),
            ..profile.items[0].clone()
        };
        let here = ItemFile {
            path: "here.txt".into(),
            added: 2,
            removed: 0,
        };
        assert_eq!(files(&own), [here], "the first commit of all");
        let elsewhere = Item {
            repository: "ana-lima/lamp/../../user".into(),
            hash: Some("abd".repeat(13)),
            ..own
        };
        assert_eq!(files(&elsewhere), []);
    }
}
