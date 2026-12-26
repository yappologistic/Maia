use maia_config::Command;

use super::*;
use crate::tests::Stage;

fn wait(stage: &mut Stage) {
    for _ in 0..2_000 {
        stage.window.frame(0.02);
        if stage.app().files.tagging.is_empty() {
            return stage.rest();
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the tags are never written");
}

#[test]
fn tags_are_given_and_taken_from_the_list_and_undone() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    let (a, b) = (stage.path("a.txt"), stage.path("b.txt"));
    // Some file systems keep no tags at all, and there is nothing to see there.
    if tags::write(&a, &["Red".into()]).is_err() {
        return;
    }
    stage.run(Command::SelectAll);
    stage.window.update(|app, _| app.open_labels());
    stage.rest();
    assert!(stage.shows("On 2 items") && stage.shows("1 of 2"));
    stage.click("labels/tag/Red");
    wait(&mut stage);
    assert_eq!(
        (tags::read(&a), tags::read(&b)),
        (vec!["Red".to_owned()], vec!["Red".to_owned()])
    );

    stage.window.update(|_, tx| tx.focus(NEW, false));
    stage.rest();
    stage.write("garden");
    stage.press("enter");
    wait(&mut stage);
    assert_eq!(tags::read(&b), ["Red", "garden"]);
    assert_eq!(stage.app().saved.tags, ["garden"]);
    stage.click("labels/tag/Red");
    wait(&mut stage);
    assert_eq!(tags::read(&a), ["garden"]);
    stage.press("escape");
    stage.run(Command::Undo);
    assert_eq!(tags::read(&a), ["Red", "garden"]);
}

#[test]
fn a_tag_with_a_comma_is_two_to_other_programs_and_none_here() {
    assert!(tag_trouble("a, b").is_some());
    assert!(tag_trouble("two words").is_none());
    assert!(tag_trouble(&"a".repeat(101)).is_some());
}
