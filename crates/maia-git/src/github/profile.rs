//! What GitHub says about the person who is signed in, and what they did lately.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use maia_base::time;
use serde_json::Value;

use super::badges::Badge;

/// Rows kept of what was done lately.
const MOST_ITEMS: usize = 80;
/// Languages that are named.
const MOST_LANGUAGES: usize = 5;
/// Days of the year that is shown, and some.
const MOST_DAYS: usize = 400;

/// Who it is, their year, and their repositories. Only GitHub's fields that are drawn.
pub(super) const WHO: &str = "\
    query { viewer { id login name bio pronouns location company websiteUrl createdAt \
    avatarUrl(size: 192) status { message } \
    followers(first: 3) { totalCount nodes { login avatarUrl(size: 64) } } \
    following { totalCount } \
    organizations(first: 6) { nodes { login avatarUrl(size: 64) } } \
    contributionsCollection { contributionCalendar { totalContributions weeks { \
    contributionDays { date weekday contributionCount contributionLevel } } } } \
    repositories(first: 30, ownerAffiliations: OWNER, \
    orderBy: {field: PUSHED_AT, direction: DESC}) { totalCount nodes { \
    nameWithOwner createdAt url \
    languages(first: 6, orderBy: {field: SIZE, direction: DESC}) { \
    edges { size node { name color } } } \
    releases(first: 2, orderBy: {field: CREATED_AT, direction: DESC}) { \
    nodes { name tagName createdAt url } } } } } }";

/// Their last commits in the eight repositories pushed to last.
pub(super) const LATELY: &str = "\
    query($id: ID!) { viewer { repositories(first: 8, ownerAffiliations: OWNER, \
    orderBy: {field: PUSHED_AT, direction: DESC}) { nodes { nameWithOwner \
    defaultBranchRef { target { ... on Commit { history(first: 15, author: {id: $id}) { \
    nodes { oid messageHeadline committedDate url } } } } } } } } }";

/// What a row of the timeline is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    /// A commit of theirs.
    Commit,
    /// A release of a repository.
    Release,
    /// A repository was made.
    Created,
}

/// A row of the timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// What it is about.
    pub kind: ItemKind,
    /// "Keep the lamp lit", "Released Lamp 0.1.0", "Created lamp".
    pub title: String,
    /// The repository: "owner/name".
    pub repository: String,
    /// When, in seconds since 1970.
    pub time: i64,
    /// The commit's name, for a commit.
    pub hash: Option<String>,
    /// Its page on GitHub, or empty.
    pub address: String,
}

impl Item {
    /// The repository without its owner.
    pub fn short_repository(&self) -> &str {
        last_part(&self.repository)
    }
}

/// An account that is shown by its picture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Person {
    /// Its name on GitHub.
    pub login: String,
    /// Where its picture is, for [`super::Pictures::at`].
    pub picture: String,
}

impl Person {
    /// Its page on GitHub.
    pub fn address(&self) -> String {
        format!("https://github.com/{}", self.login)
    }
}

/// A language of their repositories.
#[derive(Clone, Debug, PartialEq)]
pub struct Language {
    /// "Rust"
    pub name: String,
    /// GitHub's colour for it: red, green, blue.
    pub colour: [u8; 3],
    /// Its part of all the bytes, 0 to 1.
    pub share: f32,
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A day of the year.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    /// "2026-10-27"
    pub date: String,
    /// What they contributed.
    pub count: u32,
    /// How dark it is drawn, 0 to 4.
    pub level: u8,
}

impl Day {
    /// Its year, month and day.
    fn numbers(&self) -> [usize; 3] {
        let mut parts = self.date.split('-').map(str::parse);
        std::array::from_fn(|_| parts.next().and_then(Result::ok).unwrap_or(0))
    }

    /// The month it begins: "Oct" for the first of October.
    pub fn begins(&self) -> Option<&'static str> {
        let [_, month, day] = self.numbers();
        MONTHS
            .get(month.wrapping_sub(1))
            .copied()
            .filter(|_| day == 1)
    }

    /// "21 contributions on Oct 26, 2026"
    pub fn label(&self) -> String {
        let [year, month, day] = self.numbers();
        let month = MONTHS.get(month.wrapping_sub(1)).unwrap_or(&"");
        let count = match self.count {
            0 => "No contributions".to_owned(),
            count => maia_base::say::count(count as usize, "contribution", "contributions"),
        };
        format!("{count} on {month} {day}, {year}")
    }
}

/// Everything the page shows. What GitHub left out is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    /// The name in addresses.
    pub login: String,
    /// The name they go by.
    pub name: String,
    /// A line about them.
    pub bio: String,
    /// "she/her"
    pub pronouns: String,
    /// Where they are.
    pub location: String,
    /// Whom they work with.
    pub company: String,
    /// Their website, as they typed it.
    pub website: String,
    /// What they set as their status.
    pub status: String,
    /// Where their picture is.
    pub picture: String,
    /// When they joined, in seconds since 1970; 0 when it isn't known.
    pub joined: i64,
    /// How many follow them.
    pub followers: u64,
    /// How many they follow.
    pub following: u64,
    /// How many repositories they have.
    pub repositories: u64,
    /// The last three followers.
    pub faces: Vec<Person>,
    /// Up to six organisations.
    pub organisations: Vec<Person>,
    /// The largest languages, the largest first.
    pub languages: Vec<Language>,
    /// The days of the year, the oldest first.
    pub days: Vec<Day>,
    /// The place of the first day in its week; 0 is Sunday.
    pub first_weekday: usize,
    /// Contributions of the whole year.
    pub contributions: u64,
    /// What they did, the last first.
    pub items: Vec<Item>,
    /// Their achievements.
    pub badges: Vec<Badge>,
    /// Their repositories on this computer, by "owner/name" in small letters.
    pub(super) clones: HashMap<String, PathBuf>,
}

impl Profile {
    /// The work tree of a repository on this computer.
    pub fn clone_of(&self, repository: &str) -> Option<&Path> {
        let found = self.clones.get(&repository.to_lowercase());
        found.map(PathBuf::as_path)
    }

    /// "Joined April 2019"
    pub fn joined(&self) -> Option<String> {
        (self.joined > 0).then(|| format!("Joined {}", time::format(self.joined, "%B %Y")))
    }

    /// The page with the people who follow them.
    pub fn followers_address(&self) -> String {
        format!("https://github.com/{}?tab=followers", self.login)
    }

    /// The page of one of their achievements.
    pub fn badge_address(&self, badge: &Badge) -> String {
        let (login, id) = (&self.login, &badge.id);
        format!("https://github.com/{login}?achievement={id}&tab=achievements")
    }

    /// Puts the answers together. `None` when the first is no answer about a person.
    pub(super) fn of(who: &Value, lately: Option<&Value>, badges: Vec<Badge>) -> Option<Self> {
        let mut profile = Self::parse(who)?;
        profile.items.extend(lately.into_iter().flat_map(commits));
        profile
            .items
            .sort_by_key(|item| std::cmp::Reverse(item.time));
        profile.items.truncate(MOST_ITEMS);
        profile.badges = badges;
        Some(profile)
    }

    fn parse(answer: &Value) -> Option<Self> {
        let person = answer.pointer("/data/viewer")?;
        let login = text(person, "/login");
        let is_login = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
        if login.is_empty() || !login.bytes().all(is_login) {
            return None;
        }
        let bio = text(person, "/bio");
        let mut profile = Self {
            name: text(person, "/name"),
            bio: bio.split_whitespace().collect::<Vec<_>>().join(" "),
            pronouns: text(person, "/pronouns"),
            location: text(person, "/location"),
            company: text(person, "/company"),
            website: text(person, "/websiteUrl"),
            status: text(person, "/status/message"),
            picture: text(person, "/avatarUrl"),
            joined: seconds(&text(person, "/createdAt")).unwrap_or(0),
            followers: number(person, "/followers/totalCount"),
            following: number(person, "/following/totalCount"),
            repositories: number(person, "/repositories/totalCount"),
            faces: people(person, "/followers/nodes"),
            organisations: people(person, "/organizations/nodes"),
            login,
            ..Self::default()
        };
        profile.read_year(person);
        let since = profile.days.first().and_then(|day| seconds(&day.date));
        profile.read_repositories(person, since.unwrap_or(0));
        Some(profile)
    }

    fn read_year(&mut self, person: &Value) {
        let year = "/contributionsCollection/contributionCalendar";
        self.contributions = number(person, &format!("{year}/totalContributions"));
        let days = list(person, &format!("{year}/weeks"))
            .iter()
            .flat_map(|week| list(week, "/contributionDays"));
        for day in days.take(MOST_DAYS) {
            if self.days.is_empty() {
                self.first_weekday = number(day, "/weekday").min(6) as usize;
            }
            let level = match &*text(day, "/contributionLevel") {
                "FIRST_QUARTILE" => 1,
                "SECOND_QUARTILE" => 2,
                "THIRD_QUARTILE" => 3,
                "FOURTH_QUARTILE" => 4,
                _ => 0,
            };
            self.days.push(Day {
                date: text(day, "/date"),
                count: number(day, "/contributionCount")
                    .try_into()
                    .unwrap_or(u32::MAX),
                level,
            });
        }
    }

    fn read_repositories(&mut self, person: &Value, since: i64) {
        let mut sizes: Vec<(String, [u8; 3], u64)> = Vec::new();
        for repository in list(person, "/repositories/nodes") {
            let full = text(repository, "/nameWithOwner");
            let short = last_part(&full).to_owned();
            for language in list(repository, "/languages/edges") {
                let (name, size) = (text(language, "/node/name"), number(language, "/size"));
                match sizes.iter_mut().find(|(known, ..)| *known == name) {
                    Some((.., all)) => *all = all.saturating_add(size),
                    None => sizes.push((name, colour(&text(language, "/node/color")), size)),
                }
            }
            let mut add = |kind, title, of: &Value| {
                let time = seconds(&text(of, "/createdAt")).filter(|&time| time >= since);
                self.items.extend(time.map(|time| Item {
                    kind,
                    title,
                    repository: full.clone(),
                    time,
                    hash: None,
                    address: web_address(of),
                }));
            };
            for release in list(repository, "/releases/nodes") {
                let name = [text(release, "/name"), text(release, "/tagName")];
                let name = name.into_iter().find(|n| !n.is_empty()).unwrap_or_default();
                let says_which = name.to_lowercase().contains(&short.to_lowercase());
                let title = if says_which {
                    format!("Released {name}")
                } else {
                    format!("Released {short} {name}")
                };
                add(ItemKind::Release, title, release);
            }
            add(ItemKind::Created, format!("Created {short}"), repository);
        }
        sizes.sort_by_key(|(.., size)| std::cmp::Reverse(*size));
        let all: f64 = sizes.iter().map(|(.., size)| *size as f64).sum();
        self.languages = sizes
            .into_iter()
            .take(MOST_LANGUAGES)
            .map(|(name, colour, size)| Language {
                name,
                colour,
                share: (size as f64 / all.max(1.0)) as f32,
            })
            .collect();
    }
}

/// The commits in the answer to [`LATELY`].
fn commits(answer: &Value) -> Vec<Item> {
    let mut found = Vec::new();
    for repository in list(answer, "/data/viewer/repositories/nodes") {
        for commit in list(repository, "/defaultBranchRef/target/history/nodes") {
            let hash = text(commit, "/oid");
            let is_hash = hash.len() >= 40 && hash.bytes().all(|b| b.is_ascii_hexdigit());
            let Some(time) = seconds(&text(commit, "/committedDate")) else {
                continue;
            };
            found.push(Item {
                kind: ItemKind::Commit,
                title: text(commit, "/messageHeadline"),
                repository: text(repository, "/nameWithOwner"),
                time,
                hash: is_hash.then_some(hash),
                address: web_address(commit),
            });
        }
    }
    found
}

fn last_part(full: &str) -> &str {
    full.rsplit('/').next().unwrap_or(full)
}

fn text(value: &Value, at: &str) -> String {
    let text = value.pointer(at).and_then(Value::as_str);
    text.unwrap_or_default().trim().to_owned()
}

fn number(value: &Value, at: &str) -> u64 {
    value.pointer(at).and_then(Value::as_u64).unwrap_or(0)
}

fn list<'a>(value: &'a Value, at: &str) -> &'a [Value] {
    let list = value.pointer(at).and_then(Value::as_array);
    list.map(Vec::as_slice).unwrap_or_default()
}

/// The address of something's page; nothing but one on the web is ever opened.
fn web_address(of: &Value) -> String {
    let address = text(of, "/url");
    if address.starts_with("https://") {
        address
    } else {
        String::new()
    }
}

fn people(value: &Value, at: &str) -> Vec<Person> {
    let person = |value: &Value| Person {
        login: text(value, "/login"),
        picture: text(value, "/avatarUrl"),
    };
    let people = list(value, at).iter().map(person);
    people.filter(|person| !person.login.is_empty()).collect()
}

/// "#dea584"; grey for a language without a colour.
fn colour(hex: &str) -> [u8; 3] {
    let digits = hex.strip_prefix('#').filter(|digits| digits.len() == 6);
    let value = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
    let [_, red, green, blue] = value.unwrap_or(0x80_80_80).to_be_bytes();
    [red, green, blue]
}

/// Seconds since 1970 of GitHub's "2026-10-27T04:04:12Z", or of a date alone.
pub(super) fn seconds(told: &str) -> Option<i64> {
    let part = |from: usize, to: usize| -> Option<i64> {
        let digits = told.get(from..to)?;
        let is_number = digits.bytes().all(|byte| byte.is_ascii_digit());
        digits.parse().ok().filter(|_| is_number)
    };
    let (year, month, day) = (part(0, 4)?, part(5, 7)?, part(8, 10)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let clock = |from| part(from, from + 2).unwrap_or(0);
    let days = time::day_of(year, month, day);
    Some(days * 86_400 + clock(11) * 3600 + clock(14) * 60 + clock(17))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::github::tests::{LATELY_ANSWER, WHO_ANSWER};

    fn answer(told: &str) -> Value {
        serde_json::from_str(told).unwrap()
    }

    #[test]
    fn a_profile_is_read_from_its_answer() {
        let who = answer(WHO_ANSWER);
        let profile = Profile::of(&who, None, Vec::new()).unwrap();
        assert_eq!((&*profile.login, &*profile.name), ("ana-lima", "Ana Lima"));
        assert_eq!(profile.bio, "Writes small tools for quiet machines.");
        assert_eq!((&*profile.company, &*profile.status), ("", "On a train"));
        assert_eq!((profile.followers, profile.following), (1204, 12));
        assert_eq!((profile.repositories, profile.contributions), (3, 1318));
        assert_eq!(profile.joined().as_deref(), Some("Joined April 2019"));
        assert_eq!(profile.faces.len(), 2);
        assert_eq!(
            profile.organisations[0].address(),
            "https://github.com/tinyco"
        );
        assert_eq!((profile.days.len(), profile.first_weekday), (4, 3));
        assert_eq!(profile.days[2].level, 4);
        assert_eq!(profile.days[0].label(), "No contributions on Oct 24, 2025");
        assert_eq!(profile.days[1].label(), "1 contribution on Oct 25, 2025");
        assert_eq!(profile.days[2].label(), "21 contributions on Oct 26, 2025");
        let titles: Vec<&str> = profile.items.iter().map(|item| &*item.title).collect();
        // What is older than the year that is shown is left out.
        let expected = ["Released Lamp 0.1.0", "Created lamp", "Released notes v2"];
        assert_eq!(titles, expected);
        let languages: Vec<_> = profile
            .languages
            .iter()
            .map(|l| (&*l.name, l.share))
            .collect();
        assert_eq!(languages, [("Rust", 0.75), ("Shell", 0.25)]);
        assert_eq!(profile.languages[0].colour, [0xde, 0xa5, 0x84]);
        assert_eq!(profile.languages[1].colour, [0x80; 3], "none was told");
    }

    #[test]
    fn commits_come_between_the_rest_by_time() {
        let profile = Profile::of(
            &answer(WHO_ANSWER),
            Some(&answer(LATELY_ANSWER)),
            Vec::new(),
        );
        let items = profile.unwrap().items;
        assert!(items.windows(2).all(|two| two[0].time >= two[1].time));
        assert_eq!(items.len(), 5);
        assert_eq!(items[0].title, "Keep the lamp lit");
        assert_eq!(items[0].short_repository(), "lamp");
        assert_eq!(items[0].hash.as_ref().map(String::len), Some(40));
        let strange = items.iter().find(|item| item.title == "Strange").unwrap();
        assert_eq!((&strange.hash, &*strange.address), (&None, ""));
    }

    #[test]
    fn other_answers_are_no_profile() {
        for other in [
            json!({"errors": [{"message": "Bad credentials"}]}),
            json!({"data": {"viewer": {"login": ""}}}),
            json!({"data": {"viewer": {"login": "a/b?c"}}}),
            json!([]),
        ] {
            assert_eq!(Profile::of(&other, None, Vec::new()), None);
        }
        // One that lacks everything else still is one.
        let bare = json!({"data": {"viewer": {"login": "a", "repositories": 3}}});
        assert!(Profile::of(&bare, Some(&json!({"data": null})), Vec::new()).is_some());
    }

    #[test]
    fn times_are_read_as_github_writes_them() {
        for (told, time) in [
            ("1970-01-01T00:00:00Z", Some(0)),
            ("2000-03-01T00:00:00Z", Some(951_868_800)),
            ("2024-02-29T12:00:00Z", Some(1_709_208_000)),
            ("2026-10-27", Some(1_793_059_200)),
            ("2026-13-27", None),
            ("+026-10-27", None),
            ("soon", None),
        ] {
            assert_eq!(seconds(told), time, "{told}");
        }
    }
}
