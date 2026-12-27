//! Many things done faster than the window draws them, in an order nobody would think of.
//!
//! Only what looks at files is in here. Nothing is opened, changed or deleted, nothing is clicked,
//! and every folder is one below the home folder of the test. A panic ends the window with
//! everything that runs in it, so none may come of an order of things.

use maia_config::Command::{self, *};

use super::*;
use crate::panel::Panel;
use crate::tab::Moment;

const LOOKS: &[Command] = &[
    NewTab,
    NewTab,
    NewTab,
    NewTab,
    NewTab,
    CloseTab,
    CloseTab,
    ReopenTab,
    DuplicateTab,
    NextTab,
    PrevTab,
    PinTab,
    MoveTabLeft,
    MoveTabRight,
    CloseOtherTabs,
    SplitRight,
    SplitBottom,
    ClosePanel,
    FocusNextPanel,
    FocusPrevPanel,
    AddressBar,
    AddressBar,
    GoTo,
    TabSearch,
    FocusFilter,
    CustomActions,
    SavedView,
    TypesFilter,
    ViewDetails,
    ViewTree,
    ViewList,
    ViewMedium,
    ViewLarge,
    ViewXL,
    ViewColumns,
    ViewStack,
    GroupNone,
    GroupName,
    GroupType,
    GroupDate,
    GroupSize,
    GroupCollapseAll,
    GroupExpandAll,
    SortNameDesc,
    SortNameAsc,
    SortSizeDesc,
    ToggleSidebar,
    ToggleInspector,
    ToggleHidden,
    ZoomIn,
    ZoomOut,
    ToggleFoldersFirst,
    ToggleExtensions,
    ToggleFlatten,
    ComparePanels,
];
const KEYS: &[&str] = &[
    "escape",
    "escape",
    "down",
    "down",
    "up",
    "home",
    "end",
    "pageup",
    "pagedown",
    "shift down",
];
const WORDS: &[&str] = &[
    "a",
    "file",
    "e\u{301}",
    "\u{1f468}\u{200d}\u{1f469}",
    "\u{202e}",
    "zz",
];
const FOLDERS: &[&str] = &["docs", "docs/in", "many", "odd", "empty", ""];
const SIZES: &[(f32, f32)] = &[
    (900.0, 600.0),
    (1280.0, 800.0),
    (420.0, 300.0),
    (60.0, 700.0),
    (1.0, 1.0),
];

/// Numbers that look like chance and are the same each time.
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % end
    }

    fn of<T: core::marker::Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

fn storm(seed: u64, steps: usize) {
    let many = (0..40).map(|n| format!("many/{n} file.txt"));
    let odd = [
        "docs/a.txt",
        "docs/in/b.md",
        "one.rs",
        "empty/",
        "odd/e\u{301}\u{1f468}\u{200d}\u{1f469}.txt",
        "odd/a\nb.txt",
        "odd/a\u{2028}b.txt",
        "odd/\u{202e}txt.exe",
    ];
    let files: Vec<String> = many
        .chain(odd.map(str::to_owned))
        .chain([format!("odd/{}", "w".repeat(250))])
        .collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let mut stage = Stage::sized((900.0, 600.0), &files);
    let home = stage.path("");
    let mut chance = Chance(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    for step in 0..steps {
        match chance.below(20) {
            0..=9 => {
                let command = chance.of(LOOKS);
                stage.window.update(|app, tx| app.run(command, tx));
            }
            10..=12 => {
                let to = Moment::new(home.join(chance.of(FOLDERS)));
                stage.window.update(|app, _| {
                    let id = app.panels.active();
                    app.go(id, to);
                });
            }
            13..=15 => stage.strike(chance.of(KEYS)),
            16 | 17 => stage.write(chance.of(WORDS)),
            18 => {
                let by = chance.of(&[-1200.0, -300.0, 300.0, 1200.0]);
                stage.window.wheel(400.0, 300.0, by);
            }
            _ => stage.window.set_viewport(chance.of(SIZES), 1.0),
        }
        for _ in 0..chance.below(5) {
            stage.window.update(|app, _| _ = app.settle());
            let long = chance.of(&[1.0, 1.0, 2.0, 12.0]);
            stage.window.frame(FRAME * long);
        }
        let mut tabs = stage.app().panels.iter().flat_map(Panel::tabs);
        let is_inside = tabs.all(|tab| tab.path.starts_with(&home));
        assert!(is_inside, "{seed}: step {step} leads out of the test");
    }
}

#[test]
fn no_order_of_things_ends_the_window() {
    for seed in 0..4 {
        storm(seed, 200);
    }
}
