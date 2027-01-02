//! Where things are kept: by the XDG base directory rules on Linux, and where each of the other
//! systems has them unless the environment follows those rules there too.

use std::borrow::Cow;
use std::env;
use std::path::{
    Component, MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path, PathBuf, Prefix, is_separator,
};

use crate::names;
use crate::sys::{known, places};
use crate::uri;

/// The person's home folder; the top when the system names none.
pub fn home() -> PathBuf {
    let home = env::home_dir().filter(|home| home.is_absolute());
    home.unwrap_or_else(|| PathBuf::from(MAIN_SEPARATOR_STR))
}

/// A base directory from the environment. The specification has relative ones ignored.
fn base(variable: &str, otherwise: impl FnOnce(&Path) -> PathBuf) -> PathBuf {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| otherwise(&home()))
}

/// `$XDG_CONFIG_HOME`, shared with every program.
pub fn config_home() -> PathBuf {
    base("XDG_CONFIG_HOME", places::config)
}

/// `$XDG_DATA_HOME`, shared with every program.
pub fn data_home() -> PathBuf {
    base("XDG_DATA_HOME", places::data)
}

/// `$XDG_STATE_HOME`, shared with every program.
pub fn state_home() -> PathBuf {
    base("XDG_STATE_HOME", places::state)
}

/// `$XDG_CACHE_HOME`, shared with every program.
pub fn cache_home() -> PathBuf {
    base("XDG_CACHE_HOME", places::cache)
}

/// `$XDG_RUNTIME_DIR`, or what else the system has for this person's session alone.
pub fn runtime_dir() -> Option<PathBuf> {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(places::runtime)
}

/// What the sidebar of Finder has besides the folders everyone has, and what it calls that, in the
/// home folder `home`: the programs and iCloud Drive, those that are there. None on other systems.
/// Reads the disk.
pub fn beside_known(home: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut all = places::beside_known(home);
    all.retain(|(_, path)| path.is_dir());
    all
}

/// Where programs of this person's own are installed. The specification gives it no variable.
pub fn bin_home() -> PathBuf {
    home().join(".local/bin")
}

/// The data directories of the system, most important first (`$XDG_DATA_DIRS`).
pub fn data_dirs() -> Vec<PathBuf> {
    list("XDG_DATA_DIRS", places::system_data)
}

/// The configuration directories of the system, most important first (`$XDG_CONFIG_DIRS`).
pub fn config_dirs() -> Vec<PathBuf> {
    list("XDG_CONFIG_DIRS", places::system_config)
}

fn list(variable: &str, otherwise: impl FnOnce() -> Vec<PathBuf>) -> Vec<PathBuf> {
    let Some(dirs) = env::var_os(variable).filter(|dirs| !dirs.is_empty()) else {
        return otherwise();
    };
    env::split_paths(&dirs)
        .filter(|path| path.is_absolute())
        .collect()
}

/// Settings.
pub fn config_dir() -> PathBuf {
    config_home().join(places::OUR_CONFIG)
}

/// What the person made: bookmarks, layouts, smart folders.
pub fn data_dir() -> PathBuf {
    data_home().join(places::OUR_DATA)
}

/// What a run leaves for the next one: the session, undo, the crash log.
pub fn state_dir() -> PathBuf {
    state_home().join(places::OUR_STATE)
}

/// What can be made again.
pub fn cache_dir() -> PathBuf {
    cache_home().join(places::OUR_CACHE)
}

/// The small pictures of files. Where all programs of the desktop share them, it is that folder.
pub fn thumbnails() -> PathBuf {
    places::thumbnails(&cache_home())
}

/// A folder that everybody has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(missing_docs, reason = "they say what they are for")]
pub enum Known {
    Desktop,
    Downloads,
    Documents,
    Music,
    Pictures,
    Videos,
    Templates,
    Public,
}

impl Known {
    /// All of them.
    pub const ALL: [Self; 8] = [
        Self::Desktop,
        Self::Downloads,
        Self::Documents,
        Self::Music,
        Self::Pictures,
        Self::Videos,
        Self::Templates,
        Self::Public,
    ];

    /// Where the person with this home folder and this folder of settings (all programs', as
    /// [`config_home`] is) has it, whether it is there or not. `None` when it is turned off, which
    /// is written as the home folder itself. Reads the disk.
    pub fn of(self, home: &Path, config: &Path) -> Option<PathBuf> {
        let usual = match self {
            Self::Desktop => "Desktop",
            Self::Downloads => "Downloads",
            Self::Documents => "Documents",
            Self::Music => "Music",
            Self::Pictures => "Pictures",
            Self::Videos => known::FILMS,
            Self::Templates => "Templates",
            Self::Public => "Public",
        };
        let folder = known::folder(self, home, config).unwrap_or_else(|| home.join(usual));
        (folder != home).then_some(folder)
    }
}

/// `path` without links in it, as a person knows it. An error when nothing is there.
pub fn real(path: &Path) -> std::io::Result<PathBuf> {
    crate::sys::disk::real(path)
}

/// `path` from the top, for a program that is given it. An error when the program would take it for
/// another file, as some of Windows do with a name that ends in a dot.
pub fn whole(path: &Path) -> std::io::Result<PathBuf> {
    crate::sys::disk::whole(path)
}

/// A path as a person writes it: `~`, `~/…` and the names of variables, written as the system has
/// them, stand for what they mean.
pub fn expand(typed: &str) -> PathBuf {
    expand_at(typed, &home())
}

/// The same for a person whose home folder is `home`.
pub fn expand_at(typed: &str, home: &Path) -> PathBuf {
    let typed = typed.trim();
    match typed.strip_prefix('~') {
        Some("") => home.to_owned(),
        Some(rest) if rest.starts_with(is_separator) => {
            home.join(places::expand(rest.trim_start_matches(is_separator)))
        }
        _ => places::whole(places::expand(typed).into()),
    }
}

/// Whether `typed` begins as the path of something does, and not as a name does.
pub fn is_path(typed: &str) -> bool {
    typed.starts_with(['~', places::VARIABLE])
        || typed.starts_with(is_separator)
        || places::begins_drive(typed)
}

/// The plain path that is in `text`, where that is a path as something else writes one: in quotes, as
/// a `file://` address, or with the signs of a shell before its blanks. Nothing for a path that is
/// plain already, and for what is no path.
pub fn plain(text: &str) -> Option<String> {
    let text = text.trim();
    if let Some(path) = uri::to_path(text) {
        return path.into_os_string().into_string().ok();
    }
    let quoted = ['"', '\''].into_iter().find_map(|quote| {
        let inner = text.strip_prefix(quote)?.strip_suffix(quote)?;
        is_path(inner).then(|| inner.to_owned())
    });
    if let Some(inner) = quoted {
        // A quote in a word of a shell ends it, stands for itself and begins it again.
        return Some(if places::QUOTES_IN_NAMES {
            inner.replace("'\\''", "'")
        } else {
            inner
        });
    }
    // Elsewhere the backslash stands between folders.
    if !places::QUOTES_IN_NAMES || !is_path(text) || !text.contains("\\ ") {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        out.push(match letter {
            '\\' => letters.next().unwrap_or(letter),
            _ => letter,
        });
    }
    Some(out)
}

/// The path that `bytes` are with `/` between its names, as programs write one that go by it on
/// every system.
pub fn from_slashes(bytes: &[u8]) -> PathBuf {
    names::from_bytes(separated(bytes.to_vec())).into()
}

/// The path that another program gave as `argument`.
pub fn from_argument(argument: &[u8]) -> PathBuf {
    from_slashes(&unquoted(argument.to_vec(), places::QUOTES_IN_NAMES))
}

/// `argument` with the backslash that Windows takes off its end. The top of a drive is given as
/// `"C:\"`, of which the last two are read as a quote that belongs to the word. No name has one
/// there.
fn unquoted(mut argument: Vec<u8>, in_names: bool) -> Vec<u8> {
    if let Some(last) = argument
        .last_mut()
        .filter(|last| **last == b'"' && !in_names)
    {
        *last = b'\\';
    }
    argument
}

/// The bytes of a path, or of many, with what the system has between names in place of `/`.
pub fn separated(mut bytes: Vec<u8>) -> Vec<u8> {
    if MAIN_SEPARATOR != '/' {
        exchange(&mut bytes, b'/', MAIN_SEPARATOR as u8);
    }
    bytes
}

/// Words that someone typed to find a path, with what the system has between names in place of
/// `/`: both are typed where they differ.
pub fn typed(words: &str) -> Cow<'_, str> {
    if MAIN_SEPARATOR == '/' || !words.contains('/') {
        return words.into();
    }
    words.replace('/', MAIN_SEPARATOR_STR).into()
}

/// The bytes of a path with `/` between its names.
pub fn with_slashes(path: &[u8]) -> Cow<'_, [u8]> {
    if MAIN_SEPARATOR == '/' || !path.contains(&(MAIN_SEPARATOR as u8)) {
        return path.into();
    }
    let mut bytes = path.to_vec();
    exchange(&mut bytes, MAIN_SEPARATOR as u8, b'/');
    bytes.into()
}

fn exchange(bytes: &mut [u8], old: u8, new: u8) {
    for byte in bytes.iter_mut().filter(|byte| **byte == old) {
        *byte = new;
    }
}

/// `path` with the home folder written as `~`, for showing.
pub fn short(path: &Path) -> String {
    short_at(path, &home())
}

/// The same for a person whose home folder is `home`.
pub fn short_at(path: &Path, home: &Path) -> String {
    names::shown(&*from_home(path, home))
}

/// `path` as the person whose home folder is `home` would type it: `~` stands for that folder.
pub fn from_home<'a>(path: &'a Path, home: &Path) -> Cow<'a, Path> {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => Path::new("~").into(),
        Ok(rest) => Path::new("~").join(rest).into(),
        Err(_) => path.into(),
    }
}

/// Whether `to`, which a file or a program from anywhere names, is on another computer than
/// `from`. Windows signs in to every computer whose files are so much as looked for, so such a
/// name could have it show the person's password there: only what is on that computer already may
/// lead to it.
pub fn leads_away(from: &Path, to: &Path) -> bool {
    let share = |path: &Path| match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) => None,
            _ => Some(prefix.as_os_str().to_ascii_lowercase()),
        },
        _ => None,
    };
    share(to).is_some_and(|there| share(from) != Some(there))
}

/// The folder that `path` is in. What is at the top is in itself.
pub fn above(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

/// The top of what `path` is in: `/`, or the drive or share where there are several.
pub fn top(path: &Path) -> &Path {
    path.ancestors().last().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever a folder is called: in the dress that we and others give a path it is found again, and
    /// a plain one stays as it is.
    #[test]
    fn a_path_comes_out_of_what_it_is_dressed_in() {
        maia_testkit::cases(5_000, |dice| {
            let letters = ['a', 'é', ' ', '\'', '%', '(', '$', '.', '漢', '&'];
            let name = |dice: &mut maia_testkit::Dice| -> String {
                let some = (0..dice.below(8)).map(|_| letters[dice.below(letters.len())]);
                format!("x{}x", some.collect::<String>())
            };
            let top = env::temp_dir();
            let top = top.ancestors().last().unwrap().to_owned();
            let path = top.join(name(dice)).join(name(dice));
            let text = path.to_str().unwrap();
            assert_eq!(plain(&format!("\"{text}\"")).as_deref(), Some(text));
            assert_eq!(plain(&places::quote(text)).as_deref().unwrap_or(text), text);
            assert_eq!(plain(&uri::from_path(&path)).as_deref(), Some(text));
            assert_eq!(plain(text), None, "{text}");
        });
        for text in [
            "",
            "'",
            "\"",
            "\"\"",
            "'a'",
            "a b",
            "~",
            "file://",
            "file://far/x",
            "\"~",
        ] {
            assert_eq!(plain(text), None, "{text}");
        }
        if places::QUOTES_IN_NAMES {
            assert_eq!(
                plain(r"/a/My\ File\ \(1\).txt").unwrap(),
                "/a/My File (1).txt"
            );
            assert_eq!(plain(r"~/My\ File").unwrap(), "~/My File");
            assert_eq!(plain(r"/a/with\one"), None, "it may be called so");
            assert_eq!(plain("/a/b\\ \\").unwrap(), "/a/b \\");
        }
    }

    #[test]
    fn the_top_of_a_drive_is_no_name_with_a_quote() {
        let read = |argument: &[u8], in_names| unquoted(argument.to_vec(), in_names);
        assert_eq!(read(b"C:\"", false), br"C:\");
        assert_eq!(read(b"\\\\nas\\share\"", false), br"\\nas\share\");
        assert_eq!(read(br"C:\a b", false), br"C:\a b");
        assert_eq!(read(b"", false), b"");
        assert_eq!(read(b"/a \"b\"", true), b"/a \"b\"", "a name like others");
        let top = env::temp_dir();
        let top = top.ancestors().last().unwrap();
        let given = top.to_str().unwrap();
        let given = match given.strip_suffix('\\') {
            Some(start) => format!("{start}\""),
            None => given.to_owned(),
        };
        assert_eq!(from_argument(given.as_bytes()), top);
    }

    #[test]
    fn typed_paths_mean_what_a_shell_would_make_of_them() {
        let home = home();
        assert_eq!(expand(" ~ "), home);
        assert_eq!(expand("~/a b"), home.join("a b"));
        assert_eq!(expand("~other/x"), PathBuf::from("~other/x"));
        let odd = Path::new(MAIN_SEPARATOR_STR).join("price $ 5%");
        assert!(expand("/price $ 5%").ends_with(odd.strip_prefix(top(&odd)).unwrap()));
        assert_eq!(
            expand_at("~/x", Path::new("/of/ada")),
            Path::new("/of/ada").join("x")
        );
    }

    #[test]
    fn a_path_is_told_from_a_name() {
        for path in ["/", "/etc", "~", "~/a"] {
            assert!(is_path(path), "{path}");
        }
        for name in ["", "notes", "a/b", "notes: old", ".hidden"] {
            assert!(!is_path(name), "{name}");
        }
        assert_eq!(above(Path::new("/a/b")), Path::new("/a"));
        assert_eq!(
            (above(top(&home())), top(&home())),
            (top(&home()), top(&home()))
        );
    }

    #[test]
    fn everybody_has_the_known_folders_in_a_home() {
        let home = Path::new("/nobody's");
        let known = |known: Known| known.of(home, Path::new("/nowhere"));
        assert_eq!(known(Known::Music), Some(home.join("Music")));
        let own = Known::ALL.map(|known| known.of(&super::home(), &config_home()));
        assert!(own.iter().flatten().all(|path| path.is_absolute()));
    }

    #[test]
    fn home_is_written_short() {
        assert_eq!(short(&home()), "~");
        let below = Path::new("~").join("a").join("b");
        assert_eq!(
            short(&home().join("a").join("b")),
            below.display().to_string()
        );
        assert_eq!(short(Path::new("/nowhere/at/all")), "/nowhere/at/all");
        let odd = home().join("a\u{202e}b");
        assert!(short(&odd).ends_with("a<U+202E>b"));
        // What is typed leads back to it.
        let typed = from_home(&odd, &home()).to_string_lossy().into_owned();
        assert_eq!(expand(&typed), odd);
    }

    #[test]
    fn every_kind_of_file_has_a_folder_of_its_own() {
        let ours = [config_dir(), data_dir(), state_dir(), cache_dir()];
        for (at, one) in ours.iter().enumerate() {
            assert!(one.is_absolute(), "{}", one.display());
            for other in ours.iter().skip(at + 1) {
                assert_ne!(one, other);
            }
        }
    }

    #[test]
    fn a_path_is_typed_with_slashes_everywhere() {
        let path = Path::new("work").join("maia").join("src");
        assert_eq!(typed("work/maia/src"), path.to_str().unwrap());
        assert_eq!(typed(path.to_str().unwrap()), path.to_str().unwrap());
        assert_eq!(typed("no path"), "no path");
    }
}
