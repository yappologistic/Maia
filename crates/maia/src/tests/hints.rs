//! Click By Letters, over everything there is to press.

use maia_config::Command;

use super::Stage;

impl Stage {
    /// Presses the tag of the element whose key ends with `key`.
    fn press_tag(&mut self, key: &str, other: bool) {
        let name = self.app().input.hints.as_ref().unwrap().tag_of(key);
        let name = name.unwrap_or_else(|| panic!("{key} has no tag"));
        let last = name.chars().count() - 1;
        for (at, letter) in name.chars().enumerate() {
            let shift = other && at == last;
            self.press(&if shift {
                format!("shift {}", letter.to_uppercase())
            } else {
                letter.to_string()
            });
        }
        self.rest();
    }
}

#[test]
fn letters_press_what_they_are_on() {
    let mut stage = Stage::new(&["Work/", "a.txt", "b.txt"]);
    let rows = stage.app().tab().view.items.clone();
    let row = |at: usize| crate::list::item_key(rows[at]);
    stage.press("ctrl j");
    assert!(stage.app().input.hints.is_some());
    stage.press_tag(&row(1), false);
    assert!(stage.app().input.hints.is_none());
    assert_eq!(stage.chosen(), ["a.txt"]);
    stage.press("ctrl j");
    let boxes = stage.app().input.hints.as_ref().unwrap().all_of("box");
    assert!(boxes.is_empty(), "nobody sees them");
    stage.press("escape");
    stage.select(&["Work", "a.txt", "b.txt"]);
    stage.rest();
    stage.press("ctrl j");
    let boxes = stage.app().input.hints.as_ref().unwrap().all_of("box");
    assert_eq!(boxes.len(), 3, "each row has a box of its own");
    stage.write(&boxes[2]);
    assert_eq!(stage.chosen(), ["Work", "a.txt"]);
    // A capital last letter is the other button: the menu of the item.
    stage.press("ctrl j");
    stage.press_tag(&row(2), true);
    assert_eq!(stage.chosen(), ["b.txt"]);
    assert!(stage.app().over.popup.is_some());
    // Over a menu only its own lines have tags.
    stage.press("ctrl j");
    assert_eq!(
        stage.app().input.hints.as_ref().unwrap().tag_of(&row(1)),
        None
    );
    assert!(
        !stage.labels("menuitem").is_empty(),
        "and it is still drawn"
    );
    stage.press("escape");
    assert!(stage.app().input.hints.is_none());
    assert!(stage.app().over.popup.is_some(), "the menu is still there");
}

#[test]
fn a_tag_is_on_what_it_presses_whatever_the_size_of_the_font() {
    let mut stage = Stage::new(&["Work/", "a.txt", "b.txt"]);
    for font in [12.0, 18.0, 9.0] {
        stage.app().settings.font_size = font;
        stage.app().settings_changed();
        stage.rest();
        let row = crate::list::item_key(stage.app().tab().view.items[2]);
        stage.press("ctrl j");
        let tag = stage
            .app()
            .input
            .hints
            .as_ref()
            .unwrap()
            .tag_of(&row)
            .unwrap();
        let elements = stage.window.elements();
        let rect = |key: &str| elements.iter().find(|el| el.key.as_deref() == Some(key));
        let [_, top, _, high] = rect(&row).unwrap().rect;
        let [_, y, _, tall] = rect(&format!("hint/{tag}")).unwrap().rect;
        assert!(y + tall > top && y < top + high, "{font}: {y} for {top}");
        stage.press("escape");
    }
}

#[test]
fn a_line_of_a_menu_is_pressed_by_its_letters() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::MainMenu);
    let is_it = |el: &&rune::ElementInfo| el.label.as_deref() == Some("New Tab");
    let elements = stage.window.elements();
    let line = elements.iter().find(is_it).unwrap().key.clone().unwrap();
    stage.press("ctrl j");
    let tag = stage
        .app()
        .input
        .hints
        .as_ref()
        .unwrap()
        .tag_of(&line)
        .unwrap();
    let (x, y) = stage.at(&format!("hint/{tag}"));
    let top = stage.window.element_at(x, y).unwrap();
    assert!(top.path().contains("hints"), "{} lies over it", top.path());
    stage.press_tag(&line, false);
    assert_eq!(stage.app().panels.now().tabs().len(), 2);
}

#[test]
fn letters_that_fit_nothing_give_up() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.press("ctrl j");
    let first = stage
        .app()
        .input
        .hints
        .as_ref()
        .unwrap()
        .tag_of("i0")
        .unwrap();
    let letter = first.chars().next().unwrap().to_string();
    if first.len() > 1 {
        stage.press(&letter);
        assert!(stage.app().input.hints.is_some());
        stage.press("backspace");
    }
    stage.press("1");
    assert!(stage.app().input.hints.is_none());
    assert_eq!(stage.chosen(), [""; 0]);
}

#[test]
fn what_is_only_shown_has_no_letters() {
    let mut stage = Stage::new(&["Work/"]);
    let lettered = |stage: &mut Stage| {
        stage.press("ctrl j");
        let hints = stage.app().input.hints.take().unwrap();
        hints
            .keys()
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    stage.put("README.md", b"Only words\n");
    stage.sees("Only words");
    let around = lettered(&mut stage);
    let page = b"| Command | Does |\n| --- | --- |\n| `ls` | lists |\n\n- [ ] later\n";
    stage.put("README.md", page);
    stage.sees("later");
    assert_eq!(lettered(&mut stage), around, "a table and a box to tick");
    stage.put("table.csv", b"one,two\n1,2\n");
    stage.select(&["table.csv"]);
    stage.press("space");
    stage.sees("two");
    assert!(!lettered(&mut stage).contains(&"cells".to_owned()));
}
