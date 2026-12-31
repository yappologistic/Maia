//! Small pictures in lists, the panel beside them, the viewer.

use std::path::Path;

use maia_base::can;
use maia_config::Command;
use maia_fs::look::{Column, SortKey};

use super::Stage;
use crate::list::STOPS;

pub(super) const PHOTO: &[u8] = include_bytes!("../../../maia-media/samples/grey.jpg");

impl Stage {
    /// Puts a file with these bytes into the home folder and waits until it is listed.
    pub(super) fn put(&mut self, name: &str, bytes: &[u8]) {
        std::fs::write(self.path(name), bytes).unwrap();
        self.run(Command::Refresh);
    }

    /// How many elements on screen have a key that starts with `start`.
    pub(crate) fn count(&self, start: &str) -> usize {
        self.window
            .elements()
            .iter()
            .filter(|el| !el.exiting && el.key.as_ref().is_some_and(|key| key.starts_with(start)))
            .count()
    }

    /// Waits for what another thread finds out.
    pub(crate) fn wait_until(&mut self, holds: impl Fn(&mut Self) -> bool) {
        for _ in 0..1_000 {
            self.rest();
            if holds(self) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("what is waited for never comes");
    }

    /// How many items the list has. Where names with a dot are not hidden, what the test and Maia
    /// itself put into the home folder is among them.
    fn rows(&mut self) -> usize {
        self.app().tab().view.items.len()
    }

    pub(super) fn zoom_to(&mut self, stop: usize) {
        self.window.update(|app, _| app.set_zoom(STOPS[stop]));
        self.rest();
    }
}

#[test]
fn pictures_show_themselves_in_every_view_of_a_list() {
    let mut stage = Stage::new(&["a.txt", "folder.png/"]);
    stage.put("b.jpg", PHOTO);
    stage.put("c.jpg", b"no picture");
    for stop in 0..STOPS.len() {
        stage.zoom_to(stop);
        assert_eq!(stage.count("picture/"), 1, "zoom {stop}");
    }
    stage.window.update(|app, _| {
        app.settings.thumbnails = maia_config::settings::ThumbMode::Never;
        app.settings_changed();
    });
    stage.rest();
    assert_eq!(stage.count("picture/"), 0);
}

#[test]
fn only_what_is_in_sight_is_asked_for() {
    let mut stage = Stage::new(&[]);
    for number in 0..400 {
        std::fs::write(stage.path(&format!("{number:03}.jpg")), PHOTO).unwrap();
    }
    stage.run(Command::Refresh);
    let made = |stage: &mut Stage| {
        let app = stage.app();
        let tab = app.tab();
        let known = |id: &&u32| {
            let item = tab.item(**id).unwrap();
            let path = tab.path_of(**id).unwrap();
            let time = crate::inspect::pictures::time_of(item.modified());
            let pictures = &app.engines.pictures;
            pictures
                .thumbnail(&path, time, crate::inspect::ROW)
                .is_some()
        };
        tab.view.items.iter().filter(known).count()
    };
    let first = made(&mut stage);
    assert!((10..100).contains(&first), "{first}");
    stage.press("end");
    assert!(made(&mut stage) > first, "the end is in sight now");
}

#[test]
fn icons_come_from_the_theme_of_the_desktop_when_that_is_wanted() {
    let mut stage = Stage::new(&["a.txt", "folder/"]);
    let icons = stage.path(".local/share/icons/hicolor");
    std::fs::create_dir_all(icons.join("16x16/mimetypes")).unwrap();
    std::fs::write(
        icons.join("index.theme"),
        "[Icon Theme]\nName=Test\nDirectories=16x16/mimetypes\n[16x16/mimetypes]\nSize=16\n",
    )
    .unwrap();
    let icon = icons.join("16x16/mimetypes/text-x-generic.png");
    std::fs::write(
        icon,
        include_bytes!("../../../maia-media/samples/passes.png"),
    )
    .unwrap();
    stage.rest();
    assert_eq!(stage.count("icon/"), 0);
    stage.window.update(|app, _| {
        app.settings.system_icons = true;
        app.settings_changed();
    });
    // The theme has none for a folder. A system with icons of its own has one for everything.
    stage.wait_until(|stage| {
        let all = if can::OWN_LOOK { stage.rows() } else { 1 };
        stage.count("icon/") == all
    });
}

#[test]
fn the_look_of_the_system_is_worn_where_it_has_one_and_taken_off_again() {
    let mut stage = Stage::new(&["a.txt", "b.exe", "folder/"]);
    stage.rest();
    assert_eq!(stage.count("icon/"), 0);
    let wear = |stage: &mut Stage, on: bool| {
        stage.window.update(|app, _| {
            app.settings.system_icons = on;
            app.settings.system_fonts = on;
            app.settings.system_signs = on;
            app.settings_changed();
        });
    };
    wear(&mut stage, true);
    if can::OWN_LOOK {
        stage.wait_until(|stage| {
            let all = stage.rows();
            all >= 3 && stage.count("icon/") == all && maia_ui::segoe::is_read()
        });
    }
    stage.rest();
    wear(&mut stage, false);
    stage.rest();
    assert_eq!(stage.count("icon/"), 0);
}

#[test]
fn columns_and_orders_come_from_inside_pictures() {
    let mut stage = Stage::new(&[]);
    stage.put("a.jpg", PHOTO);
    stage.put(
        "b.png",
        include_bytes!("../../../maia-media/samples/passes.png"),
    );
    stage.window.update(|app, _| {
        app.tab_mut().settings.columns = vec![(Column::Name, 300.0), (Column::Dimensions, 120.0)];
    });
    stage.wait_until(|stage| stage.shows("96 × 64") && stage.shows("24 × 16"));
    stage.window.update(|app, _| {
        app.tab_mut().sort_by(SortKey::Dimensions, Some(false));
    });
    stage.wait_until(|stage| stage.names() == ["b.png", "a.jpg"]);
}

impl Stage {
    /// Puts the keyboard at the item `name` in the list.
    pub fn choose(&mut self, name: &str) {
        let path = self.path(name);
        self.window
            .update(|app, _| app.tab_mut().choose_path(&path));
        self.rest();
    }
}

/// The length at its end is that of something else then.
#[test]
fn a_compressed_file_with_something_after_it_is_shown() {
    let mut stage = Stage::new(&["a.txt"]);
    let lines =
        (0..900_u32).map(|at| format!("words to be seen {}\n", at.wrapping_mul(2_654_435_761)));
    stage.put("notes.txt", lines.collect::<String>().as_bytes());
    if !stage.lend(&["gzip"]) {
        return;
    }
    assert!(stage.done_by("gzip", &["notes.txt"]));
    let mut pressed = std::fs::read(stage.path("notes.txt.gz")).unwrap();
    pressed.extend([0; 512]);
    stage.put("notes.txt.gz", &pressed);
    stage.select(&["notes.txt.gz"]);
    stage.run(Command::ToggleInspector);
    stage.sees("words to be seen");
}

/// The length at its end may be that of its last part only, or a lie.
#[test]
fn a_compressed_file_that_is_larger_than_it_says_is_not_unpacked() {
    let mut stage = Stage::new(&["a.txt"]);
    let lines = (0..4000_u32).map(|at| format!("{}\n", at.wrapping_mul(2_654_435_761)));
    stage.put("last", lines.collect::<String>().as_bytes());
    stage.put("large.txt", &vec![b' '; 17 << 20]);
    if !stage.lend(&["gzip"]) {
        return;
    }
    assert!(stage.done_by("gzip", &["last", "large.txt"]));
    let mut pressed = std::fs::read(stage.path("large.txt.gz")).unwrap();
    pressed.extend(std::fs::read(stage.path("last.gz")).unwrap());
    stage.put("large.txt.gz", &pressed);
    stage.select(&["large.txt.gz"]);
    stage.run(Command::ToggleInspector);
    stage.sees("Too large to unpack for a preview");
}

#[test]
fn space_opens_the_preview_of_what_the_keyboard_is_at() {
    let mut stage = Stage::new(&["inside/one.txt", "inside/two/", "inside/.secret"]);
    maia_testkit::hide(&stage.path("inside/.secret"));
    stage.put("photo.jpg", PHOTO);
    stage.press("space");
    assert!(stage.app().panels.now().inspector);
    stage.choose("inside");
    assert!(stage.shows("two") && !stage.shows(".secret") && stage.shows("2 items · 1 hidden"));
    stage.choose("photo.jpg");
    assert!(!stage.shows("one.txt"));
    assert!(stage.shows("96 × 64 · "));
    stage.press("ctrl i");
    assert!(!stage.app().panels.now().inspector && !stage.shows("96 × 64 · "));
}

#[test]
fn the_facts_are_open_for_the_kinds_one_opened_them_for() {
    let mut stage = Stage::new(&["b.txt", "c.xyz"]);
    for name in ["a.jpg", "d.jpg"] {
        stage.put(name, PHOTO);
    }
    stage.press("space");
    let has_facts = |stage: &mut Stage, name: &str| {
        stage.choose(name);
        let elements = stage.window.elements().into_iter();
        let mut keys = elements.filter_map(|el| el.key);
        keys.any(|key| key.ends_with("facts/Modified"))
    };
    assert!(!has_facts(&mut stage, "b.txt") && has_facts(&mut stage, "c.xyz"));
    assert!(!has_facts(&mut stage, "a.jpg"));
    let button = stage.called("button", "Details");
    stage.click(&button);
    assert!(has_facts(&mut stage, "d.jpg") && !has_facts(&mut stage, "b.txt"));
    assert!(stage.app().saved.shows_facts(maia_fs::kind::Kind::Picture));
}

#[test]
fn a_text_that_can_be_edited_has_a_button_for_it() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.put("b.jpg", PHOTO);
    stage.put("c.txt", &vec![b'a'; 300 << 10]);
    stage.press("space");
    let offers = |stage: &mut Stage, name: &str| {
        stage.choose(name);
        stage.labels("button").contains(&"Edit here".to_owned())
    };
    assert!(offers(&mut stage, "a.txt"));
    assert!(!offers(&mut stage, "b.jpg") && !offers(&mut stage, "c.txt"));
}

#[test]
fn a_file_that_changes_is_read_again_and_stays_as_it_is_zoomed() {
    let mut stage = Stage::new(&[]);
    stage.put("a.png", PHOTO);
    stage.press("space");
    stage.choose("a.png");
    stage.click("inspector/2");
    stage.press("+");
    let zoomed = "125%";
    assert!(stage.shows(zoomed));
    stage.put(
        "a.png",
        include_bytes!("../../../maia-media/samples/passes.png"),
    );
    stage.wait_until(|stage| stage.shows("24 × 16"));
    assert!(stage.shows(zoomed));
    stage.press("0");
    assert!(stage.shows("100%"));
}

#[test]
fn what_a_picture_offers_is_in_its_menu() {
    let mut stage = Stage::new(&[]);
    stage.put("a.png", PHOTO);
    assert!(!stage.app().can(Command::InspectorMinimap), "it is closed");
    stage.press("space");
    stage.choose("a.png");
    assert_eq!(stage.app().is_on(Command::InspectorMinimap), Some(true));
    stage.run(Command::InspectorMinimap);
    assert_eq!(stage.app().is_on(Command::InspectorMinimap), Some(false));
    stage.click("inspector/2/more");
    assert!(stage.shows("Fill the Preview") && stage.shows("Details"));
}

#[test]
fn only_the_folders_that_everybody_has_are_known_by_what_they_are() {
    use maia_base::paths::Known;
    let mut stage = Stage::new(&["folder/"]);
    let folders = stage.app().engines.around.folders.clone();
    let known = Known::ALL.map(|known| (known.of(&folders.home, &folders.config), known));
    let at = |stage: &mut Stage, path: &Path| stage.app().engines.pictures.known_at(path);
    stage.window.update(|app, _| {
        app.settings.system_icons = true;
        app.settings_changed();
    });
    stage.wait_until(|stage| at(stage, known[0].0.as_ref().unwrap()).is_some());
    for (path, known) in &known {
        let path = path.as_ref().unwrap();
        assert_eq!(at(&mut stage, path), Some(*known));
        assert_eq!(
            at(&mut stage, &path.join("Music")),
            None,
            "one of that name"
        );
    }
    let own = stage.path("folder");
    assert_eq!(at(&mut stage, &own), None);
    assert_eq!(at(&mut stage, &folders.home), None);
}
