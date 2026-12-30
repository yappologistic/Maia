//! A chosen file that is written anew.

use super::*;
use crate::tab::choice::{Reach, Step};

/// The list can be read without the file and with it again before anybody hears that it was written:
/// no other list comes then that could choose it.
#[test]
fn a_file_that_is_back_before_it_is_said_to_be_written_is_chosen() {
    let bench = Bench::new(&["a", "b"]);
    let (a, aside) = (bench.path("a"), bench.path(".aside"));
    // What the next command is about then, and how many are chosen.
    for (does, left, count) in [
        ("nothing", vec!["a"], 1),
        ("lets go of it", vec![], 0),
        ("chooses another", vec!["b"], 1),
        ("hides it", vec![], 0),
        ("only goes to another", vec!["b"], 0),
    ] {
        let mut tab = bench.tab();
        tab.choose_path(&a);
        let since = tab.acts();
        fs::rename(&a, &aside).unwrap();
        tab.read(&bench.rules, &bench.shop);
        bench.settle(&mut tab);
        fs::rename(&aside, &a).unwrap();
        tab.read(&bench.rules, &bench.shop);
        bench.settle(&mut tab);
        assert_eq!(chosen(&tab), Vec::<String>::new());
        match does {
            "lets go of it" => tab.choice.clear(),
            "chooses another" => tab.choose_path(&bench.path("b")),
            "only goes to another" => {
                let view = Arc::clone(&tab.view);
                assert!(tab.choice.go(&view, Step::Last, Reach::Keep));
            }
            "hides it" => {
                tab.set_filter("b");
                bench.settle(&mut tab);
                assert_eq!(listed(&tab), ["b"]);
            }
            _ => {}
        }
        tab.stays_chosen(&a, since);
        assert_eq!(chosen(&tab), left, "{does}");
        // What is hidden is not a target, but would be one again without the filter.
        assert_eq!(tab.choice.marks.len(), count, "{does}");
    }
}

/// It is still the one that is chosen, wherever the keyboard goes.
#[test]
fn a_file_stays_chosen_when_only_the_keyboard_goes_on_before_it_is_written() {
    let bench = Bench::new(&["a", "b"]);
    let (a, aside) = (bench.path("a"), bench.path(".aside"));
    let mut tab = bench.tab();
    tab.choose_path(&a);
    let since = tab.acts();
    let view = Arc::clone(&tab.view);
    assert!(tab.choice.go(&view, Step::Last, Reach::Keep));
    assert_eq!(chosen(&tab), ["a"]);
    fs::rename(&a, &aside).unwrap();
    tab.read(&bench.rules, &bench.shop);
    bench.settle(&mut tab);
    tab.stays_chosen(&a, since);
    fs::rename(&aside, &a).unwrap();
    tab.read(&bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert_eq!(chosen(&tab), ["a"]);
}

/// The same in a folder that is open in a tree, which is read by itself.
#[test]
fn a_file_in_an_open_folder_that_is_back_is_chosen() {
    let bench = Bench::new(&["a/x", "a/y", "b"]);
    let (x, aside) = (bench.path("a/x"), bench.path(".aside"));
    let mut tab = bench.tab();
    tab.settings.zoom = 0.1;
    tab.unfold(&bench.path("a"), true);
    bench.settle(&mut tab);
    tab.choose_path(&x);
    let since = tab.acts();
    fs::rename(&x, &aside).unwrap();
    tab.changed(&bench.path("a"), &bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["a", "y", "b"]);
    tab.stays_chosen(&x, since);
    fs::rename(&aside, &x).unwrap();
    tab.changed(&bench.path("a"), &bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["a", "x", "y", "b"]);
    assert_eq!(chosen(&tab), ["x"]);
}
