use maia_fs::look::{GroupBy, SortKey};

use super::super::FRAME;
use super::*;

/// How far down the item `name` is drawn, if it is.
fn down(stage: &Stage, name: &str) -> Option<f32> {
    let all = stage.window.elements();
    let mut found = all.iter().filter(|el| {
        !el.exiting && el.label.as_deref() == Some(name) && matches!(el.role, "row" | "option")
    });
    found.next().map(|el| el.rect[1])
}

/// Frames until nothing moves any more, with where `name` was in each.
fn way(stage: &mut Stage, name: &str) -> Vec<f32> {
    let mut way = Vec::new();
    for _ in 0..40 {
        stage.window.frame(FRAME);
        way.extend(down(stage, name));
    }
    way
}

fn is_at(one: f32, other: f32) -> bool {
    (one - other).abs() < 0.5
}

fn is_smooth(way: &[f32], from: f32, to: f32) -> bool {
    let between = way
        .iter()
        .filter(|at| (**at - from).abs() > 1.0 && (**at - to).abs() > 1.0);
    (way.first().unwrap() - from).abs() < 60.0 && way.last() == Some(&to) && between.count() >= 3
}

#[test]
fn rows_glide_to_their_new_places() {
    let mut stage = stage_of((1000.0, 700.0), &many(10));
    let (first, last) = (
        down(&stage, "000.txt").unwrap(),
        down(&stage, "009.txt").unwrap(),
    );
    stage.app().tab_mut().sort_by(SortKey::Name, Some(true));
    let gone = way(&mut stage, "000.txt");
    assert!(is_smooth(&gone, first, last), "{first} to {last}: {gone:?}");
    // The filter brings one up, and where there are pictures it is the same.
    stage.app().tab_mut().set_filter("000");
    let come = way(&mut stage, "000.txt");
    assert!(is_smooth(&come, last, first), "{come:?}");
    stage.app().tab_mut().set_filter("");
    stage.app().set_zoom(0.3);
    stage.rest();
    let was = down(&stage, "000.txt").unwrap();
    stage.app().tab_mut().settings.group = GroupBy::Name;
    stage.app().tab_mut().refresh();
    let grouped = way(&mut stage, "000.txt");
    assert!(
        is_smooth(&grouped, was, down(&stage, "000.txt").unwrap()),
        "{grouped:?}"
    );
}

#[test]
fn nothing_glides_for_people_who_want_it_still_or_in_another_folder() {
    let mut stage = stage_of((1000.0, 700.0), &many(10));
    std::fs::create_dir_all(stage.path("in")).unwrap();
    std::fs::write(stage.path("in/009.txt"), "").unwrap();
    stage.run(Command::Refresh);
    stage.app().settings.animations = false;
    stage.app().settings_changed();
    stage.rest();
    let last = down(&stage, "009.txt").unwrap();
    stage.app().tab_mut().sort_by(SortKey::Name, Some(true));
    let still = way(&mut stage, "009.txt");
    let there = still.last().copied().unwrap();
    assert!(
        there < last && still.iter().all(|at| is_at(*at, there) || is_at(*at, last)),
        "{still:?}"
    );
    stage.app().settings.animations = true;
    stage.app().settings_changed();
    stage.rest();
    let was = down(&stage, "009.txt").unwrap();
    let id = stage.app().panels.active();
    let below = stage.path("in");
    stage.app().go(id, crate::tab::Moment::new(below));
    let entered = way(&mut stage, "009.txt");
    let there = entered.last().copied().unwrap();
    assert!(
        !is_at(there, was)
            && entered
                .iter()
                .all(|at| is_at(*at, there) || is_at(*at, was)),
        "{entered:?}"
    );
}

/// How much of the item `name` can be seen, if it is drawn.
fn seen(stage: &Stage, name: &str) -> Option<f32> {
    let all = stage.window.elements();
    let mut found = all.iter().filter(|el| {
        !el.exiting && el.label.as_deref() == Some(name) && matches!(el.role, "row" | "option")
    });
    found.next().map(|el| el.opacity)
}

#[test]
fn items_from_far_away_come_up_in_their_places() {
    let mut stage = stage_of((1000.0, 700.0), &many(300));
    for zoom in [0.0, 0.3] {
        stage.app().set_zoom(zoom);
        stage.app().tab_mut().choice = crate::tab::Choice::default();
        stage.app().tab_mut().sort_by(SortKey::Name, Some(false));
        stage.rest();
        assert_eq!(seen(&stage, "299.txt"), None);
        stage.app().tab_mut().sort_by(SortKey::Name, Some(true));
        let mut way = Vec::new();
        for _ in 0..40 {
            stage.window.frame(FRAME);
            way.extend(seen(&stage, "299.txt"));
        }
        let first = way.first().copied().unwrap();
        assert!(first < 0.2, "at {zoom}: {way:?}");
        assert!(
            way.is_sorted() && way.last() == Some(&1.0),
            "at {zoom}: {way:?}"
        );
        let between = way.iter().filter(|seen| (0.1..0.95).contains(*seen));
        assert!(between.count() >= 3, "at {zoom}: {way:?}");
    }
}

#[test]
fn a_list_stays_as_far_down_as_it_is_when_it_is_arranged_anew() {
    let mut stage = stage_of((1000.0, 700.0), &many(300));
    for still in [true, false] {
        stage.app().settings.animations = !still;
        stage.app().settings_changed();
        stage.app().tab_mut().choice = crate::tab::Choice::default();
        for desc in [true, false] {
            stage.app().tab_mut().sort_by(SortKey::Name, Some(desc));
            stage.rest();
            let top = if desc { "299.txt" } else { "000.txt" };
            assert!(down(&stage, top).is_some(), "still {still}, {top}");
        }
        for by in [GroupBy::Name, GroupBy::None] {
            stage.app().tab_mut().group_by(by);
            stage.rest();
            assert!(
                stage.window.state.tab().scroll < 1.0,
                "still {still}, {by:?}"
            );
        }
    }
}
