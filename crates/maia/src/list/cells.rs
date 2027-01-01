//! What the columns of the details view say, and how wide they are.

use std::borrow::Cow;

use maia_base::names::shown;
use maia_base::say;
use maia_base::time::{self, Room};
use maia_fs::facts::Facts;
use maia_fs::listing::Item;
use maia_fs::look::{Column, GroupBy, SortKey, ViewSettings};
use maia_ui::Look;

use crate::app::App;
use crate::kinds;
use crate::tab::Tab;

/// The least width of the names, also where folders open among them, and of any other column.
pub(super) const NAMES: f32 = 180.0;
pub(super) const NAMES_IN_TREE: f32 = 260.0;
const LEAST: f32 = 48.0;
/// What makes room, one after the other, where a list is too narrow for all.
const GIVE_WAY: [Column; 3] = [Column::Files, Column::Folders, Column::Type];
/// How much narrower names get before more than that has to go.
const TIGHT: f32 = 0.75;
/// What there is to say of a drive.
const DRIVES: [Column; 4] = [Column::Name, Column::Type, Column::Size, Column::Usage];
/// Of drives these say more than of files.
const LEAST_OF_DRIVES: [(Column, f32); 2] = [(Column::Size, 150.0), (Column::Usage, 200.0)];

/// The columns of a window of Finder that nobody changed, in its order. Names have what is left.
const OF_FINDER: [(Column, f32); 4] = [
    (Column::Name, 320.0),
    (Column::Modified, 181.0),
    (Column::Size, 97.0),
    (Column::Type, 113.5),
];

/// The columns that are picked for `tab`: in the style of macOS those of Finder as long as the
/// person picked none. What is kept with the folder stays as it is then, so another style shows its
/// own.
pub fn picked<'a>(look: &Look, tab: &'a Tab) -> Cow<'a, [(Column, f32)]> {
    let columns = &tab.settings.columns;
    if look.is_mac() && *columns == ViewSettings::default().columns {
        Cow::Owned(OF_FINDER.to_vec())
    } else {
        Cow::Borrowed(columns)
    }
}

/// Changes the columns of `tab`, which are the person's own from then on, but where they are again
/// what they were at first.
pub fn change(look: &Look, tab: &mut Tab, with: impl FnOnce(&mut Tab)) {
    tab.settings.columns = picked(look, tab).into_owned();
    with(tab);
    if look.is_mac() && tab.settings.columns == OF_FINDER {
        tab.settings.columns = ViewSettings::default().columns;
    }
}

/// How wide `column` is at first.
pub fn starting_width(look: &Look, column: Column) -> f32 {
    let of_finder = OF_FINDER.iter().find(|(known, _)| *known == column);
    match of_finder.filter(|_| look.is_mac()) {
        Some((_, wide)) => *wide,
        None => column.starting_width(),
    }
}

/// What `column` is called, by the word that Finder has for it in the style of macOS.
pub fn title_of(look: &Look, column: Column) -> &'static str {
    match column {
        Column::Type if look.is_mac() => "Kind",
        _ => column.title(),
    }
}

/// The columns `tab` shows and the widths that were chosen for them: those the person picked, and
/// what the trash and the Computer page say besides. The name is always one of them.
pub fn shown_columns(look: &Look, tab: &Tab, bin: &maia_ops::Trash) -> Vec<(Column, f32)> {
    let mut columns = picked(look, tab).into_owned();
    if !columns.iter().any(|(column, _)| *column == Column::Name) {
        columns.insert(0, (Column::Name, Column::Name.starting_width()));
    }
    let mut also = |new: &[Column]| {
        for column in new {
            if !columns.iter().any(|(known, _)| known == column) {
                columns.push((*column, column.starting_width()));
            }
        }
    };
    if bin.around(tab.listing.root()).is_some() {
        also(&[Column::Original, Column::Deleted]);
    }
    if tab.shows_drives() {
        also(&[Column::Type, Column::Size, Column::Usage]);
        // Nothing else is known of a drive.
        columns.retain(|(column, _)| DRIVES.contains(column));
        for (column, width) in &mut columns {
            if let Some((_, least)) = LEAST_OF_DRIVES.iter().find(|(known, _)| known == column) {
                *width = width.max(*least);
            }
        }
    }
    // Counts of what is in folders say nothing where there are none. That a filter hides those
    // there are does not make the columns jump.
    let is_narrowed = !tab.filter.text.is_empty() && !tab.flat;
    let counted = if is_narrowed {
        &tab.view.all
    } else {
        &tab.view.shown
    };
    if counted.folders == 0 && (is_narrowed || !tab.view.items.is_empty()) {
        drop_counts(&mut columns, tab);
    }
    columns
}

/// Leaves out of `columns` those that count what is in folders, but where the list is ordered by it.
pub(super) fn drop_counts(columns: &mut Vec<(Column, f32)>, tab: &Tab) {
    if !matches!(tab.settings.sort, SortKey::Folders | SortKey::Files) {
        columns.retain(|(column, _)| !matches!(column, Column::Folders | Column::Files));
    }
}

/// The widths of `columns` in a list `wide` points wide: names take what the others leave. When
/// that is less than `names`, what can be done without goes, but for what `stays`; then names get
/// tighter, and at last the date goes. When that is not enough either the columns are wider than
/// the list, which then moves sideways.
pub fn fit(
    mut columns: Vec<(Column, f32)>,
    wide: f32,
    names: f32,
    stays: impl Fn(Column) -> bool,
) -> Vec<(Column, f32)> {
    let others = |columns: &[(Column, f32)]| -> f32 {
        let others = columns.iter().filter(|(column, _)| *column != Column::Name);
        others.map(|(_, width)| width.max(LEAST)).sum()
    };
    let tight = names * TIGHT;
    // How full a drive is says how large it is too. Of a folder it is a bar without a figure.
    let is_said_twice = columns.iter().any(|(column, _)| *column == Column::Usage)
        && columns.iter().all(|(column, _)| DRIVES.contains(column));
    let size = is_said_twice.then_some((Column::Size, names));
    let steps = GIVE_WAY
        .map(|column| (column, names))
        .into_iter()
        .chain(size);
    for (going, least) in steps.chain([(Column::Modified, tight)]) {
        if others(&columns) + least > wide && !stays(going) {
            columns.retain(|(column, _)| *column != going);
        }
    }
    let others = others(&columns);
    for (column, width) in &mut columns {
        *width = if *column == Column::Name {
            (wide - others).max(tight)
        } else {
            width.max(LEAST)
        };
    }
    columns
}

/// The least width of the names in the style of macOS.
const NAMES_OF_FINDER: f32 = 192.0;

/// The same as Finder does it: no column goes. Names get tighter, and then the list moves sideways.
pub fn fit_as_finder(mut columns: Vec<(Column, f32)>, wide: f32) -> Vec<(Column, f32)> {
    let others = columns.iter().filter(|(column, _)| *column != Column::Name);
    let others: f32 = others.map(|(_, width)| width.max(LEAST)).sum();
    for (column, width) in &mut columns {
        *width = if *column == Column::Name {
            (wide - others).max(NAMES_OF_FINDER)
        } else {
            width.max(LEAST)
        };
    }
    columns
}

/// What `column` says of `item`, as far as it is known.
pub(super) fn say(app: &App, tab: &Tab, id: u32, item: &Item<'_>, column: Column) -> String {
    say_in(app, tab, id, item, (column, Room::Wide))
}

/// What the kind of `item` is called in `wide` points in the style of macOS: one of the words that
/// Finder has for it, or Maia's whole name where that fits.
pub(super) fn whole_kind(app: &App, item: &Item<'_>, wide: f32) -> Option<String> {
    let knowledge = &app.engines.knowledge;
    let name = knowledge.type_name(item);
    if knowledge.has_system_kind(item) {
        return Some(kinds::in_list(name, wide));
    }
    (name.chars().count() as f32 * kinds::LETTER <= wide).then_some(name)
}

/// The room that a column `wide` points wide has for a date. In the style of macOS a date is
/// shortened at the same widths as in Finder of macOS 26.
pub fn room_for_date(look: &Look, wide: f32) -> Room {
    let [narrow, whole] = if look.is_mac() {
        [136.0, 171.0]
    } else {
        [128.0, 176.0]
    };
    if wide >= whole {
        Room::Wide
    } else if wide >= narrow {
        Room::Narrow
    } else {
        Room::Day
    }
}

/// The same with no more `room` than that for a date.
pub(super) fn say_in(
    app: &App,
    tab: &Tab,
    id: u32,
    item: &Item<'_>,
    (column, room): (Column, Room),
) -> String {
    if let Some(words) = app.say_of_drive(tab, id, column) {
        return words;
    }
    let facts = &app.engines.knowledge;
    let path = || tab.path_of(id).unwrap_or_default();
    let date = |at: Option<i64>| at.map(|at| app.dated(at, room));
    let nanos = |at: Option<i64>| date(at.map(|at| at.div_euclid(1_000_000_000)));
    let total = || item.is_folder().then(|| facts.total(&path)).flatten();
    let inside = || facts.inside_of(item, &path());
    let text = match column {
        Column::Type => Some(facts.short_type_name(item)),
        Column::Size if item.is_folder() => total().map(|total| app.sized(total.size)),
        Column::Size => Some(app.sized(item.size())),
        Column::Folders => total().map(|total| say::number(total.folders)),
        Column::Files => total().map(|total| say::number(total.files)),
        Column::Modified => nanos(item.modified()),
        Column::Created => nanos(item.created()),
        Column::Accessed => nanos(item.accessed()),
        Column::Deleted => date(facts.trashed(&path).and_then(|was| was.deleted)),
        Column::Original => facts
            .trashed(&path)
            .map(|was| maia_base::paths::short(was.original.parent().unwrap_or(&was.original))),
        Column::Permissions => Some(say::mode(item.mode(), item.is_folder())),
        Column::Extension => {
            (!item.is_folder()).then(|| shown(&*String::from_utf8_lossy(item.extension())))
        }
        // They are drawn, not written.
        Column::Name | Column::Tags | Column::Usage => None,
        Column::Taken => date(inside().and_then(|fact| fact.taken)),
        Column::Dimensions => inside()
            .and_then(|fact| fact.size)
            .map(maia_media::facts::dimensions),
        Column::Duration => inside()
            .and_then(|fact| fact.duration)
            .map(|seconds| time::length(seconds.round() as u64)),
    };
    text.unwrap_or_default()
}

/// Whether a list grouped by `group` has more to say about it in `column`.
pub(super) fn is_ordered_by(tab: &Tab, column: Column) -> bool {
    column.sort_key() == Some(tab.settings.sort)
        || (column == Column::Type && tab.settings.group == GroupBy::Type)
}

/// The height of the line of titles.
pub(super) fn head(look: &Look) -> f32 {
    if look.is_mac() {
        return 28.0;
    }
    (30.0 * look.room.min(1.2)).round()
}

#[cfg(test)]
mod tests {
    use Column::{Files, Modified, Name, Size, Type, Usage};

    use super::*;

    fn columns(of: &[(Column, f32)]) -> Vec<(Column, f32)> {
        of.to_vec()
    }

    #[test]
    fn names_take_what_the_others_leave() {
        let chosen = columns(&[(Name, 320.0), (Size, 90.0), (Type, 10.0)]);
        let fitted = fit(chosen, 700.0, NAMES, |_| false);
        assert_eq!(fitted, [(Name, 562.0), (Size, 90.0), (Type, LEAST)]);
    }

    #[test]
    fn a_narrow_list_of_macos_keeps_its_columns_in_their_order() {
        let fitted = fit_as_finder(OF_FINDER.to_vec(), 250.0);
        assert_eq!(fitted[0], (Name, NAMES_OF_FINDER));
        assert_eq!(fitted[1..], OF_FINDER[1..]);
        let fitted = fit_as_finder(OF_FINDER.to_vec(), 800.0);
        let all: f32 = fitted.iter().map(|(_, width)| width).sum();
        assert!((all - 800.0).abs() < 0.01, "names have what is left");
    }

    #[test]
    fn a_narrow_list_gives_up_what_says_least_and_keeps_names_that_can_be_read() {
        let chosen = columns(&[(Type, 130.0), (Name, 320.0), (Files, 70.0), (Size, 90.0)]);
        let at = |wide: f32, ordered: Option<Column>| {
            fit(chosen.clone(), wide, NAMES, |column| {
                Some(column) == ordered
            })
        };
        let all = [(Type, 130.0), (Name, 190.0), (Files, 70.0), (Size, 90.0)];
        assert_eq!(at(480.0, None), all);
        assert_eq!(
            at(469.0, None),
            [(Type, 130.0), (Name, 249.0), (Size, 90.0)]
        );
        assert_eq!(at(390.0, None), [(Name, 300.0), (Size, 90.0)]);
        // What the list is ordered by stays, and it moves sideways when that is too much.
        assert_eq!(
            at(390.0, Some(Files)),
            [(Name, 230.0), (Files, 70.0), (Size, 90.0)]
        );
        assert_eq!(at(200.0, None), [(Name, NAMES * TIGHT), (Size, 90.0)]);
    }

    #[test]
    fn the_size_of_a_drive_gives_way_to_how_full_it_is_but_not_that_of_a_folder() {
        let drives = columns(&[(Name, 320.0), (Size, 150.0), (Usage, 200.0)]);
        assert_eq!(
            fit(drives, 500.0, NAMES, |_| false),
            [(Name, 300.0), (Usage, 200.0)]
        );
        let files = columns(&[(Name, 320.0), (Modified, 90.0), (Size, 90.0), (Usage, 90.0)]);
        let left = fit(files, 400.0, NAMES, |_| false);
        assert_eq!(left, [(Name, 220.0), (Size, 90.0), (Usage, 90.0)]);
    }

    #[test]
    fn the_size_is_worth_more_than_the_date() {
        let chosen = columns(&[(Name, 320.0), (Modified, 150.0), (Size, 90.0)]);
        let at = |wide: f32| fit(chosen.clone(), wide, NAMES, |_| false);
        assert_eq!(
            at(400.0),
            [(Name, 160.0), (Modified, 150.0), (Size, 90.0)],
            "names get tighter first"
        );
        assert_eq!(at(340.0), [(Name, 250.0), (Size, 90.0)]);
    }
}
