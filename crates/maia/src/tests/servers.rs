//! Servers and phones, by a `gio` that has one of each.

use std::fs;
use std::thread::sleep;
use std::time::{Duration, Instant};

use maia_base::can;
use maia_config::Command;
use maia_desktop::network::Login;

use super::Stage;
use crate::places::drives::Way;
use crate::scenes::made_up;

const NAS: &str = "smb://nas/media";
const STUDIO: &str = "sftp://studio/";

fn stage() -> Stage {
    let mut stage = Stage::prepared((1100.0, 700.0), &["note.txt"], |folder| {
        made_up::shares(&folder.join("tools")).unwrap();
        for (name, file) in [
            ("nas", "film.mkv"),
            ("Pixel", "DCIM"),
            ("studio", "take.wav"),
        ] {
            let folder = folder.join("shares").join(name);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(file), "x").unwrap();
        }
    });
    stage.comes_to("the phone", |stage| stage.shows("Pixel 7"));
    stage
}

impl Stage {
    fn types(&mut self, field: &str, words: &str) {
        self.click(field);
        self.press("ctrl a");
        self.write(words);
    }

    fn fails(&mut self) -> Option<String> {
        let alert = self.window.elements().into_iter();
        alert
            .filter(|el| el.role == "alert" && !el.exiting)
            .find_map(|el| el.text)
    }
}

/// A press beside a menu closes it. One beside a form that is filled in would throw away what was
/// typed, so it does nothing there, and the button at the corner and Escape still close it.
#[test]
fn a_press_beside_a_form_leaves_what_was_typed() {
    if !can::NETWORK_PLACES {
        return;
    }
    let mut stage = stage();
    stage.run(Command::ConnectServer);
    stage.types("connect/address", NAS);
    stage.double_click((4.0, 4.0));
    assert!(stage.app().over.dialog.is_some() && stage.shows(NAS));
    stage.press("escape");
    assert!(stage.app().over.dialog.is_none());
}

#[test]
fn a_server_is_asked_for_and_opened() {
    if !can::NETWORK_PLACES {
        return;
    }
    let mut stage = stage();
    stage.run(Command::ConnectServer);
    stage.types("connect/address", "nas");
    stage.press("enter");
    assert!(stage.shows("An address looks like smb://server/share"));
    stage.run(Command::ConnectServer);
    stage.types("connect/address", NAS);
    stage.types("connect/user", "anna");
    stage.types("connect/password", "wrong");
    stage.press("enter");
    stage.comes_to("it is refused", |stage| {
        stage.shows("Wrong user name or password")
    });
    assert_eq!(stage.app().saved.servers, Vec::<String>::new());
    stage.types("connect/password", "open sesame");
    stage.press("enter");
    stage.comes_to("it is open", |stage| stage.names() == ["film.mkv"]);
    assert!(stage.app().over.dialog.is_none());
    assert!(stage.says("Connected to"));
    assert_eq!(stage.app().saved.servers, [NAS]);
    stage.comes_to("its tab has its name", |stage| {
        let app = &stage.window.state;
        app.title_of(app.tab()) == "media on nas"
    });
    let saved = format!("{:?}", stage.app().saved);
    assert!(!saved.contains("sesame"), "no password is kept");
    // It is offered the next time.
    stage.run(Command::ConnectServer);
    assert!(stage.shows("Recent servers"));
    stage.click("connect/recent/smb://nas/media");
    let all = stage.window.elements();
    let said = all.iter().filter(|el| el.text.as_deref() == Some(NAS));
    assert_eq!(said.count(), 2, "in the list and in the field");
}

#[test]
fn a_guest_needs_no_name() {
    if !can::NETWORK_PLACES {
        return;
    }
    let mut stage = stage();
    stage.run(Command::ConnectServer);
    stage.types("connect/address", NAS);
    stage.click("connect/guest");
    assert!(stage.window.find("connect/user").is_none());
    stage.click("connect/yes");
    stage.comes_to("it is open", |stage| stage.names() == ["film.mkv"]);
}

#[test]
fn a_server_never_seen_before_is_for_the_person_to_judge() {
    if !can::NETWORK_PLACES {
        return;
    }
    for (answer, opens) in [("Log In Anyway", true), ("Cancel Login", false)] {
        let mut stage = stage();
        // From the Go to window, without the dialog.
        stage
            .app()
            .connect(STUDIO.into(), Login::default(), Way::Here);
        stage.comes_to("it asks", |stage| stage.shows(answer));
        stage.press_words(answer);
        if opens {
            stage.comes_to("it is open", |stage| stage.names() == ["take.wav"]);
        } else {
            stage.comes_to("it gives up", |stage| {
                !stage.app().is_joining(STUDIO) && stage.fails().is_none()
            });
            assert_eq!(stage.names(), ["note.txt"]);
        }
    }
}

/// Scenes connect and are looked at once the window rests, on slow machines too.
#[test]
fn a_window_that_waits_for_a_server_is_not_at_rest() {
    if !can::NETWORK_PLACES {
        return;
    }
    let mut stage = Stage::prepared((1100.0, 700.0), &["note.txt"], |folder| {
        let tools = folder.join("tools");
        made_up::shares(&tools).unwrap();
        let gio = fs::read_to_string(tools.join("gio")).unwrap();
        let slow = gio.replacen(
            "case \"$1 $2\" in",
            "case \"$2\" in smb*) sleep 0.5 ;; esac\ncase \"$1 $2\" in",
            1,
        );
        assert_ne!(gio, slow);
        fs::write(tools.join("gio"), slow).unwrap();
    });
    stage.app().connect(NAS.into(), Login::default(), Way::Here);
    stage.rest();
    assert!(stage.app().over.dialog.is_some());
}

#[test]
fn closing_the_question_gives_up() {
    if !can::NETWORK_PLACES {
        return;
    }
    let mut stage = stage();
    stage
        .app()
        .connect(STUDIO.into(), Login::default(), Way::Here);
    stage.comes_to("it asks", |stage| stage.shows("Log In Anyway"));
    stage.press("escape");
    stage.comes_to("nobody waits", |stage| !stage.app().is_joining(STUDIO));
    assert_eq!(stage.names(), ["note.txt"]);
    assert!(stage.app().over.dialog.is_none());
}

#[test]
fn a_phone_opens_by_its_row_and_closes_by_its_button() {
    if !can::NETWORK_PLACES {
        return;
    }
    let mut stage = stage();
    stage.press_words("Pixel 7");
    stage.comes_to("it is open", |stage| stage.names() == ["DCIM"]);
    stage.comes_to("its button", |stage| {
        let labels = stage.labels("button");
        labels.iter().any(|label| label == "Disconnect Pixel 7")
    });
    stage.press_words("Disconnect Pixel 7");
    stage.comes_to("it is closed", |stage| stage.says("Disconnected Pixel 7"));
    let tab = stage.window.state.tab();
    assert_eq!(stage.window.state.title_of(tab), "Computer");
}

#[test]
fn who_went_elsewhere_stays_there_when_a_server_is_open() {
    if !can::NETWORK_PLACES {
        return;
    }
    let mut stage = stage();
    let sub = stage.path("sub");
    fs::create_dir(&sub).unwrap();
    stage
        .app()
        .connect(STUDIO.into(), Login::default(), Way::Here);
    let id = stage.app().panels.active();
    let to = crate::tab::Moment::new(sub.clone());
    stage.app().go(id, to);
    stage.comes_to("it asks", |stage| stage.shows("Log In Anyway"));
    stage.press_words("Log In Anyway");
    stage.comes_to("it is open", |stage| stage.says("Connected to studio"));
    assert_eq!(stage.app().tab().path, sub);
}

#[test]
fn servers_that_ask_at_once_ask_one_after_the_other() {
    if !can::NETWORK_PLACES {
        return;
    }
    let mut stage = stage();
    let both = [STUDIO, "sftp://studio-two/"];
    for address in both {
        stage
            .app()
            .connect(address.into(), Login::default(), Way::Here);
    }
    // Both have asked before the window looks.
    let asked = stage.folder.path().join("tools/asked");
    let begun = Instant::now();
    while fs::read_to_string(&asked)
        .unwrap_or_default()
        .lines()
        .count()
        < 2
    {
        assert!(begun.elapsed() < Duration::from_secs(30));
        sleep(Duration::from_millis(5));
    }
    sleep(Duration::from_millis(100));
    for left in [1, 0] {
        stage.comes_to("one asks", |stage| stage.shows("Log In Anyway"));
        stage.press("escape");
        let waits = |it: &&&str| stage.window.state.is_joining(it);
        assert_eq!(both.iter().filter(waits).count(), left);
    }
}

#[test]
fn a_phone_pressed_with_the_wheel_opens_behind() {
    if !can::NETWORK_PLACES {
        return;
    }
    let mut stage = stage();
    let row = stage.called("link", "Pixel 7");
    stage.middle_click(&row);
    stage.comes_to("it is open", |stage| stage.says("Connected to Pixel 7"));
    assert_eq!(stage.app().panels.now().tabs().len(), 2);
    assert_eq!(stage.names(), ["note.txt"], "nobody is taken there");
}

#[test]
fn a_server_that_is_off_says_so() {
    if !can::NETWORK_PLACES {
        return;
    }
    let mut stage = stage();
    stage
        .app()
        .connect("ftp://attic/".into(), Login::default(), Way::Here);
    stage.comes_to("it fails", |stage| {
        stage.says("Couldn’t connect to attic: ")
    });
    assert!(stage.app().over.dialog.is_none());
}
