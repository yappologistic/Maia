//! Where runs of the order begin: the letters of names, the months of dates, kinds of files.

use std::cell::RefCell;
use std::rc::Rc;

use maia_base::time;
use maia_fs::listing::Item;
use maia_fs::look::SortKey;

use crate::app::App;
use crate::tab::Tab;

/// The place at which a run begins, and what is said there.
pub type Run = (usize, String);

/// The runs of the list that was drawn last.
#[derive(Default)]
pub struct Runs(RefCell<Option<(Key, Rc<Vec<Run>>)>>);

/// The tab, the state of its list, and what was known then.
type Key = (u64, u64, u64);

const SIZES: [&str; 8] = [
    "Bytes", "1 KB", "10 KB", "100 KB", "1 MB", "10 MB", "100 MB", "1 GB",
];

impl Runs {
    /// Where the runs of `tab` begin. One run is none.
    pub fn of(&self, app: &App, tab: &Tab) -> Rc<Vec<Run>> {
        let known = if tab.settings.sort == SortKey::Type {
            app.learned
        } else {
            0
        };
        let key = (tab.id, tab.version, known);
        if let Some((of, runs)) = &*self.0.borrow()
            && *of == key
        {
            return Rc::clone(runs);
        }
        let runs = Rc::new(find(app, tab));
        *self.0.borrow_mut() = Some((key, Rc::clone(&runs)));
        runs
    }
}

fn find(app: &App, tab: &Tab) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut last: Option<Mark> = None;
    for (place, id) in tab.view.items.iter().enumerate() {
        let Some(mark) = tab
            .item(*id)
            .and_then(|item| mark(app, tab.settings.sort, &item))
        else {
            continue;
        };
        if last.as_ref() == Some(&mark) {
            continue;
        }
        runs.push((place, mark.word(last.as_ref())));
        last = Some(mark);
    }
    if runs.len() < 2 {
        runs.clear();
    }
    runs
}

/// What the items of a run have in common.
#[derive(Clone, Debug, PartialEq)]
enum Mark {
    Letter(char),
    Month(i32, u32),
    Size(&'static str),
    Type(String),
}

impl Mark {
    /// What is said where its run begins, after that of `last`: a date says its year where the
    /// year turns, else its month.
    fn word(&self, last: Option<&Self>) -> String {
        match self {
            Self::Letter(letter) => letter.to_string(),
            Self::Size(size) => (*size).to_owned(),
            Self::Type(kind) => kind.clone(),
            Self::Month(year, month) => match last {
                Some(Self::Month(before, _)) if before == year => {
                    let name = maia_fs::group::MONTHS.get(month.saturating_sub(1) as usize);
                    name.and_then(|name| name.get(..3))
                        .unwrap_or_default()
                        .to_owned()
                }
                _ => year.to_string(),
            },
        }
    }
}

fn mark(app: &App, sort: SortKey, item: &Item<'_>) -> Option<Mark> {
    use maia_fs::facts::Facts;
    let month = |nanos: Option<i64>| {
        let at = time::local(nanos?.div_euclid(1_000_000_000));
        Some(Mark::Month(at.year, at.month))
    };
    match sort {
        SortKey::Name => {
            let first = item.text().chars().find(|letter| !letter.is_whitespace())?;
            let letter = if first.is_alphabetic() {
                first.to_uppercase().next()?
            } else {
                '#'
            };
            Some(Mark::Letter(letter))
        }
        SortKey::Modified => month(item.modified()),
        SortKey::Created => month(item.created()),
        SortKey::Accessed => month(item.accessed()),
        SortKey::Size | SortKey::Type if item.is_folder() => Some(Mark::Size("Folders")),
        SortKey::Size => {
            let digits = item.size().max(1).ilog10() as usize;
            let at = digits.saturating_sub(2).min(SIZES.len() - 1);
            SIZES.get(at).copied().map(Mark::Size)
        }
        SortKey::Type => Some(Mark::Type(app.engines.knowledge.short_type_name(item))),
        _ => None,
    }
}

/// Which of `runs` are said when each word is as wide as `wide` says and the rail is `long` for
/// `count` items: where they crowd, the longest runs keep theirs.
pub fn fitting(
    runs: &[Run],
    count: usize,
    long: f32,
    wide: impl Fn(&str) -> f32,
) -> Vec<(f32, &str)> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a share of a rail to the nearest point"
    )]
    let at = |place: usize| place as f32 / count.saturating_sub(1).max(1) as f32 * long;
    let length = |n: usize| {
        let start = runs.get(n).map_or(0, |run| run.0);
        runs.get(n + 1).map_or(count, |next| next.0) - start
    };
    let mut order: Vec<usize> = (0..runs.len()).collect();
    order.sort_by_key(|n| (std::cmp::Reverse(length(*n)), *n));
    let mut said: Vec<(f32, f32, &str)> = Vec::new();
    for n in order {
        let Some((place, word)) = runs.get(n) else {
            continue;
        };
        let start = at(*place);
        let end = start + wide(word) + 10.0;
        let fits = end <= long + 16.0;
        if fits && said.iter().all(|(a, b, _)| end <= *a || start >= *b) {
            said.push((start, end, word));
        }
    }
    said.sort_by(|a, b| a.0.total_cmp(&b.0));
    said.into_iter()
        .map(|(start, _, word)| (start, word))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(of: &[(usize, &str)]) -> Vec<Run> {
        of.iter()
            .map(|(place, word)| (*place, (*word).to_owned()))
            .collect()
    }

    #[test]
    fn the_longest_runs_are_said_where_they_crowd() {
        let runs = runs(&[(0, "A"), (1, "B"), (2, "C"), (60, "D")]);
        let said = |long: f32| -> Vec<String> {
            let fitting = fitting(&runs, 101, long, |_| 10.0);
            fitting.iter().map(|(_, word)| (*word).to_owned()).collect()
        };
        assert_eq!(said(100.0), ["C", "D"]);
        assert_eq!(said(3000.0), ["A", "B", "C", "D"]);
        assert!(said(0.0).len() <= 1);
    }

    #[test]
    fn a_date_says_the_year_where_it_turns() {
        let (old, new) = (Mark::Month(2023, 12), Mark::Month(2024, 1));
        assert_eq!(new.word(Some(&old)), "2024");
        assert_eq!(new.word(None), "2024");
        assert_eq!(Mark::Month(2024, 2).word(Some(&new)), "Feb");
    }
}
