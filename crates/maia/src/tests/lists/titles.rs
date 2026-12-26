use maia_fs::look::{Column, SortKey};

use super::*;

fn width(stage: &Stage, column: Column) -> f32 {
    let columns = &stage.window.state.tab().settings.columns;
    columns
        .iter()
        .find(|(known, _)| *known == column)
        .unwrap()
        .1
}

#[test]
fn a_double_press_on_the_edge_of_a_column_gives_it_its_first_width() {
    let mut stage = stage_of((1200.0, 700.0), &many(3));
    let edge = stage.at("grip/Size");
    stage.carry(edge, (edge.0 - 70.0, edge.1));
    assert_eq!(width(&stage, Column::Size), 160.0);
    let edge = stage.at("grip/Size");
    stage.double_click(edge);
    assert_eq!(width(&stage, Column::Size), Column::Size.starting_width());
}

#[test]
fn the_funnel_filters_and_the_rest_of_the_title_orders() {
    let mut stage = stage_of((1200.0, 700.0), &many(3));
    let title = stage.window.elements();
    let title = title
        .iter()
        .find(|el| el.key.as_deref() == Some("title/Type"));
    let [x, y, _, h] = title.unwrap().rect;
    let press = |stage: &mut Stage, at: (f32, f32)| {
        stage.window.pointer_move(at.0, at.1);
        stage.window.pointer_down(at.0, at.1);
        stage.window.pointer_up(at.0, at.1);
        stage.rest();
    };
    press(&mut stage, (x + 16.0, y + h * 0.5));
    assert_eq!(stage.app().tab().settings.sort, SortKey::Type);
    assert!(stage.app().over.dialog.is_none());
    let desc = stage.app().tab().settings.desc;
    let funnel = stage.at("funnel");
    press(&mut stage, funnel);
    assert!(stage.app().over.dialog.is_some());
    assert_eq!(
        stage.app().tab().settings.desc,
        desc,
        "the order is as it was"
    );
}

#[test]
fn the_titles_stay_when_nothing_matches_and_the_way_back_is_there() {
    let mut stage = stage_of((1200.0, 700.0), &many(3));
    let before = stage.at("title/Name");
    stage.app().tab_mut().set_filter("no such name");
    stage.rest();
    assert!(stage.shows("Nothing matches “no such name”"));
    assert_eq!(stage.at("title/Name"), before);
    stage.click("clear the filter");
    assert_eq!(stage.app().tab().filter.text, "");
    assert!(!stage.shows("clear the filter"));
}

#[test]
fn an_empty_folder_says_what_can_be_done_in_it() {
    let mut stage = Stage::sized((1200.0, 700.0), &["empty/.hidden"]);
    let empty = stage.item("empty");
    stage.click(&empty);
    stage.press("enter");
    assert!(stage.shows("1 hidden item"));
    stage.click("show");
    assert!(stage.shows(".hidden"));
}

#[test]
fn columns_do_not_jump_while_a_filter_hides_the_folders() {
    let mut stage = Stage::sized((1200.0, 700.0), &["a.txt", "folder/b.txt"]);
    let before = stage.at("title/Type");
    for filter in ["a.t", "folder", "none", ""] {
        stage.app().tab_mut().set_filter(filter);
        stage.rest();
        assert_eq!(stage.at("title/Type"), before, "{filter}");
    }
}
