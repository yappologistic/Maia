use std::path::Path;
use std::sync::Arc;

use maia_base::files::read_start;

use super::Glob;

/// The largest ignore file that is read. Real ones have a few kilobytes.
const LARGEST: u64 = 1 << 20;

/// One line of an ignore file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    glob: Glob,
    /// It began with `!`: what it names is kept after all.
    keeps: bool,
    folders_only: bool,
    /// It has a slash inside, so it is about the path from the file's folder and not the name.
    by_path: bool,
}

/// The rules of one ignore file, in the format of `.gitignore`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules(Vec<Rule>);

impl Rules {
    /// Reads the text of an ignore file.
    pub fn parse(text: &[u8]) -> Self {
        let lines = text.split(|&byte| byte == b'\n');
        Self(lines.filter_map(rule).collect())
    }

    /// The rules in the file at `path`; none when it can't be read or is unreasonably large.
    pub fn read(path: &Path) -> Self {
        let text = read_start(path, LARGEST + 1).filter(|text| text.len() as u64 <= LARGEST);
        text.map_or_else(Self::default, |text| Self::parse(&text))
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What the last rule about a path says: ignored, or kept after all. `None` when no rule
    /// speaks of it. `path` starts at the folder of the ignore file.
    pub fn decide(&self, path: &[u8], folder: bool) -> Option<bool> {
        let name = memchr::memrchr(b'/', path).map_or(path, |at| path.split_at(at + 1).1);
        self.0
            .iter()
            .rev()
            .find(|rule| {
                (folder || !rule.folders_only)
                    && rule.glob.matches(if rule.by_path { path } else { name })
            })
            .map(|rule| !rule.keeps)
    }
}

fn rule(line: &[u8]) -> Option<Rule> {
    let mut line = line.strip_suffix(b"\r").unwrap_or(line);
    if line.first() == Some(&b'#') {
        return None;
    }
    // Spaces at the end go, unless a backslash says they are meant.
    while let Some(shorter) = line.strip_suffix(b" ")
        && !shorter.ends_with(b"\\")
    {
        line = shorter;
    }
    let keeps = line.strip_prefix(b"!");
    line = keeps.unwrap_or(line);
    let folders_only = line.ends_with(b"/");
    while let Some(shorter) = line.strip_suffix(b"/") {
        line = shorter;
    }
    if line.is_empty() {
        return None;
    }
    let by_path = line.contains(&b'/');
    Some(Rule {
        glob: Glob::new(line.strip_prefix(b"/").unwrap_or(line)),
        keeps: keeps.is_some(),
        folders_only,
        by_path,
    })
}

/// The ignore files that hold in a folder: its own, then those of the folders above it. Cloning
/// is cheap, so a walk passes it down.
#[derive(Clone, Debug, Default)]
pub struct Ignore(Option<Arc<Link>>);

#[derive(Debug)]
struct Link {
    above: Ignore,
    /// Bytes of the path of the file's folder, with the slash that follows it.
    base: usize,
    rules: Rules,
}

impl Ignore {
    /// This, and the rules of a file in `folder`, which come first.
    #[must_use]
    pub fn with(self, folder: &Path, rules: Rules) -> Self {
        if rules.is_empty() {
            return self;
        }
        let length = folder.as_os_str().len();
        // Only the path of `/` ends in a slash.
        let base = if folder.parent().is_none() {
            length
        } else {
            length + 1
        };
        Self(Some(Arc::new(Link {
            above: self,
            base,
            rules,
        })))
    }

    /// Whether `path`, from the top on and with `/` between its names, is left out. The nearest file with
    /// a rule about it decides.
    pub fn ignores(&self, path: &[u8], folder: bool) -> bool {
        let mut at = self;
        while let Some(link) = &at.0 {
            let below = path.get(link.base..).unwrap_or_default();
            if let Some(ignored) = link.rules.decide(below, folder) {
                return ignored;
            }
            at = &link.above;
        }
        false
    }
}

/// The ignore files above `root` that hold inside it: the person's own (`global`), the
/// repository's exclude file, and every `.gitignore` from the repository's top to the folder
/// above `root`.
pub(crate) fn above(root: &Path, repository: &Path, global: Option<&Path>) -> Ignore {
    let mut ignore = Ignore::default();
    if let Some(global) = global {
        ignore = ignore.with(repository, Rules::read(global));
    }
    ignore = ignore.with(
        repository,
        Rules::read(&repository.join(".git/info/exclude")),
    );
    let mut folders: Vec<&Path> = root
        .ancestors()
        .skip(1)
        .take_while(|folder| folder.starts_with(repository))
        .collect();
    folders.reverse();
    for folder in folders {
        ignore = ignore.with(folder, Rules::read(&folder.join(".gitignore")));
    }
    ignore
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_as_git_reads_them() {
        let rules = Rules::parse(
            b"# comment\n\ntarget/\n*.log\n!keep.log\n/build\ndocs/**/*.tmp\n\\#hash\n\\!bang\n\
              trailing   \nspace\\ \n**/node_modules\nsrc/gen/\nwin\r\n",
        );
        for (path, folder, says) in [
            ("target", true, Some(true)),
            ("a/b/target", true, Some(true)),
            ("target", false, None),
            ("x/debug.log", false, Some(true)),
            ("x/keep.log", false, Some(false)),
            ("build", true, Some(true)),
            ("sub/build", true, None),
            ("docs/a/b/x.tmp", false, Some(true)),
            ("#hash", false, Some(true)),
            ("!bang", false, Some(true)),
            ("trailing", false, Some(true)),
            ("space ", false, Some(true)),
            ("space", false, None),
            ("deep/er/node_modules", true, Some(true)),
            ("src/gen", true, Some(true)),
            ("other/src/gen", true, None),
            ("win", false, Some(true)),
            ("main.rs", false, None),
        ] {
            assert_eq!(rules.decide(path.as_bytes(), folder), says, "{path}");
        }
    }

    #[test]
    fn the_nearest_file_with_a_rule_decides() {
        let all = Ignore::default()
            .with(Path::new("/r"), Rules::parse(b"*.log\n/top\n"))
            .with(Path::new("/r/a"), Rules::parse(b"!*.log\nb/c\n"));
        assert!(!all.ignores(b"/r/a/x.log", false));
        assert!(all.ignores(b"/r/top", false));
        assert!(!all.ignores(b"/r/a/top", false));
        assert!(all.ignores(b"/r/a/b/c", true));
        let root = Ignore::default().with(Path::new("/"), Rules::parse(b"/tmp\n"));
        assert!(root.ignores(b"/tmp", true));
    }
}
