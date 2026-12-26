use maia_base::paths::with_slashes;

use super::Glob;

/// Names a file filter takes for a set of extensions.
const TYPES: &[(&str, &[&str])] = &[
    ("rust", &["rs"]),
    ("js", &["js", "mjs", "cjs", "jsx"]),
    ("ts", &["ts", "tsx", "mts", "cts"]),
    ("python", &["py", "pyi"]),
    ("py", &["py", "pyi"]),
    ("c", &["c", "h"]),
    ("cpp", &["cpp", "cc", "cxx", "hpp", "hh", "hxx", "h"]),
    ("go", &["go"]),
    ("java", &["java"]),
    ("kotlin", &["kt", "kts"]),
    ("ruby", &["rb"]),
    ("shell", &["sh", "bash", "zsh"]),
    ("sh", &["sh", "bash", "zsh"]),
    ("markdown", &["md", "markdown"]),
    ("md", &["md", "markdown"]),
    ("yaml", &["yaml", "yml"]),
    ("html", &["html", "htm"]),
    ("css", &["css", "scss", "sass", "less"]),
    ("csharp", &["cs"]),
    (
        "web",
        &[
            "html", "htm", "css", "scss", "js", "jsx", "ts", "tsx", "vue", "svelte",
        ],
    ),
];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pattern {
    Extension(Vec<u8>),
    Name(Glob),
    /// About the path from the root of the search.
    Path(Glob),
}

impl Pattern {
    fn matches(&self, path: &[u8], name: &[u8]) -> bool {
        match self {
            Self::Extension(extension) => name
                .len()
                .checked_sub(extension.len() + 1)
                .and_then(|dot| name.get(dot..))
                .and_then(|end| end.strip_prefix(b"."))
                .is_some_and(|end| end.eq_ignore_ascii_case(extension)),
            Self::Name(glob) => glob.matches(name),
            Self::Path(glob) => glob.matches(path),
        }
    }
}

/// Which files a search looks at, as a person writes it: "rust, *.toml, src/**, !tests/".
///
/// Types and extensions, globs over names, and with a slash in them globs over the path from
/// where the search began; `!` leaves out what the rest of the word names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileFilter {
    include: Vec<Pattern>,
    exclude: Vec<Pattern>,
}

impl FileFilter {
    /// Reads what was written, its words apart by commas or spaces.
    pub fn parse(text: &str) -> Self {
        let mut filter = Self::default();
        let text = with_slashes(text.as_bytes());
        let text = String::from_utf8_lossy(&text);
        for word in text.split(|c: char| c == ',' || c.is_whitespace()) {
            let (into, word) = match word.strip_prefix('!') {
                Some(word) => (&mut filter.exclude, word),
                None => (&mut filter.include, word),
            };
            let extension = |name: &str| Pattern::Extension(name.to_ascii_lowercase().into());
            if word.is_empty() {
                continue;
            }
            if word.contains('/') {
                let path = word.trim_start_matches("./").trim_start_matches('/');
                // A folder stands for everything in it.
                let inside = if path.ends_with('/') { "**" } else { "" };
                into.push(Pattern::Path(Glob::new(
                    format!("{path}{inside}").as_bytes(),
                )));
            } else if word.contains(['*', '?', '[']) {
                into.push(Pattern::Name(Glob::new(word.as_bytes())));
            } else if let Some(name) = word.strip_prefix('.') {
                into.push(extension(name));
            } else if let Some((_, names)) = TYPES
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(word))
            {
                into.extend(names.iter().map(|name| extension(name)));
            } else {
                into.push(extension(word));
            }
        }
        filter
    }

    /// Whether the file `name` at `path` is looked at.
    pub fn accepts(&self, path: &[u8], name: &[u8]) -> bool {
        let any = |patterns: &[Pattern]| patterns.iter().any(|one| one.matches(path, name));
        (self.include.is_empty() || any(&self.include)) && !any(&self.exclude)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_the_filter() {
        let accepted = |filter: &str| {
            let filter = FileFilter::parse(filter);
            ["src/a.rs", "src/b.PY", "docs/x.md", "docs/rs", "a.min.js"]
                .into_iter()
                .filter(|path| {
                    let name = path.rsplit('/').next().unwrap();
                    filter.accepts(path.as_bytes(), name.as_bytes())
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(accepted("rust"), ["src/a.rs"]);
        assert_eq!(accepted("Python .md"), ["src/b.PY", "docs/x.md"]);
        assert_eq!(accepted("rs"), ["src/a.rs"], "an extension by itself");
        assert_eq!(accepted("src/**"), ["src/a.rs", "src/b.PY"]);
        assert_eq!(accepted("./docs/"), ["docs/x.md", "docs/rs"]);
        assert_eq!(accepted("!src/, !*.min.js"), ["docs/x.md", "docs/rs"]);
        assert_eq!(accepted(" , ").len(), 5);
    }
}
