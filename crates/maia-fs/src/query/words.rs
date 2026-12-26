//! The filter's text cut into words and operators.

/// What a stretch of the text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Token {
    Word,
    Or,
    Not,
    Open,
    Close,
}

/// A stretch with where it begins and ends, in bytes.
pub(super) type Stretch = (Token, usize, usize);

/// A text and how far it was read.
struct Reader<'a> {
    text: &'a str,
    at: usize,
    /// Parentheses are operators only in a query with an OR, so "photo (1)" stays the name it is.
    groups: bool,
    out: Vec<Stretch>,
}

pub(super) fn cut(text: &str) -> Vec<Stretch> {
    let groups = text.contains('|') || text.split_whitespace().any(|word| word == "OR");
    let mut reader = Reader {
        text,
        at: 0,
        groups,
        out: Vec::new(),
    };
    while let Some(letter) = reader.letter(0) {
        if letter.is_whitespace() {
            reader.at += letter.len_utf8();
        } else if let Some(token) = reader.operator(letter) {
            reader.take(token, reader.at + 1);
        } else if let Some(end) = reader.pattern_end() {
            reader.take(Token::Word, end);
        } else {
            reader.word();
        }
    }
    reader.out
}

impl Reader<'_> {
    fn from(&self, at: usize) -> &str {
        self.text.get(at..).unwrap_or_default()
    }

    /// The letter `ahead` bytes on.
    fn letter(&self, ahead: usize) -> Option<char> {
        self.from(self.at + ahead).chars().next()
    }

    fn take(&mut self, token: Token, end: usize) {
        self.out.push((token, self.at, end));
        self.at = end;
    }

    fn operator(&self, letter: char) -> Option<Token> {
        match letter {
            '|' => Some(Token::Or),
            '(' if self.groups => Some(Token::Open),
            ')' if self.groups => Some(Token::Close),
            // Only in front of something: "my-file" and a lone "-" are words.
            '-' | '!' => {
                let before = |next: char| !next.is_whitespace() && next != '|' && next != ')';
                self.letter(1).is_some_and(before).then_some(Token::Not)
            }
            _ => None,
        }
    }

    /// Where a `/pattern/` that begins here ends; it must end where a word would.
    fn pattern_end(&self) -> Option<usize> {
        let mut letters = self
            .from(self.at)
            .strip_prefix('/')?
            .char_indices()
            .peekable();
        while let Some((at, letter)) = letters.next() {
            match letter {
                _ if letter.is_whitespace() => return None,
                '\\' => {
                    letters.next();
                }
                '/' if at > 0 => {
                    let after = letters.peek().map(|&(_, next)| next);
                    let ends = |next: char| {
                        next.is_whitespace() || next == '|' || self.groups && next == ')'
                    };
                    if after.is_none_or(ends) {
                        return Some(self.at + 1 + at + 1);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// A word goes to the next space or `|`, its "quoted" parts whole; `re:` keeps its `|`.
    fn word(&mut self) {
        let rest = self.from(self.at);
        let expression = rest
            .get(..3)
            .is_some_and(|start| start.eq_ignore_ascii_case("re:"));
        let mut quoted = false;
        let length = rest
            .char_indices()
            .find(|&(_, letter)| {
                quoted ^= letter == '"';
                !quoted && (letter.is_whitespace() || letter == '|' && !expression)
            })
            .map_or(rest.len(), |(at, _)| at);
        let word = rest.get(..length).unwrap_or_default();
        // Parentheses that close at its end without having been opened in it are not its own.
        let mut own = word;
        if self.groups {
            let mut extra = word
                .matches(')')
                .count()
                .saturating_sub(word.matches('(').count());
            while extra > 0 && own.len() > 1 {
                let Some(shorter) = own.strip_suffix(')') else {
                    break;
                };
                own = shorter;
                extra -= 1;
            }
        }
        let (token, own, closing) = match own {
            "OR" => (Token::Or, own.len(), length - own.len()),
            "NOT" => (Token::Not, own.len(), length - own.len()),
            _ => (Token::Word, own.len(), length - own.len()),
        };
        self.take(token, self.at + own);
        for _ in 0..closing {
            self.take(Token::Close, self.at + 1);
        }
    }
}
