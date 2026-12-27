//! What is made of a text: passages, the words in it, and the words of a question.

/// Bytes in a passage: some 450 of the model's tokens.
const PASSAGE: usize = 1800;
/// Passages overlap, so that a sentence cut at the edge of one is whole in the next.
const OVERLAP: usize = 200;
/// Enough for a long document. What goes on past it is a log or data, not what one looks for.
pub(super) const MOST_PASSAGES: usize = 120;
/// Bytes of a passage that are kept to be shown.
const PREVIEW: usize = 420;
/// Different words kept of a text.
const VOCABULARY: usize = 6000;

/// Where the passages of `text` start and how long they are, in bytes. They end at the end of a
/// paragraph, a line or a sentence where there is one near.
pub(super) fn cut(text: &str) -> Vec<(usize, usize)> {
    let mut passages = Vec::new();
    let mut start = 0;
    while start < text.len() && passages.len() < MOST_PASSAGES {
        let mut end = text.floor_char_boundary(start + PASSAGE);
        let last_third = text.floor_char_boundary(start + PASSAGE * 2 / 3);
        if end < text.len()
            && let Some(near) = text.get(last_third..end)
            && let Some(at) = ["\n\n", "\n", ". "]
                .iter()
                .find_map(|stop| near.rfind(stop))
        {
            end = last_third + at + 1;
        }
        if text
            .get(start..end)
            .is_some_and(|text| text.trim().len() > 20)
        {
            passages.push((start, end - start));
        }
        if end >= text.len() {
            break;
        }
        start = text.ceil_char_boundary(end.saturating_sub(OVERLAP).max(start + 1));
    }
    passages
}

/// Whether it is writing: half of what is seen are letters, and there are many different words. A
/// log or a table repeats a few, and has no meaning to find.
pub(super) fn is_writing(text: &str) -> bool {
    let seen = || text.chars().filter(|c| !c.is_whitespace());
    let letters = seen().filter(|c| c.is_alphabetic()).count();
    let mut words: Vec<String> = text
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| word.chars().nth(2).is_some())
        .map(str::to_lowercase)
        .collect();
    let all = words.len();
    words.sort_unstable();
    words.dedup();
    letters * 2 >= seen().count() && words.len() >= 6 && words.len() * 4 >= all
}

/// The beginning of a passage on one line.
pub(super) fn preview(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if out.len() + word.len() > PREVIEW {
            let room = PREVIEW.saturating_sub(out.len());
            // A single endless word is cut, others are left whole.
            if out.is_empty() {
                out.push_str(
                    word.get(..word.floor_char_boundary(room))
                        .unwrap_or_default(),
                );
            }
            out.push('…');
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Every word of `text` once, in lower case and with spaces between.
pub(super) fn vocabulary(text: &str) -> String {
    let words = text.split(|c: char| !c.is_alphanumeric());
    let mut words: Vec<String> = words
        .filter(|word| (2..=40).contains(&word.chars().count()))
        .map(str::to_lowercase)
        .collect();
    words.sort_unstable();
    words.dedup();
    words.truncate(VOCABULARY);
    words.join(" ")
}

/// The words of a question that count as they are written, in lower case. The small words that
/// every question has are none, nor are those for the kind of file that is wanted.
pub fn terms(question: &str) -> Vec<String> {
    const SMALL: &[&str] = &[
        "a",
        "an",
        "the",
        "of",
        "in",
        "on",
        "at",
        "to",
        "for",
        "with",
        "and",
        "or",
        "my",
        "me",
        "that",
        "this",
        "these",
        "those",
        "from",
        "about",
        "where",
        "what",
        "which",
        "who",
        "when",
        "how",
        "why",
        "is",
        "was",
        "are",
        "were",
        "be",
        "it",
        "its",
        "some",
        "any",
        "find",
        "show",
        "file",
        "files",
        "photo",
        "photos",
        "picture",
        "pictures",
        "pic",
        "pics",
        "image",
        "images",
        "screenshot",
        "screenshots",
        "pdf",
        "pdfs",
        "document",
        "documents",
        "doc",
        "docs",
        "there",
        "have",
        "has",
        "had",
        "our",
        "your",
        "their",
        "can",
        "not",
        "but",
        "all",
        "we",
        "you",
    ];
    let mut terms: Vec<String> = Vec::new();
    for word in question
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
    {
        let counts = word.chars().nth(1).is_some() && !SMALL.contains(&word.as_str());
        if counts && !terms.contains(&word) {
            terms.push(word);
        }
    }
    terms
}

/// Whether all the terms are things to look up as they are, like "INV-2291" or "2024": they have
/// digits, which mean nothing to a model.
pub(super) fn is_lookup(terms: &[String]) -> bool {
    let code = |term: &String| {
        term.chars().any(char::is_numeric)
            && (term.chars().any(char::is_alphabetic) || term.chars().nth(3).is_some())
    };
    !terms.is_empty() && terms.iter().all(code)
}

/// Whether `term` is a word of `text`, or the beginning of one with an ending ("dog" in "dogs"),
/// but not inside another ("cat" in "category"). Both are in lower case. Words of two letters
/// have no endings.
pub(super) fn has_term(text: &str, term: &str) -> bool {
    const ENDINGS: [&str; 9] = ["s", "es", "ed", "d", "ing", "er", "ers", "ly", "'s"];
    let long = term.chars().nth(2).is_some();
    memchr::memmem::find_iter(text.as_bytes(), term).any(|at| {
        let before = text.get(..at).unwrap_or_default();
        let after = text.get(at + term.len()..).unwrap_or_default();
        let end = after.find(|c: char| !c.is_alphanumeric() && c != '\'');
        let ending = after.get(..end.unwrap_or(after.len())).unwrap_or_default();
        !before.ends_with(char::is_alphanumeric)
            && (ending.is_empty() || (long && ENDINGS.contains(&ending)))
    })
}

/// The kinds of files that differ in how they are found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Picture,
    Pdf,
    Writing,
}

/// The kinds a question names ("a photo of", "in a pdf", "my notes on"). They get a nudge; the
/// others are still found.
pub(super) fn kinds(question: &str) -> Vec<Kind> {
    let kind = |word: String| {
        Some(match word.as_str() {
            "photo" | "photos" | "picture" | "pictures" | "pic" | "pics" | "image" | "images"
            | "screenshot" | "screenshots" | "wallpaper" | "wallpapers" | "drawing" | "selfie" => {
                Kind::Picture
            }
            "pdf" | "pdfs" | "paper" | "papers" => Kind::Pdf,
            "document" | "documents" | "doc" | "docs" | "note" | "notes" | "notebook" | "essay"
            | "report" | "readme" => Kind::Writing,
            _ => return None,
        })
    };
    let words = question.split(|c: char| !c.is_alphanumeric());
    words.map(str::to_lowercase).filter_map(kind).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passages_cover_the_text_and_end_where_it_does() {
        let line = |n: usize| format!("Line {n} says something of no weight at all.\n");
        let text: String = (0..400).map(line).collect();
        let text = text + &"日本語のテキスト。".repeat(300);
        let passages = cut(&text);
        let mut reach = 0;
        for &(start, length) in &passages {
            assert!(text.get(start..start + length).is_some());
            assert!(length <= PASSAGE && start <= reach);
            reach = start + length;
        }
        assert_eq!(reach, text.len());
        assert!(text[passages[0].0..][..passages[0].1].ends_with(".\n"));
        assert_eq!(cut(&"word ".repeat(200_000)).len(), MOST_PASSAGES);
        assert_eq!(cut("too short"), []);
    }

    #[test]
    fn writing_is_told_from_figures() {
        assert!(is_writing(
            "Two weeks at the beach, flight on Friday, hotel near the sea."
        ));
        assert!(!is_writing(&"frame pts scene_score 0.123 ".repeat(50)));
        assert!(!is_writing(
            "12.5 13.7 14.9 alpha beta 99.1 82.7 71.5 60.2 12.1 45.6 78.9 10.1"
        ));
        assert!(!is_writing("two words"));
    }

    #[test]
    fn what_is_shown_is_short() {
        assert_eq!(preview("a\n\n  b\tc"), "a b c");
        let long = preview(&"word ".repeat(1000));
        assert!(long.len() <= PREVIEW + 3 && long.ends_with("word…"));
        assert_eq!(preview(&"é".repeat(5000)).len(), PREVIEW + 3);
    }

    #[test]
    fn words_are_kept_once() {
        assert_eq!(vocabulary("The dog, the DOG; a 42 x"), "42 dog the");
    }

    #[test]
    fn small_words_do_not_count() {
        assert_eq!(
            terms("a photo of my Dog at the beach, dog!"),
            ["dog", "beach"]
        );
        assert!(is_lookup(&terms("A12 2024")));
        assert!(!is_lookup(&terms("tax 2024")));
        assert!(!is_lookup(&[]));
        assert_eq!(
            kinds("notes or a pdf of photos"),
            [Kind::Writing, Kind::Pdf, Kind::Picture]
        );
    }

    #[test]
    fn a_word_is_not_found_inside_another() {
        assert!(has_term("two dogs", "dog") && !has_term("it's planned", "plan"));
        assert!(has_term("the cat's bed", "cat") && has_term("walking", "walk"));
        assert!(!has_term("category", "cat") && !has_term("concat", "cat"));
        assert!(has_term("concat cat", "cat"));
        assert!(!has_term("its", "it") && has_term("it is", "it"));
    }
}
