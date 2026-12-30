//! A chosen file that is written anew.

use super::*;

/// The list can be read without the file and with it again before anybody hears that it was written:
/// no other list comes then that could choose it.
#[test]
fn a_file_that_is_back_before_it_is_said_to_be_written_is_chosen() {
    let bench = Bench::new(&["a", "b"]);
    let (a, aside) = (bench.path("a"), bench.path(".aside"));
    for (does, left) in [
        ("nothing", vec!["a"]),
        ("lets go of it", vec![]),
        ("chooses another", vec!["b"]),
        ("hides it", vec![]),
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
        assert_eq!(tab.choice.marks.len(), left.len(), "{does}");
    }
}
