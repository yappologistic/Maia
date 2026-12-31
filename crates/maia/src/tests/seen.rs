//! What must hold for whatever is drawn, held against every scene there is, in both looks.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use maia_config::settings::IgnoredFiles;
use maia_desktop::appearance::Scheme;
use maia_theme::{Colors, contrast, seen};
use rune::{Color, ElementInfo};

use super::*;
use crate::scenes::{self, manner::put_on};

/// What text has to have against what is behind it, as WCAG AA asks for it.
const READABLE: f32 = 4.5;

const FILES: &[&str] = &[
    "Documents/a.txt",
    "Documents/b.md",
    "Pictures/one.png",
    "Projects/lamp/main.rs",
    "Music/",
];

/// How a scene is drawn, and how large.
type Way = (Manner, (f32, f32));

#[derive(Clone, Copy, Debug)]
enum Manner {
    /// Maia's own look, dark or not.
    Own(bool),
    /// That of Windows, dark or not.
    Windows(bool),
    /// The strongest contrast, where what is chosen has a ground as loud as the letters, and the
    /// smallest size.
    Strong(&'static str),
}

use Manner::{Own, Strong, Windows};

const ROOMY: (f32, f32) = (1180.0, 760.0);
const NARROW: (f32, f32) = (700.0, 500.0);

/// Each look once light and once dark, and once with little room. Half of the scenes go through
/// the first of them and half through the others.
const WAYS: [[Way; 3]; 2] = [
    [
        (Own(false), ROOMY),
        (Windows(true), NARROW),
        (Strong("HighContrastDark"), ROOMY),
    ],
    [
        (Own(true), NARROW),
        (Windows(false), ROOMY),
        (Strong("HighContrastDark"), ROOMY),
    ],
];

/// The window of a scene.
fn drawn(name: &str, scene: fn(&mut App), (manner, size): Way) -> Stage {
    let mut stage = if name.starts_with("git-") {
        Stage::prepared(size, FILES, git::with_git)
    } else {
        Stage::sized(size, FILES)
    };
    crate::manner::play(None);
    match manner {
        Own(dark) => {
            stage.app().desktop_is(dark);
        }
        Windows(dark) => {
            let scheme = if dark { Scheme::Dark } else { Scheme::Light };
            put_on(stage.app(), scheme, [0.0, 0.47, 0.83]);
        }
        Strong(theme) => {
            let app = stage.app();
            theme.clone_into(&mut app.settings.theme);
            app.settings.follow_system_theme = false;
            // Drawn as small as it can be, which has nothing to do with the contrast.
            app.settings.font_size = crate::size::ENDS[0];
            app.look = Rc::new(crate::dress::dress(&app.settings, true));
        }
    }
    // What is paler because a person wants it to be.
    let settings = &mut stage.app().settings;
    settings.inactive_opacity = 1.0;
    settings.git_ignored = IgnoredFiles::Show;
    stage.window.update(|app, _| scene(app));
    stage.rest();
    stage
}

/// A fault: where, and what.
type Fault = (String, String);

/// Something that has to hold: gives back what is wrong with the window of the scene called so.
type Rule = fn(&str, &mut Stage) -> Vec<Fault>;

/// What must hold for every scene. The last one closes what is open.
const RULES: [Rule; 3] = [hard_to_read, cut_off, not_left];

/// They are drawn once for all rules: that is what takes the time.
#[test]
fn every_scene_can_be_read_has_whole_buttons_and_can_be_left() {
    let (next, wrong) = (AtomicUsize::new(0), Mutex::new(BTreeMap::new()));
    let work = || {
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some((name, scene)) = scenes::ALL.get(at) else {
                return;
            };
            for way in WAYS[at % 2] {
                let mut stage = drawn(name, *scene, way);
                for (at, what) in RULES.iter().flat_map(|rule| rule(name, &mut stage)) {
                    let told = format!("{name} {way:?}: {what}");
                    let mut wrong = wrong.lock().unwrap();
                    wrong.entry(at).or_insert_with(Vec::new).push(told);
                }
            }
        }
    };
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(work);
        }
    });
    // The same fault in many scenes is told once.
    let wrong = wrong.into_inner().unwrap();
    let lines = wrong.iter().map(|(at, told)| {
        let first = told.first().map(String::as_str).unwrap_or_default();
        format!("{at}: {first} ({} times)\n", told.len())
    });
    let lines: String = lines.collect();
    assert!(lines.is_empty(), "{lines}");
}

/// What `el` is in, from the nearest on.
fn around<'a>(
    all: &'a [ElementInfo],
    el: &'a ElementInfo,
) -> impl Iterator<Item = &'a ElementInfo> {
    std::iter::successors(Some(el), |el| all.get(el.parent?)).skip(1)
}

/// What is behind the words of `el`.
fn ground(all: &[ElementInfo], el: &ElementInfo, colors: &Colors) -> Color {
    let mut fills: Vec<Color> = Vec::new();
    for el in std::iter::once(el).chain(around(all, el)) {
        fills.extend(el.effective_fill);
        if fills.last().is_some_and(|fill| fill.a >= 1.0) {
            break;
        }
    }
    let over = |under, fill: &Color| seen(*fill, under);
    fills.iter().rev().fold(colors.desk, over)
}

/// Where an element is, without what tells it from others like it.
fn place(el: &ElementInfo) -> String {
    let parts = el.path.split('/').rev().take(6);
    let parts = parts.map(|part| part.replace(|letter: char| letter.is_ascii_digit(), "0"));
    let parts: Vec<String> = parts.collect();
    parts.into_iter().rev().collect::<Vec<_>>().join("/")
}

/// Whether the words of `el` may be paler than others: what is off, and what is only there to be
/// found.
fn may_be_pale(el: &ElementInfo, colors: &Colors) -> bool {
    let words = el.text.as_deref().unwrap_or_default();
    let is_in = |part: &str| el.path.contains(part);
    let is_faint = el.text_color == Some(colors.faint);
    let is_number = words
        .chars()
        .all(|one| one.is_ascii_hexdigit() || one == '\n');
    // The numbers of lines and bytes, at the edge of what is read.
    let is_edge =
        is_number && is_faint && (is_in("show%2F") || is_in("git%2F") || is_in("code%2F"));
    // The lines around one that was found.
    let is_around = is_in("code%2Flist") && el.opacity < 1.0;
    // Commands that can do nothing now and categories without any, places that are gone.
    let is_off = is_faint && !is_number && (is_in("palette%2F") || is_in("marks%2Frow"));
    // The kind of a file on its picture, which stands behind its name too.
    let is_on_paper = words.len() <= 4 && is_in("/i") && words == words.to_uppercase();
    // A program in the terminal chooses its own colours.
    is_edge || is_around || is_off || is_on_paper || is_in("terminal%2F")
}

/// Words that have too little contrast to what is behind them.
fn hard_to_read(_: &str, stage: &mut Stage) -> Vec<Fault> {
    let colors = stage.app().look.colors;
    let all = stage.window.elements();
    let words = all.iter().filter(|el| {
        let has_words = el.text.as_ref().is_some_and(|text| !text.trim().is_empty());
        let is_off = el.disabled || around(&all, el).any(|el| el.disabled);
        let is_seen = !el.exiting && el.visible[2] > 1.0 && el.opacity > 0.0;
        has_words && is_seen && !is_off && !may_be_pale(el, &colors)
    });
    let hard = words.filter_map(|el| {
        let behind = ground(&all, el, &colors);
        let ink = el.text_color?;
        let ink = seen(ink.alpha(ink.a * el.opacity * el.layer_opacity), behind);
        let got = contrast(ink, behind);
        let text = el.text.as_deref().unwrap_or_default();
        (got < READABLE).then(|| (place(el), format!("{got:.2} {text:?}")))
    });
    hard.collect()
}

/// Buttons and fields of which a part is outside of what they are in, where nothing scrolls.
fn cut_off(_: &str, stage: &mut Stage) -> Vec<Fault> {
    let all = stage.window.elements();
    let pressed = all.iter().filter(|el| {
        let is_pressed = matches!(
            el.role,
            "button" | "textbox" | "switch" | "checkbox" | "radio"
        );
        let scrolls = |el: &ElementInfo| el.scroll_axes != [false; 2] || el.virtual_extent;
        // The titles of a list that is wider than its panel move with it.
        let is_pressed = is_pressed && !el.path.contains("/titles/");
        is_pressed && !el.exiting && el.opacity > 0.0 && !around(&all, el).any(scrolls)
    });
    let cut = pressed.filter(|el| (0..4).any(|at| (el.rect[at] - el.visible[at]).abs() > 1.0));
    let cut = cut.map(|el| {
        let name = el.accessible_name.as_deref().unwrap_or_default();
        let what = format!("{name:?} at {:?} is seen at {:?}", el.rect, el.visible);
        (place(el), what)
    });
    cut.collect()
}

/// A dialog in which no part has the keyboard, or that Escape does not lead out of.
fn not_left(name: &str, stage: &mut Stage) -> Vec<Fault> {
    if stage.app().over.dialog.is_none() {
        return Vec::new();
    }
    let mut wrong = Vec::new();
    if !stage.window.elements().iter().any(|el| el.focused) {
        wrong.push((name.to_owned(), "nothing has the keyboard".to_owned()));
    }
    // One step at a time: what was typed, a page of it, then the whole.
    for _ in 0..8 {
        stage.press("escape");
        if stage.app().over.dialog.is_none() {
            return wrong;
        }
    }
    wrong.push((name.to_owned(), "Escape does not close it".to_owned()));
    wrong
}
