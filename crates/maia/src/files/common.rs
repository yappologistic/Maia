//! What several dialogs here share.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use maia_base::names::{extension_at, shown};
use maia_base::no_bin;
use maia_fs::kind::Kind;
use maia_ui::{IconButton, Look, file_sign, folder_sign, icons, line, style, words};
use rune::{El, TextEdit, Tx};

use crate::app::App;
use crate::signs;

/// The sign of what is at `path`, by its name alone.
pub fn sign(look: &Look, path: &Path, folder: bool, size: f32) -> El {
    if folder {
        return folder_sign(look, size, None, None);
    }
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    let ending = name.get(extension_at(name)..).unwrap_or_default();
    file_sign(look, signs::of_kind(Kind::of_extension(ending)), size, None).a11y_hidden()
}

/// The name of what is at `path`, as it is read.
pub fn name(path: &Path) -> String {
    shown(path.file_name().unwrap_or(path.as_os_str()))
}

/// The same as it is, for what is typed, copied or compared.
pub fn true_name(path: &Path) -> Cow<'_, str> {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
}

/// What happens to what is replaced on a disk without a trash.
pub const GONE_FOR_GOOD: &str = concat!(no_bin!(), ": what is replaced is gone for good");

/// What a new file is called until it is given a name.
pub const NEW_FILE: &str = "New file.txt";

/// `name` to be typed over. The part before the extension is chosen, since that is what one wants
/// to change; a folder has no extension.
pub fn to_be_typed(name: String, folder: bool) -> TextEdit {
    let stem = if folder { name.len() } else { stem(&name) };
    let mut edit = TextEdit::new(name);
    (edit.anchor, edit.focus) = (0, stem);
    edit
}

/// How long the part of `name` before its extension is.
fn stem(name: &str) -> usize {
    let end = extension_at(name.as_bytes());
    let stem = name.get(..end).unwrap_or(name);
    stem.trim_end_matches('.').len()
}

/// Chooses the next part of a name: from the part before the extension to all of it, then to the
/// extension, and round again.
pub fn choose_next_part(edit: &mut TextEdit) {
    let (stem, whole) = (stem(&edit.text), edit.text.len());
    let chosen = (edit.anchor.min(edit.focus), edit.anchor.max(edit.focus));
    (edit.anchor, edit.focus) = if chosen == (0, whole) && stem < whole {
        (stem + 1, whole)
    } else if chosen == (0, stem) {
        (0, whole)
    } else {
        (0, stem)
    };
}

/// What is said when `paths` went on the clipboard.
pub fn on_clipboard(paths: &[PathBuf], cut: bool) -> String {
    format!("{} {}", if cut { "Cut" } else { "Copied" }, what(paths))
}

/// "letter.txt", or "3 items".
pub fn what(paths: &[impl AsRef<Path>]) -> String {
    match paths {
        [one] => name(one.as_ref()),
        many => maia_base::say::count(many.len(), "item", "items"),
    }
}

/// A number with a button on each side of it that makes it one less and one more.
pub fn stepper(
    look: &Look,
    key: &str,
    label: &str,
    now: u32,
    range: std::ops::RangeInclusive<u32>,
    set: impl Fn(&mut App, u32) + Clone + 'static,
) -> El {
    let button = |end: &str, icon, words: String, to: u32| {
        let set = set.clone();
        IconButton::new(look, format!("{key}/{end}"), icon, words)
            .off(to == now)
            .on_press(move |app: &mut App, _: &mut Tx| set(app, to))
            .el()
    };
    let less = now.saturating_sub(1).max(*range.start());
    let more = (now + 1).min(*range.end());
    rune::row()
        .key(key.to_owned())
        .h(style::HIGH)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .fill(look.colors.field)
        .role("group")
        .label(format!("{label}: {now}"))
        .child(button(
            "less",
            &icons::MINUS,
            format!("Fewer {label}"),
            less,
        ))
        .child(rune::row().w(32.0).center().child(line(
            now.to_string(),
            style::META,
            look.colors.ink,
        )))
        .child(button("more", &icons::PLUS, format!("More {label}"), more))
}

/// A name that says what is beside it, in a column `wide` points wide.
pub fn labelled(look: &Look, label: &str, wide: f32, value: El) -> El {
    rune::row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            line(label, style::TEXT, look.colors.quiet)
                .truncate()
                .w(wide),
        )
        .child(value.grow(1.0).shrink().min_w(0.0))
}

/// The names of `paths` one below the other, the first few of them, and how many more there are.
pub fn names(look: &Look, paths: &[impl AsRef<Path>], most: usize) -> El {
    let c = &look.colors;
    let shown = paths.iter().take(most);
    let more = paths.len().saturating_sub(most);
    let rows = shown.map(|path| {
        let path = path.as_ref();
        rune::row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(sign(look, path, false, 16.0))
            .child(
                line(name(path), style::TEXT, c.ink)
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            )
    });
    let more = (more > 0).then(|| {
        words(
            format!("and {} more", maia_base::say::number(more as u64)),
            style::TEXT,
            c.quiet,
        )
    });
    rune::col().w_full().gap(4.0).children(rows).children(more)
}
