use std::time::{Duration, UNIX_EPOCH};

use maia_fs::look::SortKey;

use super::*;

const DAY: u64 = 86_400;

/// Files two weeks apart from the end of March 2026 back, in the order of their date.
fn years(count: usize) -> Stage {
    let names = many(count);
    let mut stage = stage_of((1000.0, 700.0), &names);
    let last = UNIX_EPOCH + Duration::from_secs(1_774_900_000);
    for (at, name) in names.iter().enumerate() {
        let file = std::fs::File::options().append(true).open(stage.path(name));
        let at = last - Duration::from_secs(at as u64 * 14 * DAY);
        file.unwrap().set_modified(at).unwrap();
    }
    stage.app().tab_mut().sort_by(SortKey::Modified, Some(true));
    stage.run(Command::Refresh);
    stage
}

/// The years that are named, from the top, with how far down they are.
fn named(stage: &Stage) -> Vec<(String, f32)> {
    let all = stage.window.elements();
    let mut years: Vec<(String, f32)> = Vec::new();
    for el in all
        .iter()
        .filter(|el| !el.exiting && el.path.contains("/ribbon/"))
    {
        let words = el.text.as_deref().unwrap_or_default();
        if words.len() == 4 {
            years.push((words.to_owned(), el.rect[1]));
        }
    }
    years
}

#[test]
fn the_years_stand_beside_the_bar_while_the_pointer_is_there() {
    let mut stage = years(150);
    stage.hover("rows", 0.1);
    assert_eq!(named(&stage), []);
    stage.window.pointer_move(986.0, 300.0);
    stage.rest();
    let there = named(&stage);
    let words: Vec<&str> = there.iter().map(|(year, _)| year.as_str()).collect();
    assert_eq!(
        words,
        ["2026", "2025", "2024", "2023", "2022", "2021", "2020"]
    );
    assert!(there.windows(2).all(|two| two[1].1 - two[0].1 >= 18.0));
    // The bar is dragged through them, and says the month.
    let bar = (986.0, 130.0);
    stage.window.pointer_move(bar.0, bar.1);
    stage.window.pointer_down(bar.0, bar.1);
    stage.window.frame(super::super::FRAME);
    stage.window.pointer_move(bar.0 - 200.0, 400.0);
    stage.window.frame(super::super::FRAME);
    stage.window.pointer_move(bar.0 - 200.0, 402.0);
    stage.rest();
    assert!(!named(&stage).is_empty(), "it stays while the bar is held");
    let middle = stage.app().tab().scroll;
    assert!(middle > 200.0);
    let months = maia_fs::group::MONTHS;
    let all = stage.window.elements();
    let said = all.iter().filter_map(|el| el.text.as_deref());
    let is_month = |words: &&str| {
        words.split_once(' ').is_some_and(|(month, year)| {
            months.contains(&month) && year.starts_with("202") && year.len() == 4
        })
    };
    let said: Vec<&str> = said.filter(is_month).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    stage.window.pointer_move(100.0, 402.0);
    stage.rest();
    assert!(!named(&stage).is_empty(), "over something else too");
    stage.window.pointer_up(100.0, 402.0);
    stage.rest();
    assert_eq!(named(&stage), [], "let go");
}

#[test]
fn only_long_lists_in_the_order_of_a_date_have_years() {
    let mut stage = years(150);
    let point = |stage: &mut Stage| {
        stage.window.pointer_move(500.0, 300.0);
        stage.window.pointer_move(986.0, 301.0);
        stage.rest();
        !named(stage).is_empty()
    };
    assert!(point(&mut stage));
    stage.app().tab_mut().sort_by(SortKey::Name, None);
    stage.rest();
    assert!(!point(&mut stage), "by name");
    let mut short = years(30);
    assert!(!point(&mut short), "a screen and a half");
}
