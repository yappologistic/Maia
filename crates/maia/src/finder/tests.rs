use super::*;
use crate::tests::Stage;

/// Rows by their names. Those that begin with a sign are headings.
struct Names(Vec<&'static str>);

impl Finds for Names {
    const KEY: &'static str = "names";

    fn label(&self) -> String {
        "Names".into()
    }

    fn count(&self) -> usize {
        self.0.len()
    }

    fn is_row(&self, at: usize) -> bool {
        !self.0[at].starts_with('#')
    }

    fn id(&self, at: usize) -> String {
        self.0[at].into()
    }

    fn row(&self, _: &App, at: usize, _: Shown<'_>) -> Row {
        Row::new(self.0[at], Vec::new())
    }

    fn typed(&mut self, _: &mut App, _: &str) {}

    fn choose(&mut self, _: &mut App, _: usize, _: How, _: &mut Tx) -> News {
        News::None
    }

    fn nothing(&self, app: &App) -> El {
        nothing(app, "None")
    }
}

#[test]
fn a_row_that_was_gone_to_stays_marked_while_others_come() {
    let mut stage = Stage::new(&[]);
    let app = stage.app();
    let mut finder = Finder::with(Names(vec!["#late", "b", "d"]), "", app);
    let marked = |finder: &Finder<Names>| finder.marked().map(|at| finder.kind.id(at));
    let mut comes = |finder: &mut Finder<Names>, rows: &[&'static str]| {
        finder.work(app, |names, _| {
            names.0 = rows.to_vec();
            News::Some
        });
        marked(finder)
    };
    // Nobody chose the first, so it is whichever is first.
    assert_eq!(marked(&finder).as_deref(), Some("b"));
    let now = comes(&mut finder, &["#early", "a", "#late", "b", "d"]);
    assert_eq!(now.as_deref(), Some("a"));
    finder.step(true, 1);
    let now = comes(&mut finder, &["#early", "a", "a2", "#late", "b", "c", "d"]);
    assert_eq!(now.as_deref(), Some("b"));
    let now = comes(&mut finder, &["#early", "a"]);
    assert_eq!(now.as_deref(), Some("a"), "it is gone");
}
