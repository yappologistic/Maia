//! Letters made small or large.

/// How letters are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// "beach day"
    Lower,
    /// "BEACH DAY"
    Upper,
    /// "Beach Day"
    Title,
    /// "Beach day"
    Sentence,
}

impl Case {
    /// `text` written so.
    pub fn of(self, text: &str) -> String {
        match self {
            Self::Lower => text.to_lowercase(),
            Self::Upper => text.to_uppercase(),
            Self::Title => title(text),
            Self::Sentence => {
                let text = text.to_lowercase();
                let mut chars = text.chars();
                let first = chars.next().into_iter().flat_map(char::to_uppercase);
                first.chain(chars.as_str().chars()).collect()
            }
        }
    }
}

/// Each word with a capital, and one apostrophe does not begin another: "Don't".
fn title(text: &str) -> String {
    let mut title = String::with_capacity(text.len());
    let mut begins = true;
    for char in text.chars() {
        if begins {
            title.extend(char.to_uppercase());
        } else {
            title.extend(char.to_lowercase());
        }
        begins = !char.is_alphanumeric() && !matches!(char, '\'' | '’');
    }
    title
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_case_writes_words_its_own_way() {
        let of = |case: Case| case.of("don’t STOP it's élan");
        assert_eq!(of(Case::Lower), "don’t stop it's élan");
        assert_eq!(of(Case::Upper), "DON’T STOP IT'S ÉLAN");
        assert_eq!(of(Case::Title), "Don’t Stop It's Élan");
        assert_eq!(of(Case::Sentence), "Don’t stop it's élan");
        assert_eq!(Case::Sentence.of(""), "");
    }
}
