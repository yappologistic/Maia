//! Which files answer a question.
//!
//! Meaning: how near each passage is to the question, on the scale of this question. That is less
//! the average of its kind, since pictures and texts lie at different distances from the same
//! question, and in standard deviations of them all. Only what stands out counts, so a search can
//! find nothing. Words: those of the question in the name, the folders and the text of a file make
//! up for what a meaning can't hold: names, codes, numbers.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use maia_base::work::Cancel;

use super::files::kind;
use super::index::{Index, Known, dot, in_bytes};
use super::text::{Kind, has_term, is_lookup, kinds, terms};
use crate::parallel::map;

/// How far a passage has to stand out from the rest, in standard deviations.
const STANDS_OUT: f32 = 2.0;
/// The least deviation. A few files that are all alike would be spread over the whole scale.
const LEAST_SPREAD: f64 = 0.02;
/// Passages of a kind it needs to have an average of its own.
const ENOUGH: usize = 20;
/// Pictures nearer to each other than this are the same one saved twice.
const SAME: f32 = 0.99;
/// Files looked at in one go by a thread.
const SHARE: usize = 256;

/// A file that answers.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// The file.
    pub path: PathBuf,
    /// How well it does.
    pub score: f32,
    /// The passage that does, on one line. Empty for a picture.
    pub passage: String,
    /// Whether it is near the best; the others trail far behind.
    pub strong: bool,
}

/// What a question is made of.
struct Question {
    print: Vec<i8>,
    length: f32,
    terms: Vec<String>,
    kinds: Vec<Kind>,
    /// What a meaning that stands out by one counts, and all the words.
    weights: (f32, f32),
}

/// The scale of a question.
struct Scale {
    /// The averages of texts and of pictures.
    means: [f64; 2],
    spread: f64,
    gate: f32,
}

/// Something found: its score, its place in the index and the passage to show.
type Found = (f32, usize, usize);

fn is_picture(known: &Known) -> bool {
    kind(&known.file.path) == Some(Kind::Picture)
}

/// The best answers to `question`, whose fingerprint is `print`, the best first. Folders count by
/// their names below `home`.
pub(super) fn search(
    index: &Index,
    question: &str,
    print: &[f32],
    home: &Path,
    most: usize,
    cancel: &Cancel,
) -> Vec<Hit> {
    let words = terms(question);
    let print = in_bytes(print);
    let question = Question {
        length: dot(&print, &print).sqrt().max(1.0),
        print,
        weights: if is_lookup(&words) {
            (0.5, 4.0)
        } else {
            (1.0, 2.0)
        },
        terms: words,
        kinds: kinds(question),
    };
    let shares: Vec<&[_]> = index.files.chunks(SHARE).collect();
    let cosines = map(shares.len(), usize::MAX, cancel, |(): &mut (), at| {
        let files = shares.get(at).copied().unwrap_or_default();
        files
            .iter()
            .map(|known| cosines(known, &question))
            .collect::<Vec<_>>()
    });
    let cosines: Vec<Vec<f32>> = cosines.into_iter().flatten().flatten().collect();
    // When it was called off some are missing.
    if cancel.is_cancelled() || cosines.len() != index.files.len() {
        return Vec::new();
    }
    let scale = Scale::of(index, &cosines);
    let found = map(shares.len(), usize::MAX, cancel, |(): &mut (), at| {
        let start = at * SHARE;
        let files = shares.get(at).copied().unwrap_or_default().iter();
        let near = cosines.get(start..).unwrap_or_default();
        files
            .zip(near)
            .enumerate()
            .filter_map(|(at, (known, near))| {
                let (score, passage) = judge(known, near, &scale, &question, home)?;
                Some((score, start + at, passage))
            })
            .collect::<Vec<Found>>()
    });
    let mut found: Vec<Found> = found.into_iter().flatten().flatten().collect();
    found.sort_by(|a, b| {
        let path = |found: &Found| index.files.get(found.1).map(|known| &known.file.path);
        b.0.total_cmp(&a.0).then_with(|| path(a).cmp(&path(b)))
    });
    hits(index, &found, most)
}

/// How near each passage of a file is to the question.
fn cosines(known: &Known, question: &Question) -> Vec<f32> {
    let near =
        |(print, length): (&[i8], f32)| dot(print, &question.print) / (length * question.length);
    known.prints.each().map(near).collect()
}

impl Scale {
    fn of(index: &Index, cosines: &[Vec<f32>]) -> Self {
        let files = || {
            index
                .files
                .iter()
                .map(|known| usize::from(is_picture(known)))
                .zip(cosines)
        };
        let (mut sums, mut counts) = ([0.0; 2], [0; 2]);
        for (kind, near) in files() {
            if let (Some(sum), Some(count)) = (sums.get_mut(kind), counts.get_mut(kind)) {
                *sum += near.iter().copied().map(f64::from).sum::<f64>();
                *count += near.len();
            }
        }
        let count = counts.iter().sum::<usize>().max(1) as f64;
        let all = sums.iter().sum::<f64>() / count;
        let mean = |(sum, count): (f64, usize)| {
            if count >= ENOUGH {
                sum / count as f64
            } else {
                all
            }
        };
        let ([texts, pictures], [text_count, picture_count]) = (sums, counts);
        let mut means = [mean((texts, text_count)), mean((pictures, picture_count))];
        let mean_of = |means: &[f64; 2], kind: usize| means.get(kind).copied().unwrap_or(all);
        let deviations = |means: [f64; 2]| {
            files().flat_map(move |(kind, near)| {
                let mean = mean_of(&means, kind);
                near.iter().map(move |&x| f64::from(x) - mean)
            })
        };
        // A kind that took the average of all does not lie around nought.
        let middle = deviations(means).sum::<f64>() / count;
        for mean in &mut means {
            *mean += middle;
        }
        let squares: f64 = deviations(means).map(|x| x * x).sum();
        Self {
            means,
            spread: (squares / count).sqrt().max(LEAST_SPREAD),
            // One of n can stand out by the root of n - 1 at most: few files are asked for less.
            gate: STANDS_OUT.min(0.5 * (count as f32 - 1.0).max(0.0).sqrt()),
        }
    }

    /// How far a passage stands out.
    fn place(&self, near: f32, is_picture: bool) -> f32 {
        let [texts, pictures] = self.means;
        let mean = if is_picture { pictures } else { texts };
        ((f64::from(near) - mean) / self.spread) as f32
    }
}

/// The score of a file and the passage to show, when it answers: it stands out, or it has half of
/// the words.
fn judge(
    known: &Known,
    near: &[f32],
    scale: &Scale,
    question: &Question,
    home: &Path,
) -> Option<(f32, usize)> {
    let is_picture = is_picture(known);
    let nearest = near.iter().copied().enumerate();
    let (nearest, near) = nearest.reduce(|best, one| match one.1.total_cmp(&best.1) {
        Ordering::Greater => one,
        _ => best,
    })?;
    let out = scale.place(near, is_picture);
    let words = question.terms.as_slice();
    let mut held = 0.0;
    if !words.is_empty() {
        let path = known.file.path.as_path();
        let place = path.strip_prefix(home).unwrap_or(path);
        let place = place.to_string_lossy().to_lowercase();
        let has = |word: &&String| has_term(&place, word) || has_term(&known.words, word);
        held = words.iter().filter(has).count() as f32 / words.len() as f32;
    }
    if out < scale.gate && held < 0.5 {
        return None;
    }
    let (meaning, all_words) = question.weights;
    let mut score = meaning * out.max(0.0) + all_words * held.powf(1.5);
    if kind(&known.file.path).is_some_and(|kind| question.kinds.contains(&kind)) {
        score += 1.0;
    }
    let shown = if out >= scale.gate {
        None
    } else {
        with_most_words(&known.previews, words)
    };
    Some((score, shown.unwrap_or(nearest)))
}

/// The first of the passages that have most of the words.
fn with_most_words(previews: &[String], words: &[String]) -> Option<usize> {
    let count = |preview: &String| {
        let preview = preview.to_lowercase();
        words.iter().filter(|word| has_term(&preview, word)).count()
    };
    let counts = previews.iter().map(count).enumerate();
    let most = counts.filter(|&(_, count)| count > 0);
    most.reduce(|best, one| if one.1 > best.1 { one } else { best })
        .map(|(at, _)| at)
}

/// What is shown: of the same picture in several places only the best placed.
fn hits(index: &Index, found: &[Found], most: usize) -> Vec<Hit> {
    let best = found.first().map_or(0.0, |found| found.0);
    let mut pictures: Vec<(&[i8], f32)> = Vec::new();
    let mut hits = Vec::new();
    for &(score, at, passage) in found {
        if hits.len() >= most {
            break;
        }
        let Some(known) = index.files.get(at) else {
            continue;
        };
        if is_picture(known)
            && let Some((print, length)) = known.prints.each().next()
        {
            let same = |&(other, other_length): &(&[i8], f32)| {
                dot(print, other) >= SAME * length * other_length
            };
            if pictures.iter().any(same) {
                continue;
            }
            pictures.push((print, length));
        }
        hits.push(Hit {
            path: known.file.path.clone(),
            score,
            passage: known.previews.get(passage).cloned().unwrap_or_default(),
            strong: score >= best * 0.5,
        });
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meaning::files::Candidate;
    use crate::meaning::index::Prints;
    use crate::meaning::ollama::DIMS;
    use std::sync::Arc;

    /// A fingerprint that leans to a topic, and a little to something of its own.
    fn print(topic: usize, own: usize) -> Vec<f32> {
        let mut print = vec![0.0; DIMS];
        print[topic] = 1.0;
        print[100 + own % 600] = 0.5;
        print
    }

    fn known(path: &str, passages: &[(usize, &str)]) -> Arc<Known> {
        let own = path.bytes().map(usize::from).sum::<usize>();
        let numbers = passages.iter().enumerate();
        let numbers = numbers.flat_map(|(at, &(topic, _))| in_bytes(&print(topic, own + at)));
        let texts: Vec<String> = passages.iter().map(|&(_, text)| text.to_owned()).collect();
        Arc::new(Known {
            file: Candidate {
                path: Path::new("/home/x").join(path),
                modified: 0,
                size: 1,
            },
            passages: vec![(0, 0); passages.len()],
            words: super::super::text::vocabulary(&texts.join(" ")),
            previews: texts,
            prints: Prints::new(numbers.collect()),
        })
    }

    fn index() -> Index {
        let mut files: Vec<_> = (0..40)
            .map(|n| known(&format!("other/{n}.txt"), &[(20 + n, "nothing of note")]))
            .collect();
        files.extend([
            known(
                "bank.txt",
                &[(60, "Dear customer"), (1, "Your refund was paid")],
            ),
            known("trips/summer.md", &[(2, "Two weeks at the sea")]),
            known(
                "codes.txt",
                &[(61, "first"), (62, "the order INV2291 is late")],
            ),
            known("dog.jpg", &[(3, "")]),
            known("copy/dog.jpg", &[(3, "")]),
        ]);
        // The copy looks just the same.
        let first = files[43].prints.clone();
        let mut copy = Known::clone(&files[44]);
        copy.prints = first;
        files[44] = Arc::new(copy);
        Index { files }
    }

    fn ask(question: &str, topic: usize) -> Vec<Hit> {
        let index = index();
        let home = Path::new("/home/x");
        search(
            &index,
            question,
            &print(topic, 599),
            home,
            10,
            &Cancel::new(),
        )
    }

    fn names(hits: &[Hit]) -> Vec<String> {
        let name = |hit: &Hit| {
            hit.path
                .strip_prefix("/home/x")
                .unwrap()
                .display()
                .to_string()
        };
        hits.iter().map(name).collect()
    }

    #[test]
    fn what_means_the_same_stands_out() {
        let hits = ask("money back", 1);
        assert_eq!(names(&hits), ["bank.txt"]);
        assert_eq!(hits[0].passage, "Your refund was paid");
        assert!(hits[0].strong);
        assert_eq!(
            names(&ask("money back", 90)),
            [] as [String; 0],
            "nothing means that"
        );
    }

    #[test]
    fn words_find_what_a_meaning_does_not_hold() {
        let hits = ask("INV2291", 90);
        assert_eq!(names(&hits), ["codes.txt"]);
        assert_eq!(hits[0].passage, "the order INV2291 is late");
        assert_eq!(
            names(&ask("summer", 90)),
            ["trips/summer.md"],
            "by its name"
        );
        assert_eq!(
            names(&ask("trip", 90)),
            ["trips/summer.md"],
            "by its folder"
        );
    }

    #[test]
    fn a_picture_in_two_places_is_shown_once() {
        assert_eq!(names(&ask("a photo of my pet", 3)), ["copy/dog.jpg"]);
    }

    #[test]
    fn the_kind_asked_for_is_nudged() {
        let score = |question: &str| ask(question, 1)[0].score;
        assert!((score("money in a document") - score("money") - 1.0).abs() < 1e-3);
    }

    #[test]
    fn no_index_and_a_cancel_give_nothing() {
        let home = Path::new("/");
        let none = search(
            &Index::default(),
            "x y",
            &print(1, 1),
            home,
            10,
            &Cancel::new(),
        );
        assert_eq!(none, []);
        let cancel = Cancel::new();
        cancel.cancel();
        let none = search(&index(), "money", &print(1, 1), home, 10, &cancel);
        assert_eq!(none, []);
    }
}
