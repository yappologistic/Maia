//! Who last changed each line of a file.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::time::Duration;

use maia_base::tool::Tool;

use crate::git::{Git, settled};
use crate::repository::{Repository, odd};

/// What git says about a file of a million lines.
const MOST_OUTPUT: usize = 256 << 20;
/// Files with more lines than this have no blame.
const MOST_LINES: usize = 10_000_000;
/// git goes through the whole history of the file.
const PATIENCE: Duration = Duration::from_secs(120);

/// A commit that some line of a file is from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineCommit {
    /// Its full name, all zeros for lines that are not committed.
    pub hash: String,
    /// Who wrote it.
    pub author: String,
    /// Their address.
    pub email: String,
    /// When, in seconds since 1970.
    pub time: i64,
    /// The first line of its message.
    pub subject: String,
}

impl LineCommit {
    /// Whether it is a commit: lines changed in the files alone are from none.
    pub fn is_committed(&self) -> bool {
        !self.hash.bytes().all(|digit| digit == b'0')
    }
}

/// The commit of every line of a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blame {
    commits: Vec<LineCommit>,
    lines: Vec<u32>,
}

impl Blame {
    /// The commit of a line, from 0.
    pub fn line(&self, at: usize) -> Option<&LineCommit> {
        self.commits.get(*self.lines.get(at)? as usize)
    }

    /// Whether a line is from another commit than the one above it, so that a run of lines
    /// need be named once.
    pub fn begins(&self, at: usize) -> bool {
        at == 0 || self.lines.get(at) != self.lines.get(at - 1)
    }

    /// How many lines have one.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Whether the file has no lines.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The commits, each once.
    pub fn commits(&self) -> &[LineCommit] {
        &self.commits
    }
}

/// The name of a file without settings that git knows on every system.
const NONE: &str = "/dev/null";

/// Reads the blame of a file, given by its full path. Blocks: for a worker.
pub fn blame(repository: &Repository, file: &Path) -> io::Result<Blame> {
    let path = repository
        .relative(file)
        .ok_or_else(|| odd("Not in this repository"))?;
    let git = Git::open(repository)?;
    let ask = |git: Tool| {
        let git = git.most_output(MOST_OUTPUT).timeout(PATIENCE);
        let git = git.args(["blame", "--porcelain", "--no-textconv", "--"]);
        git.arg(path).run()
    };
    let mut answer = ask(git.read()?)?;
    if !answer.ok() && answer.complaint.contains("object name list") {
        // Many people have a list of commits to pass over in their settings for every
        // repository, and git gives up where one has no such list. Of their other settings only
        // how lines end matters here: without that no line would be the one that was committed.
        let ends = git.settings.value("core.autocrlf").unwrap_or("false");
        let alone = git.read()?.arg("-c").arg(format!("core.autocrlf={ends}"));
        let alone = alone.env("GIT_CONFIG_GLOBAL", NONE);
        answer = ask(alone.env("GIT_CONFIG_NOSYSTEM", "1"))?;
    }
    if answer.complaint.contains("no such path") || answer.complaint.contains("no such ref") {
        return Err(odd("Not committed"));
    }
    parse(&settled(answer)?).ok_or_else(|| odd("Can't read who changed this file"))
}

/// For each line a heading (hash, line then, line now), what there is to say of the commit the
/// first time it comes up, and the line itself after a tab.
fn parse(out: &[u8]) -> Option<Blame> {
    let mut blame = Blame::default();
    let mut known: HashMap<Vec<u8>, u32> = HashMap::new();
    let mut current = None;
    for line in out.split(|&byte| byte == b'\n') {
        if line.first().is_none_or(|&byte| byte == b'\t') {
            continue;
        }
        let (word, rest) =
            crate::guard::split_at(line, memchr::memchr(b' ', line)).unwrap_or((line, b""));
        let text = || String::from_utf8_lossy(rest).into_owned();
        if word.len() >= 40 && word.iter().all(u8::is_ascii_hexdigit) {
            let at = *known.entry(word.to_vec()).or_insert_with(|| {
                blame.commits.push(LineCommit {
                    hash: String::from_utf8_lossy(word).into_owned(),
                    ..LineCommit::default()
                });
                blame.commits.len() as u32 - 1
            });
            current = Some(at as usize);
            let number = text().split(' ').nth(1)?.parse::<usize>().ok()?;
            if number == 0 || number > MOST_LINES {
                return None;
            }
            if blame.lines.len() < number {
                blame.lines.resize(number, at);
            }
            *blame.lines.get_mut(number - 1)? = at;
            continue;
        }
        let Some(commit) = current.and_then(|at: usize| blame.commits.get_mut(at)) else {
            continue;
        };
        match word {
            b"author" => commit.author = text(),
            b"author-mail" => text()
                .trim_matches(['<', '>'])
                .clone_into(&mut commit.email),
            b"author-time" => commit.time = text().parse().unwrap_or(0),
            b"summary" => commit.subject = text(),
            _ => {}
        }
    }
    Some(blame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths;
    use crate::testing::Fixture;
    use maia_testkit::cases;

    #[test]
    fn every_line_has_its_commit() {
        let at = Fixture::new();
        let first = at.commit("a.txt", "one\ntwo\nthree\n", "First");
        at.commit("a.txt", "one\nTWO\nthree\n", "Second\n\nWith more to say.");
        at.write("a.txt", "one\nTWO\nthree\nfour\n");
        let blame = blame(&at.repository(), &at.root().join("a.txt")).unwrap();
        let subjects: Vec<&str> = (0..4).map(|n| &*blame.line(n).unwrap().subject).collect();
        assert_eq!(subjects[..3], ["First", "Second", "First"]);
        assert_eq!((blame.len(), blame.commits().len()), (4, 3));
        let line = blame.line(0).unwrap();
        assert_eq!((&line.hash, line.is_committed()), (&first, true));
        assert_eq!(
            (&*line.author, &*line.email),
            ("Ada Lovelace", "ada@example.com")
        );
        assert!(!blame.line(3).unwrap().is_committed());
        assert!(blame.begins(0) && blame.begins(1) && blame.begins(3));
        assert!(blame.line(4).is_none());
    }

    #[test]
    fn what_has_no_blame_says_so() {
        let at = Fixture::new();
        at.commit("a.txt", "one\n", "First");
        at.write("new.txt", "x\n");
        let of = |path: &Path| blame(&at.repository(), path).unwrap_err().to_string();
        assert_eq!(of(&at.root().join("new.txt")), "Not committed");
        assert_eq!(of(&at.outside("settings")), "Not in this repository");
    }

    #[test]
    fn a_missing_list_of_commits_to_pass_over_is_passed_over() {
        let at = Fixture::new();
        at.commit("a.txt", "one\n", "First");
        let settings = at.outside("settings");
        let mut text = std::fs::read_to_string(&settings).unwrap();
        text += "[blame]\n\tignoreRevsFile = gone\n[core]\n\tautocrlf = true\n";
        std::fs::write(&settings, text).unwrap();
        at.write("a.txt", "one\r\n");
        let file = at.root().join("a.txt");
        assert!(blame(&at.repository(), &file).is_err());
        // This one goes by the settings it is told, as git does.
        let real = maia_base::tool::Tools::system().find("git").unwrap();
        at.program(
            "git",
            &format!(
                ": \"${{GIT_CONFIG_GLOBAL:={}}}\"\n\
                 export GIT_CONFIG_GLOBAL GIT_CONFIG_NOSYSTEM=1\nexec '{}' \"$@\"",
                paths::text(&settings),
                paths::text(&real)
            ),
        );
        let blame = blame(&at.repository(), &file).unwrap();
        assert_eq!(blame.line(0).map(|line| &*line.subject), Some("First"));
    }

    #[test]
    fn odd_answers_are_refused_not_believed() {
        let hash = "a".repeat(40);
        assert!(parse(format!("{hash} 1 99999999999 1\n").as_bytes()).is_none());
        assert!(parse(format!("{hash} 1 0\n").as_bytes()).is_none());
        assert!(parse(format!("{hash}\n").as_bytes()).is_none());
        assert_eq!(parse(b"author x\nnonsense\n\n"), Some(Blame::default()));
    }

    #[test]
    fn an_answer_that_came_to_harm_brings_nothing_down() {
        let at = Fixture::new();
        at.commit("a.txt", "one\ntwo\nthree\n", "First");
        at.commit("a.txt", "one\nTWO\nthree\n", "Second");
        let out = at.git(&["blame", "--incremental", "a.txt"]);
        let more = at.git(&["blame", "--porcelain", "a.txt"]);
        cases(300, |dice| {
            let told = if dice.once_in(2) { &out } else { &more };
            if let Some(blame) = parse(&dice.damaged(told.as_bytes())) {
                // Every line that is counted has its commit.
                assert!((0..blame.len()).all(|line| blame.line(line).is_some()));
            }
        });
    }
}
