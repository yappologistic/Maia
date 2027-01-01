//! Looking once a day whether there is a newer Maia. GitHub is played by a program called curl.

use std::path::PathBuf;

use maia_base::can;
use maia_config::Command;
use maia_desktop::update::State;
use rune::Tx;

use super::Stage;
use crate::app::App;
use crate::start::VERSION;

/// What GitHub says of a release of `version` that has a build for every system.
fn answer(version: &str) -> String {
    let arch = std::env::consts::ARCH;
    let files = [
        format!("maia-linux-{arch}"),
        format!("maia-linux-{arch}.sha256"),
        format!("Maia-{version}-windows-{arch}-setup.exe"),
        format!("Maia-{version}-windows-{arch}-setup.exe.sha256"),
        format!("Maia-{version}-macos-universal.dmg"),
        format!("Maia-{version}-macos-universal.dmg.sha256"),
    ];
    let below = format!("https://github.com/yappologistic/Maia/releases/download/v{version}");
    let files = files
        .map(|name| format!("{{\"name\":\"{name}\",\"browser_download_url\":\"{below}/{name}\"}}"));
    format!(
        "{{\"tag_name\":\"v{version}\",\"body\":\"Mended\",\"assets\":[{}]}}",
        files.join(",")
    )
}

/// Has GitHub answer with `text`. What is returned grows by a line with every question.
fn github(stage: &Stage, text: &str) -> PathBuf {
    let at = |name: &str| stage.folder.path().join(name);
    std::fs::write(at("answer"), text).unwrap();
    let script = format!(
        "echo \"$@\" >> '{}'\ncat '{}'",
        at("asked").display(),
        at("answer").display()
    );
    stage.tool("curl", &script);
    at("asked")
}

fn questions(asked: &PathBuf) -> usize {
    std::fs::read_to_string(asked).map_or(0, |text| text.lines().count())
}

/// Starts Maia as somebody who last heard from GitHub at `looked`.
fn start(stage: &mut Stage, looked: u64) {
    // Without this it would be the first start, with the tour in front of everything.
    std::fs::write(stage.folder.path().join("data/userdata.json"), "{}").unwrap();
    stage.app().saved.seen_version = VERSION.into();
    stage.app().saved.update_looked = looked;
    stage.window.update(|app, _| app.greet());
    stage.rest();
}

/// Lets the window be open for so many seconds, and what it began meanwhile come to its end.
fn after(stage: &mut Stage, seconds: f64) {
    stage.window.frame(seconds);
    stage.soon("the answer is there", |stage| {
        stage.app().setup.update() != State::Checking
    });
    stage.rest();
}

#[test]
fn a_newer_version_is_told_of_once_a_day_and_nothing_is_fetched_by_itself() {
    let mut stage = Stage::new(&["a.txt"]);
    let asked = github(&stage, &answer("99.0.0"));
    start(&mut stage, 1);
    assert_eq!(questions(&asked), 0, "not while Maia starts");
    after(&mut stage, 11.0);
    assert!(stage.shows("Maia 99.0.0 is out"));
    assert_eq!(questions(&asked), 1, "nothing but the question");
    let known = std::fs::read_to_string(&asked).unwrap();
    assert!(known.contains("releases/latest") && !known.contains(VERSION));
    for _ in 0..3 {
        after(&mut stage, 3_601.0);
    }
    assert_eq!(questions(&asked), 1, "the day is not over");
    assert!(!stage.shows("Maia 99.0.0 is out"), "it goes by itself");

    stage.app().saved.update_looked = 1;
    after(&mut stage, 3_601.0);
    assert_eq!(questions(&asked), 2);
    assert!(stage.shows("Maia 99.0.0 is out"));
}

#[test]
fn who_has_the_latest_or_no_network_hears_nothing() {
    let mut stage = Stage::new(&["a.txt"]);
    let asked = github(&stage, &answer(VERSION));
    start(&mut stage, 1);
    after(&mut stage, 11.0);
    assert_eq!(questions(&asked), 1);
    assert_eq!(stage.app().setup.update(), State::Latest);
    assert!(stage.app().saved.update_looked > 1);
    assert_eq!(stage.app().notices.all(), []);

    stage.app().saved.update_looked = 1;
    for (at, nonsense) in ["", "<html>Sign in to this network</html>"]
        .iter()
        .enumerate()
    {
        github(&stage, nonsense);
        after(&mut stage, 3_601.0);
        assert_eq!(questions(&asked), at + 2, "it is asked again an hour later");
        assert_eq!(
            stage.app().setup.update(),
            State::Latest,
            "as it was before"
        );
        assert_eq!(stage.app().saved.update_looked, 1);
        assert_eq!(stage.app().notices.all(), []);
    }
}

/// As while the files of a release are still on their way, or for good on a rare processor.
#[test]
fn a_release_without_a_build_for_this_system_is_the_answer_of_a_day() {
    let mut stage = Stage::new(&["a.txt"]);
    let asked = github(&stage, "{\"tag_name\":\"v99.0.0\",\"assets\":[]}");
    start(&mut stage, 1);
    after(&mut stage, 11.0);
    for _ in 0..3 {
        after(&mut stage, 3_601.0);
    }
    assert_eq!(questions(&asked), 1);
    assert_eq!(stage.app().setup.update(), State::Idle);
    assert_eq!(stage.app().notices.all(), []);
}

#[test]
fn nothing_is_asked_when_it_is_turned_off_or_new_or_the_window_only_picks_a_file() {
    let mut stage = Stage::new(&["a.txt"]);
    let asked = github(&stage, &answer("99.0.0"));
    // Such a window is never greeted.
    after(&mut stage, 11.0);
    after(&mut stage, 3_601.0);

    // Somebody who had Maia before it could look is told so first, and has a day.
    start(&mut stage, 0);
    assert!(stage.shows("Maia now asks GitHub once a day"));
    assert!(stage.app().saved.update_looked > 1);
    after(&mut stage, 11.0);

    stage.app().settings.check_updates = false;
    stage.app().saved.update_looked = 1;
    after(&mut stage, 3_601.0);
    assert_eq!(questions(&asked), 0);
}

#[test]
fn on_the_first_start_nothing_is_said_or_asked() {
    let mut stage = Stage::new(&["a.txt"]);
    let asked = github(&stage, &answer("99.0.0"));
    stage.window.update(|app, _| app.greet());
    stage.rest();
    assert!(stage.shows("Welcome to Maia"));
    after(&mut stage, 11.0);
    assert_eq!(stage.app().notices.all(), []);
    assert_eq!(questions(&asked), 0);
    assert!(
        stage.app().saved.update_looked > 1,
        "a day from now it asks"
    );
}

#[test]
fn an_update_that_is_on_offer_begins_with_one_press() {
    let mut stage = Stage::new(&["a.txt"]);
    let asked = github(&stage, &answer("99.0.0"));
    start(&mut stage, 1);
    after(&mut stage, 11.0);
    let does = if stage.app().setup.replaces_itself() {
        "Update"
    } else {
        "Get It"
    };
    let button = stage.called("button", does);
    stage.click(&button);
    stage.rest();
    assert!(
        stage
            .app()
            .dialog_ref::<crate::options::Options>()
            .is_some()
    );
    if stage.app().setup.replaces_itself() {
        // The program of this window is none that could be replaced, and what the made-up GitHub
        // sends is no program.
        stage.soon("it was tried", |stage| {
            matches!(
                stage.app().setup.update(),
                State::Failed(_) | State::NoWrite(_)
            )
        });
        let tried = questions(&asked);
        // Asking anew is safe, and says that there is one.
        stage.run(Command::UpdateMaia);
        stage.soon("it is there again", |stage| {
            matches!(stage.app().setup.update(), State::Available(_))
        });
        assert_eq!(questions(&asked), tried + 1);
    }
}

/// The answer comes while nobody touches anything: the window has to be told of it by the updater.
#[test]
fn the_page_says_by_itself_how_far_an_update_is() {
    let mut stage = Stage::new(&["a.txt"]);
    // Apart from the folder on the screen, which would say itself that there is something new.
    let may = stage.folder.path().join("may-answer");
    let words = stage.folder.path().join("answer");
    std::fs::write(&words, answer("99.0.0")).unwrap();
    let (gate, text) = (may.display(), words.display());
    let script = format!("while [ ! -e '{gate}' ]; do sleep 0.05; done\ncat '{text}'");
    stage.tool("curl", &script);
    stage.run(Command::CheckUpdates);
    assert!(stage.shows("Checking"));
    // A window at rest draws only when this says so.
    let polls = |stage: &mut Stage| stage.app().poll(1.0, &mut Tx::at(1.0));
    stage.soon("the page has all the rest", |stage| {
        stage.rest();
        !polls(stage)
    });
    std::fs::write(&may, "").unwrap();
    while stage.app().setup.update() == State::Checking {
        std::thread::yield_now();
    }
    assert!(polls(&mut stage), "what it says now is another thing");
    assert!(!polls(&mut stage), "and then it is known");
}

/// The program that put an update in place takes the version before away as soon as it is answered.
/// Where no window can be opened that one has to come back.
#[test]
fn an_update_is_answered_once_the_window_was_drawn_and_not_before() {
    let mut stage = Stage::with((900.0, 600.0), &["a.txt"], |around, home| {
        let mut app = App::open(around, &[home]);
        app.greet();
        // Also where it is closed now.
        assert!(app.setup.is_to_answer && !app.setup.may_answer() && !app.setup.owes_answer());
        // From then on, one that is closed answers by itself if nothing else did.
        app.is_drawn();
        assert!(app.setup.may_answer() && app.setup.owes_answer());
        app
    });
    stage.soon("it is answered", |stage| {
        let setup = &stage.app().setup;
        !setup.is_to_answer && !setup.owes_answer()
    });
}

/// Who closes the window at once would else be told that the new version does not start.
#[test]
fn a_window_that_was_drawn_answers_as_it_is_closed_and_no_other_does() {
    Stage::with((900.0, 600.0), &["a.txt"], |around, home| {
        let mut app = App::open(around, &[home]);
        app.greet();
        app.finish();
        app.is_drawn();
        assert!(app.setup.owes_answer(), "closed without a window");
        app.finish();
        assert_eq!(app.setup.owes_answer(), !can::UPDATE_ON_LEAVING);
        app
    });
}
