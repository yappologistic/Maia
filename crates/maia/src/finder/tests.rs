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

/// Rows that answer what is typed only when the test says so.
struct Held {
    rows: Vec<&'static str>,
    waits: bool,
    chosen: Vec<(&'static str, How)>,
}

impl Finds for Held {
    const KEY: &'static str = "held";

    fn label(&self) -> String {
        "Held".into()
    }

    fn count(&self) -> usize {
        self.rows.len()
    }

    fn id(&self, at: usize) -> String {
        self.rows[at].into()
    }

    fn row(&self, _: &App, at: usize, _: Shown<'_>) -> Row {
        Row::new(self.rows[at], Vec::new())
    }

    fn typed(&mut self, _: &mut App, _: &str) {
        self.waits = true;
    }

    fn choose(&mut self, _: &mut App, at: usize, how: How, _: &mut Tx) -> News {
        self.chosen.push((self.rows[at], how));
        News::Some
    }

    fn waits(&self) -> bool {
        self.waits
    }

    fn nothing(&self, app: &App) -> El {
        nothing(app, "None")
    }
}

#[test]
fn return_waits_for_the_answer_to_what_is_typed() {
    // What is done while the answer is on its way, and what is chosen when it comes.
    type Case = (&'static str, fn(&mut Stage), Option<How>);
    let cases: [Case; 6] = [
        ("return", |stage| stage.strike("enter"), Some(How::Here)),
        (
            "with ctrl",
            |stage| stage.strike("ctrl enter"),
            Some(How::Aside),
        ),
        (
            "another letter",
            |stage| {
                stage.strike("enter");
                stage.strike("m");
            },
            None,
        ),
        (
            "another key",
            |stage| {
                stage.strike("enter");
                stage.strike("down");
            },
            None,
        ),
        (
            "a click",
            |stage| {
                stage.strike("enter");
                let at = stage.at(&Finder::<Held>::field());
                stage.window.pointer_down(at.0, at.1);
                stage.window.pointer_up(at.0, at.1);
            },
            None,
        ),
        ("nothing", |_| {}, None),
    ];
    for (what, meanwhile, chosen) in cases {
        let mut stage = Stage::new(&[]);
        let held = Held {
            rows: vec!["of the words before"],
            waits: false,
            chosen: Vec::new(),
        };
        let mut finder = Finder::new(held, stage.app());
        finder.kind.waits = false;
        stage.app().show(finder);
        stage.rest();
        // None of it comes to rest before the answer is there.
        stage.strike("l");
        stage.strike("a");
        meanwhile(&mut stage);
        stage.window.frame(0.02);
        let kind = |stage: &mut Stage, answers: bool| {
            let finder = stage.app().dialog_as::<Finder<Held>>().unwrap();
            if answers {
                finder.kind.rows = vec!["lamp", "lantern"];
                finder.kind.waits = false;
            }
            finder.kind.chosen.clone()
        };
        assert_eq!(kind(&mut stage, false), [], "{what}: too early");
        kind(&mut stage, true);
        stage.window.frame(0.1);
        stage.rest();
        let wanted: Vec<_> = chosen.map(|how| ("lamp", how)).into_iter().collect();
        assert_eq!(kind(&mut stage, false), wanted, "{what}");
    }
}
