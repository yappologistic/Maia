//! The text of files as Markdown code blocks.

use std::fmt::Write;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::files::read_start;
use maia_base::say;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use crate::changed::path;
use crate::diff::is_text;
use crate::git::{Git, settled};
use crate::repository::Repository;

/// A file is cut after so many bytes; a chat or an issue takes no more.
const MOST_OF_ONE: usize = 100_000;
/// All of them together stop growing past this.
const MOST_IN_ALL: usize = 1_000_000;
/// Files that one folder gives.
const MOST_FILES: usize = 300;
/// Folders that are looked into where git doesn't list the files.
const MOST_FOLDERS: usize = 10_000;

/// Why a file is not in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Left {
    /// It is no text.
    Binary,
    /// It can't be read.
    Unreadable,
    /// The others were a megabyte already.
    TooMuch,
}

impl Left {
    fn label(self) -> &'static str {
        match self {
            Self::Binary => "binary",
            Self::Unreadable => "can't be read",
            Self::TooMuch => "over 1 MB in all",
        }
    }
}

/// Files as code blocks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blocks {
    /// The Markdown.
    pub text: String,
    /// Files in it.
    pub files: usize,
    /// Those of them that are cut short.
    pub cut: usize,
    /// Files that are not in it, by their path from the top.
    pub left_out: Vec<(String, Left)>,
}

impl Blocks {
    /// "Copied 4 files as code blocks", and what is missing.
    pub fn note(&self) -> String {
        let files = |n| say::count(n, "file", "files");
        let mut note = format!("Copied {} as code blocks", files(self.files));
        if self.cut > 0 {
            let _ = write!(
                note,
                ", {} cut at {} KB",
                files(self.cut),
                MOST_OF_ONE / 1000
            );
        }
        match self.left_out.as_slice() {
            [] => {}
            [(path, why)] => {
                let _ = write!(note, "; left out {path} ({})", why.label());
            }
            several => {
                let _ = write!(note, "; left out {}", files(several.len()));
            }
        }
        note
    }

    fn add(&mut self, file: &Path, name: String) {
        if self.text.len() >= MOST_IN_ALL {
            self.left_out.push((name, Left::TooMuch));
            return;
        }
        let Some(mut bytes) = read_start(file, MOST_OF_ONE as u64 + 1) else {
            self.left_out.push((name, Left::Unreadable));
            return;
        };
        if !is_text(&bytes) {
            self.left_out.push((name, Left::Binary));
            return;
        }
        let is_cut = bytes.len() > MOST_OF_ONE;
        if is_cut {
            // At the end of a line, or of a character when it is all one line.
            bytes.truncate(MOST_OF_ONE);
            let end = memchr::memrchr(b'\n', &bytes).map_or_else(
                || bytes.utf8_chunks().map(|chunk| chunk.valid().len()).sum(),
                |end| end + 1,
            );
            bytes.truncate(end);
            self.cut += 1;
        }
        let text = String::from_utf8_lossy(&bytes);
        // A fence that is longer than any in the text, so that the text can't close it.
        let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        let fence = "`".repeat(longest.max(2) + 1);
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        self.text += &name;
        if is_cut {
            let size = fs::metadata(file).map_or(0, |about| about.len());
            let part = MOST_OF_ONE / 1000;
            let size = say::size(size);
            let _ = write!(self.text, " (the first {part} KB of {size})");
        }
        let language = language(file);
        let _ = write!(self.text, "\n{fence}{language}\n{text}");
        if !text.is_empty() && !text.ends_with('\n') {
            self.text.push('\n');
        }
        self.text += &fence;
        self.text.push('\n');
        self.files += 1;
    }
}

/// Files, and the files in folders, as code blocks, each under its path from `top`. A folder
/// gives those that git keeps or would: not hidden, not ignored, no links. Blocks: for a worker.
pub fn code_blocks(paths: &[PathBuf], top: &Path, tools: &Tools, cancel: &Cancel) -> Blocks {
    let mut blocks = Blocks::default();
    for chosen in paths {
        let files = if chosen.is_dir() {
            files_in(chosen, tools, cancel)
        } else {
            vec![chosen.clone()]
        };
        for file in files {
            if cancel.is_cancelled() {
                return blocks;
            }
            let name = file.strip_prefix(top).unwrap_or(&file);
            blocks.add(&file, name.to_string_lossy().into_owned());
        }
    }
    blocks
}

/// The files below a folder that git keeps or would. `None` outside of a repository, and when
/// there are none. Blocks: for a worker.
pub fn files_of_git(folder: &Path, tools: &Tools, cancel: &Cancel) -> Option<Vec<PathBuf>> {
    Repository::around(folder, tools)
        .and_then(|repository| known_files(&repository.until(cancel), folder).ok())
        .filter(|files| !files.is_empty())
}

fn files_in(folder: &Path, tools: &Tools, cancel: &Cancel) -> Vec<PathBuf> {
    let known = files_of_git(folder, tools, cancel);
    // One that is ignored as a whole was chosen all the same.
    let mut files = known.unwrap_or_else(|| all_files(folder, cancel));
    files.sort_unstable();
    files.dedup();
    files.truncate(MOST_FILES);
    files
}

fn is_hidden(path: &Path) -> bool {
    let mut parts = path.iter();
    parts.any(|part| part.as_encoded_bytes().starts_with(b"."))
}

/// The files below a folder that git has or would take.
fn known_files(repository: &Repository, folder: &Path) -> io::Result<Vec<PathBuf>> {
    let within = repository.relative(folder).unwrap_or(Path::new(""));
    let git = Git::open(repository)?;
    let tool = git
        .read()?
        .args(["ls-files", "-z", "--cached", "--others"])
        .args(["--exclude-standard", "--"]);
    let tool = if within.as_os_str().is_empty() {
        tool
    } else {
        tool.arg(within)
    };
    let told = settled(tool.run()?)?;
    let files = told
        .split(|&byte| byte == 0)
        .filter(|name| !name.is_empty())
        .map(path)
        .filter(|file| !is_hidden(file.strip_prefix(within).unwrap_or(file)))
        .filter_map(|file| repository.inside(&file))
        .filter(|file| fs::symlink_metadata(file).is_ok_and(|about| about.is_file()));
    Ok(files.collect())
}

/// The files below a folder, where git has nothing to say about them.
fn all_files(folder: &Path, cancel: &Cancel) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_owned()];
    let mut visited = 0;
    while let Some(folder) = folders.pop() {
        visited += 1;
        if visited > MOST_FOLDERS || found.len() > MOST_FILES * 4 || cancel.is_cancelled() {
            break;
        }
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if is_hidden(Path::new(&entry.file_name())) {
                continue;
            }
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                found.push(entry.path());
            }
        }
    }
    found
}

/// The language of a file as Markdown has it, or nothing.
fn language(file: &Path) -> &'static str {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_lowercase();
    match &*name {
        "makefile" | "gnumakefile" => return "makefile",
        "dockerfile" | "containerfile" => return "dockerfile",
        "justfile" => return "just",
        "cmakelists.txt" => return "cmake",
        _ => {}
    }
    match name.rsplit_once('.').map_or("", |(_, extension)| extension) {
        "rs" => "rust",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "jsx",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "py" | "pyi" | "pyw" => "python",
        "rb" => "ruby",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" => "cpp",
        "cs" => "csharp",
        "php" => "php",
        "lua" => "lua",
        "zig" => "zig",
        "dart" => "dart",
        "ex" | "exs" => "elixir",
        "hs" => "haskell",
        "scala" => "scala",
        "sh" | "bash" | "zsh" => "bash",
        "fish" => "fish",
        "ps1" => "powershell",
        "sql" => "sql",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" => "scss",
        "vue" => "vue",
        "svelte" => "svelte",
        "json" | "jsonc" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "xml" | "svg" => "xml",
        "md" | "markdown" => "markdown",
        "ini" | "cfg" | "conf" => "ini",
        "diff" | "patch" => "diff",
        "nix" => "nix",
        "proto" => "protobuf",
        "graphql" | "gql" => "graphql",
        "tf" => "hcl",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Fixture;

    fn blocks(at: &Fixture, top: &Path, paths: &[&str]) -> Blocks {
        let paths: Vec<PathBuf> = paths.iter().map(|path| top.join(path)).collect();
        code_blocks(&paths, top, &at.tools(), &Cancel::new())
    }

    #[test]
    fn files_become_blocks_under_their_paths() {
        let at = Fixture::new("blocks");
        assert!(files_of_git(&at.outside("none"), &at.tools(), &Cancel::new()).is_none());
        at.write(".gitignore", "target/\n*.log\n");
        at.write("src/main.rs", "fn main() {}\n");
        at.write("src/lib.rs", "pub fn f() {}");
        at.write("src/.hidden.rs", "secret\n");
        at.write("src/run.log", "noise\n");
        at.write("target/out.rs", "built\n");
        at.write("README.md", "Use it:\n\n```sh\ncargo run\n```\n");
        std::os::unix::fs::symlink("/etc/passwd", at.root().join("src/link.rs")).unwrap();
        at.git(&["add", "src/main.rs"]);
        let found = blocks(&at, at.root(), &["src", "README.md"]);
        assert_eq!(
            found.text,
            "src/lib.rs\n```rust\npub fn f() {}\n```\n\n\
             src/main.rs\n```rust\nfn main() {}\n```\n\n\
             README.md\n````markdown\nUse it:\n\n```sh\ncargo run\n```\n````\n"
        );
        assert_eq!(found.note(), "Copied 3 files as code blocks");
        assert_eq!(blocks(&at, at.root(), &[""]).files, 3, "the whole tree");
        let chosen = blocks(&at, at.root(), &["target"]);
        assert!(
            chosen.text.starts_with("target/out.rs\n"),
            "ignored, and chosen"
        );
    }

    #[test]
    fn outside_of_a_repository_it_is_the_same() {
        let at = Fixture::new("plainblocks");
        let top = at.outside("plain");
        fs::create_dir_all(top.join("a/.b")).unwrap();
        for (path, text) in [("a/x.py", "x"), ("a/.b/y.py", "y"), ("z", "z")] {
            fs::write(top.join(path), text).unwrap();
        }
        let found = blocks(&at, &top, &["a", "z", "gone"]);
        assert_eq!(found.text, "a/x.py\n```python\nx\n```\n\nz\n```\nz\n```\n");
        let missing = "Copied 2 files as code blocks; left out gone (can't be read)";
        assert_eq!(found.note(), missing);
    }

    #[test]
    fn large_ones_are_cut_and_binary_ones_left_out() {
        let at = Fixture::new("large");
        let lines: Vec<String> = (0..20_000).map(|n| format!("line {n}\n")).collect();
        at.write("big.txt", lines.concat());
        at.write("one.txt", "\u{e9}".repeat(60_000));
        at.write("logo.png", b"\x89PNG\0\x01");
        let found = blocks(&at, at.root(), &["big.txt", "logo.png"]);
        assert_eq!(found.left_out, [("logo.png".to_owned(), Left::Binary)]);
        assert!(found.text.starts_with("big.txt (the first 100 KB of "));
        let body: Vec<&str> = found.text.lines().skip(2).collect();
        let (end, body) = body.split_last().unwrap();
        assert_eq!(*end, "```");
        assert!(body.iter().all(|line| line.starts_with("line ")));
        assert_eq!(
            found.note(),
            "Copied 1 file as code blocks, 1 file cut at 100 KB; left out logo.png (binary)"
        );
        let one = blocks(&at, at.root(), &["one.txt"]);
        assert!(!one.text.contains('\u{fffd}'), "no half of a letter");
        for n in 0..12 {
            at.write(&format!("many/{n}.txt"), "x\n".repeat(50_000));
        }
        let many = blocks(&at, at.root(), &["many"]);
        assert_eq!((many.files, many.left_out.len()), (10, 2));
    }
}
