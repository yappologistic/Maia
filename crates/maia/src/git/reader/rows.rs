//! The list of what is shown: the head, the commits of a comparison, the files and the changes
//! that are open below them.

use std::path::Path;

use maia_base::{say, time};
use maia_fs::kind::Kind;
use maia_git::changed::{BLOCKS, Change, ChangedFile, Lines};
use maia_git::people;
use maia_git::tree::TreeFolder;
use maia_ui::{FileSign, IconButton, Look, icons, line, spinner, style};
use rune::{El, ScrollSpec, Tx, WheelEvent};

use super::{About, Line, Reader};
use crate::app::App;
use crate::git::diff::{self, Draw, Seen};
use crate::git::faces::disc;
use crate::git::marks::sign_of_change;
use crate::git::naming::short;
use crate::git::page::{reader_mut, reader_of};
use crate::panels::Id;
use crate::signs;

/// The height of a file's row.
const HIGH: f32 = 30.0;
/// How far a folder moves what is in it.
const STEP: f32 = 16.0;
/// A name this short is whole; a longer one gives way after its folder has.
const SHORT: usize = 14;

/// Where a reader is drawn.
#[derive(Clone, Copy)]
pub struct Place {
    pub id: Id,
    pub room: [f32; 2],
    /// Whether the keyboard is in it.
    pub has_keys: bool,
}

/// The reader below its bar.
pub fn view(app: &App, reader: &Reader, place: Place) -> El {
    let Place { id, room, .. } = place;
    if let Some(as_of) = &reader.as_of {
        return as_of.view(app, id, room);
    }
    let key = reader.key(id);
    let version = (id, reader.version, reader.subject_key());
    let rows = rune::col()
        .key("rows")
        .w_full()
        .growth(rune::GrowthSpec::default())
        .virtual_rows(
            reader.lines.len(),
            HIGH,
            move |app: &App, at| match reader_of(app, id).and_then(|it| it.lines.get(at)) {
                Some(line) => row_key(line).into(),
                None => "".into(),
            },
            move |app: &App, at| {
                let Some(reader) = reader_of(app, id) else {
                    return rune::el().h(HIGH);
                };
                reader.row(app, place, at)
            },
        )
        .virtual_rows_version(version);
    let list = rune::col()
        .key(key)
        .size(room[0], room[1])
        .scroll(ScrollSpec::default())
        .pb(16.0)
        .child(rows);
    // Lines wider than the room move together.
    list.on_wheel(move |app: &mut App, wheel: WheelEvent, _: &mut Tx| {
        diff::across(app, wheel)
            .zip(reader_mut(app, id))
            .is_some_and(|(by, reader)| reader.move_across(by, room[0]))
    })
}

/// Rows keep their place in the list by what they are.
fn row_key(line: &Line) -> String {
    match line {
        Line::Head => "head".into(),
        Line::Side(is_new) => format!("side/{is_new}"),
        Line::Of(is_new, at) => format!("of/{is_new}/{at}"),
        Line::More(is_new) => format!("more/{is_new}"),
        Line::Files => "files".into(),
        Line::Folder(at, _) => format!("folder/{at}"),
        Line::File(at, _) => format!("file/{at}"),
        Line::Change(file, row) => format!("change/{file}/{row}"),
        Line::Gap(file) => format!("gap/{file}"),
    }
}

impl Reader {
    fn subject_key(&self) -> String {
        match &self.about {
            About::One(told) => told.hash.clone(),
            About::Two(two) => two.names.join(".."),
        }
    }

    /// The key of the viewport: each commit has its own, which begins at its top.
    pub(super) fn key(&self, id: Id) -> String {
        let of = self.subject_key();
        match self.large {
            Some(file) => format!("git/{id}/{of}/large/{file}"),
            None => format!("git/{id}/{of}"),
        }
    }

    /// Moves the lines of changes to the side. False when they all fit.
    pub(super) fn move_across(&mut self, by: f32, width: f32) -> bool {
        let laid = self.open.iter().filter_map(|open| match &open.seen {
            Some(Seen::Lines(_, laid)) => Some(Draw::beyond(laid, width)),
            _ => None,
        });
        let most = laid.fold(0.0, f32::max);
        if self.wraps || most <= 0.0 {
            return false;
        }
        self.across = (self.across + by).clamp(0.0, most);
        true
    }

    fn row(&self, app: &App, place: Place, at: usize) -> El {
        let Some(line) = self.lines.get(at) else {
            return rune::el().h(HIGH);
        };
        let id = place.id;
        match *line {
            Line::Head => self.head(app, id),
            Line::Side(is_new) => self.side(app, id, is_new),
            Line::Of(is_new, at) => self.commit_of_side(app, id, is_new, at),
            Line::More(is_new) => self.more(app, is_new),
            Line::Files => self.files_bar(app, id),
            Line::Folder(at, depth) => match self.tree.as_ref().and_then(|tree| tree.folder(at)) {
                Some(folder) => self.folder_row(app, id, at, folder, depth),
                None => rune::el().h(HIGH),
            },
            Line::File(at, depth) => match self.file(at) {
                Some(file) => self.file_row(app, place, at, file, depth),
                None => rune::el().h(HIGH),
            },
            Line::Change(file, row) => self.change(app, file, row, place.room),
            Line::Gap(_) => rune::el().h(if self.large.is_some() { 0.0 } else { 12.0 }),
        }
    }

    fn change(&self, app: &App, file: usize, row: usize, room: [f32; 2]) -> El {
        let look = &app.look;
        match self.seen(file) {
            Some(Seen::Lines(diff, laid)) => Draw {
                look,
                diff,
                laid,
                across: self.across,
                wraps: self.wraps,
                dress: &|_, cell| cell,
                end: &|_| None,
            }
            .row(row),
            Some(Seen::Pictures(both)) => {
                let most = if self.large.is_some() {
                    (room[1] - 72.0).max(120.0)
                } else {
                    (room[0] * 0.3).clamp(96.0, 280.0)
                };
                diff::pictures(look, both, most)
            }
            Some(Seen::Nothing(why)) => diff::note(look, why),
            None => rune::el().h(HIGH),
        }
    }

    fn side(&self, app: &App, id: Id, is_new: bool) -> El {
        let look = &app.look;
        let About::Two(two) = &self.about else {
            return rune::el().h(HIGH);
        };
        let Some(known) = self.comparison() else {
            return rune::el().h(HIGH);
        };
        let (side, name, folded) = if is_new {
            (&known.new, &two.names[1], two.folded[1])
        } else {
            (&known.old, &two.names[0], two.folded[0])
        };
        let words = side.heading(name);
        let row = fold_row(look, format!("git/{id}/side/{is_new}"), &words, folded).on_press(
            move |app: &mut App| {
                if let Some(reader) = reader_mut(app, id) {
                    reader.fold_side(is_new);
                }
            },
        );
        rune::row().w_full().px(8.0).child(row)
    }

    fn commit_of_side(&self, app: &App, id: Id, is_new: bool, at: usize) -> El {
        let look = &app.look;
        let c = &look.colors;
        let known = self.comparison();
        let side = known.map(|it| if is_new { &it.new } else { &it.old });
        let Some(commit) = side.and_then(|side| side.commits().nth(at)) else {
            return rune::el().h(HIGH);
        };
        let hash = commit.hash().to_owned();
        let picture = app
            .git
            .faces
            .of_author(commit.email(), commit.hash(), &self.repository);
        let who = (commit.email(), commit.author());
        let ago = people::short_ago(commit.time(), time::now());
        let told = format!(
            "{}, by {}, {ago}, {}",
            commit.subject(),
            commit.author(),
            short(&hash)
        );
        let row = rune::row()
            .key(format!("git/{id}/of/{hash}"))
            .w_full()
            .h(HIGH)
            .px(12.0)
            .gap(8.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("button")
            .label(told)
            .child(rune::el().w(16.0))
            .child(disc(look, picture.as_ref(), who, 18.0))
            .child(
                line(commit.subject().to_owned(), style::TEXT, c.ink)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(line(short(&hash).to_owned(), style::CODE, c.quiet))
            .child(
                line(ago, style::META, c.quiet)
                    .w(32.0)
                    .align(rune::Align::End),
            );
        let row = look
            .answers(row, None)
            .on_press(move |app: &mut App, tx: &mut Tx| app.go_to_commit(id, &hash, tx));
        rune::row().w_full().px(8.0).child(row)
    }

    fn more(&self, app: &App, is_new: bool) -> El {
        let known = self.comparison();
        let side = known.map(|it| if is_new { &it.new } else { &it.old });
        let listed = side.map_or(0, |side| side.commits().count());
        let words = format!("These are the newest {}", say::number(listed as u64));
        rune::row()
            .w_full()
            .h(HIGH)
            .pl(44.0)
            .items_center()
            .child(line(words, style::META, app.look.colors.quiet))
    }

    fn files_bar(&self, app: &App, id: Id) -> El {
        let look = &app.look;
        let c = &look.colors;
        let Some(found) = self.found() else {
            return rune::el().h(HIGH);
        };
        let bar = rune::row()
            .w_full()
            .h(40.0)
            .pl(20.0)
            .pr(12.0)
            .gap(10.0)
            .items_center();
        if found.files.is_empty() {
            let words = match &self.about {
                About::One(_) => "No files changed",
                About::Two(_) => "No files differ",
            };
            return bar.child(line(words, style::SECTION, c.quiet));
        }
        let sum = Lines {
            added: found.added.min(u64::from(u32::MAX)) as u32,
            removed: found.removed.min(u64::from(u32::MAX)) as u32,
        };
        let by_folder = self.is_by_folder;
        let tree = self.tree.is_some().then(|| {
            let (icon, words) = if by_folder {
                (&icons::LIST, "Show as One List")
            } else {
                (&icons::LIST_TREE, "Group by Folder")
            };
            IconButton::new(look, format!("git/{id}/tree"), icon, words)
                .on_press(move |app: &mut App| {
                    if let Some(reader) = reader_mut(app, id) {
                        reader.group(!by_folder);
                    }
                })
                .el()
        });
        bar.child(line(found.summary(), style::SECTION, c.ink).role("heading"))
            .children(counts(look, sum))
            .child(rune::el().grow(1.0))
            .children(tree)
            .children(self.way_buttons(app, id))
    }

    fn folder_row(&self, app: &App, id: Id, at: usize, folder: &TreeFolder, depth: u16) -> El {
        let look = &app.look;
        let folded = self.tree.as_ref().is_some_and(|tree| tree.is_folded(at));
        let words = format!("{} \u{b7} {}", folder.name, folder.files);
        let key = format!("git/{id}/folder/{at}");
        let row = fold_row(look, key, &words, folded).on_press(move |app: &mut App| {
            if let Some(reader) = reader_mut(app, id) {
                reader.fold(at);
            }
        });
        let into = f32::from(depth.min(8)) * STEP;
        rune::row().w_full().pl(8.0 + into).pr(8.0).child(row)
    }

    fn file_row(&self, app: &App, place: Place, at: usize, file: &ChangedFile, depth: u16) -> El {
        let look = &app.look;
        let c = &look.colors;
        let id = place.id;
        let is_open = self.is_open(at);
        let is_at = place.has_keys && self.at == at;
        let in_tree = self.tree.is_some() && self.is_by_folder;
        let is_coming = is_open && self.seen(at).is_none();
        let numbers = file.lines.filter(|_| !is_coming);
        let end = match file.lines {
            _ if is_coming => Some(spinner(look, 14.0, c.quiet)),
            Some(lines) => Some(blocks(look, lines)),
            None if is_open => None,
            None => Some(line("Not text", style::META, c.quiet)),
        };
        let large = IconButton::new(
            look,
            format!("git/{id}/large/{at}"),
            &icons::MAXIMIZE,
            format!("Open the Change of {} Large", name(&file.path)),
        )
        .size(24.0)
        .on_press(move |app: &mut App| {
            if let Some(reader) = reader_mut(app, id) {
                reader.show_large(Some(at));
            }
        })
        .el()
        .pin(None, Some(0.0), Some(0.0), None)
        .group_opacity(0.0, 1.0);
        // The button comes in place of what stands at the end, so that the name keeps the room.
        let end = rune::row()
            .min_w(24.0)
            .h(24.0)
            .items_center()
            .justify_end()
            .children(end.map(|end| end.group_opacity(1.0, 0.0)))
            .child(large);
        let turned = if is_open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        };
        let row = rune::row()
            .key(format!("git/{id}/file/{at}"))
            .w_full()
            .h(HIGH)
            .pl(4.0)
            .pr(12.0)
            .gap(8.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .hover_group()
            .role("button")
            .expanded(is_open)
            .label(in_words(file))
            .child(rune::icon(turned, 14.0).color(c.quiet))
            .child(letter(look, file.change, &file.explained()))
            .child(rune::icon(sign(&file.path).icon, 16.0).color(sign(&file.path).color(look)))
            .child(file_name(look, file, !in_tree, place.room[0]))
            .child(rune::el().grow(1.0))
            .children(numbers.into_iter().flat_map(|lines| counts(look, lines)))
            .child(end);
        let row = look
            .answers(row, is_at.then_some(c.selected))
            .on_press(move |app: &mut App| {
                if let Some(reader) = reader_mut(app, id) {
                    reader.toggle(at);
                }
            })
            .on_double_press(move |app: &mut App| {
                if let Some(reader) = reader_mut(app, id) {
                    reader.show_large(Some(at));
                }
            })
            .on_secondary_press(move |app: &mut App, _, _: &mut Tx| {
                app.changed_file_menu(id, at);
            });
        let into = f32::from(depth.min(8)) * STEP;
        rune::row().w_full().pl(12.0 + into).pr(8.0).child(row)
    }
}

/// The heading of something that folds.
pub fn fold_row(look: &Look, key: String, words: &str, folded: bool) -> El {
    let c = &look.colors;
    let icon = if folded {
        &icons::CHEVRON_RIGHT
    } else {
        &icons::CHEVRON_DOWN
    };
    let row = rune::row()
        .key(key)
        .w_full()
        .h(HIGH)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("button")
        .expanded(!folded)
        .label(words.to_owned())
        .child(rune::icon(icon, 14.0).color(c.quiet))
        .child(
            line(words.to_owned(), style::LABEL, c.ink)
                .shrink()
                .min_w(0.0),
        );
    look.answers(row, None)
}

fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// The sign of the file at `path`, by its name.
pub fn sign(path: &Path) -> &'static FileSign {
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    signs::of_kind(Kind::of(name, false, false))
}

/// "M" on a ground of its colour, and what it means.
pub fn letter(look: &Look, change: Change, told: &str) -> El {
    let sign = sign_of_change(look, change);
    let badge = rune::row()
        .size(18.0, 18.0)
        .center()
        .radius(look.corner(style::TINY))
        .fill(sign.color.alpha(0.13))
        .role("img")
        .child(line(sign.letter, style::HEAD, sign.color).a11y_hidden());
    look.told(badge, told, &[])
}

/// The name of a changed file, what it was called, and the folder it is in.
pub fn file_name(look: &Look, file: &ChangedFile, with_folder: bool, width: f32) -> El {
    let c = &look.colors;
    let now = line(name(&file.path), style::TEXT, c.ink).truncate_middle();
    let now = if file.change == Change::Deleted {
        now.strike(0, name(&file.path).len(), None).color(c.quiet)
    } else {
        now
    };
    let now = if name(&file.path).chars().count() <= SHORT {
        now
    } else {
        now.shrink().min_w(48.0)
    };
    let was = file.from.as_deref().map(name);
    let was = was.filter(|was| *was != name(&file.path));
    let was = was.map(|was| {
        let was = line(was, style::TEXT, c.quiet).truncate_middle();
        [
            was.shrink().min_w(24.0),
            line("\u{2192}", style::TEXT, c.quiet),
        ]
    });
    let folder = file.path.parent().filter(|it| !it.as_os_str().is_empty());
    let folder = folder.filter(|_| with_folder && width >= 360.0);
    let folder = folder.map(|folder| {
        line(folder.to_string_lossy().into_owned(), style::META, c.quiet)
            .truncate_head()
            .shrink()
            .min_w(0.0)
    });
    rune::row()
        .gap(6.0)
        .items_center()
        .shrink()
        .min_w(48.0)
        .children(was.into_iter().flatten())
        .child(now)
        .children(folder)
}

/// "+20" and "−7". A side without lines is not said.
pub fn counts(look: &Look, lines: Lines) -> Vec<El> {
    let c = &look.colors;
    let side = |many: u32, sign: &str, color| {
        let words = format!("{sign}{}", say::number(u64::from(many)));
        let words = rune::text(words).font(style::META).color(color);
        // The name beside it gives way first.
        (many > 0).then(|| words.nowrap())
    };
    let added = side(lines.added, "+", c.good);
    let removed = side(lines.removed, "\u{2212}", c.danger);
    added.into_iter().chain(removed).collect()
}

/// A file for those who hear it: its path, what became of it, and how many lines changed.
pub fn in_words(file: &ChangedFile) -> String {
    let mut words = format!("{}, {}", file.shown(), file.explained());
    let lines = file.lines.unwrap_or_default();
    for (many, what) in [(lines.added, "added"), (lines.removed, "removed")] {
        if many > 0 {
            words = format!("{words}, {} {what}", say::number(u64::from(many)));
        }
    }
    words
}

/// Five small blocks that say how much of a change was added and removed.
pub fn blocks(look: &Look, lines: Lines) -> El {
    let c = &look.colors;
    let (added, removed) = lines.blocks();
    let block = |at: u8| {
        let color = if at < added {
            c.good
        } else if at < added + removed {
            c.danger
        } else {
            c.line
        };
        rune::el()
            .size(7.0, 7.0)
            .radius(look.corner(1.5))
            .fill(color)
    };
    rune::row()
        .gap(2.0)
        .items_center()
        .a11y_hidden()
        .children((0..BLOCKS).map(block))
}
