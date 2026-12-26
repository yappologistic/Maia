//! The folders everybody has, such as the one for documents: people move them.

use std::path::{Path, PathBuf};

use crate::files;
use crate::paths::Known;

/// What the folder for films is called.
pub(crate) const FILMS: &str = "Videos";

/// Where `known` is by `user-dirs.dirs` in the folder of settings, which has lines like
/// `XDG_MUSIC_DIR="$HOME/Music"`.
pub(crate) fn folder(known: Known, home: &Path, config: &Path) -> Option<PathBuf> {
    let written = files::read_start(&config.join("user-dirs.dirs"), 64 << 10)?;
    named(&String::from_utf8_lossy(&written), known, home)
}

fn named(written: &str, known: Known, home: &Path) -> Option<PathBuf> {
    let key = match known {
        Known::Desktop => "XDG_DESKTOP_DIR",
        Known::Downloads => "XDG_DOWNLOAD_DIR",
        Known::Documents => "XDG_DOCUMENTS_DIR",
        Known::Music => "XDG_MUSIC_DIR",
        Known::Pictures => "XDG_PICTURES_DIR",
        Known::Videos => "XDG_VIDEOS_DIR",
        Known::Templates => "XDG_TEMPLATES_DIR",
        Known::Public => "XDG_PUBLICSHARE_DIR",
    };
    let lines = written.lines().rev();
    let mut values = lines.filter_map(|line| line.trim().split_once('='));
    let (_, value) = values.find(|(name, _)| name.trim() == key)?;
    let value = value.trim().trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(below) => home.join(below.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_where_the_person_put_them() {
        let written = "# made by hand\nXDG_MUSIC_DIR=\"$HOME/Lieder\"\n\
                       XDG_VIDEOS_DIR=\"/data/films\"\nXDG_PICTURES_DIR=\"pictures\"\n\
                       XDG_MUSIC_DIR = \"$HOME/Musik\"\nnot a line\n";
        let at = |known| named(written, known, Path::new("/h"));
        assert_eq!(at(Known::Music), Some("/h/Musik".into()), "the last holds");
        assert_eq!(at(Known::Videos), Some("/data/films".into()));
        assert_eq!((at(Known::Pictures), at(Known::Desktop)), (None, None));
    }
}
