//! The page of the drives and what is done with them, by programs that only say they did it.

use std::fs;
use std::path::Path;

use maia_base::can;
use maia_config::Command;
use maia_config::settings::MiddleClick;
use maia_desktop::appearance::Scheme;
use maia_fs::look::{GroupBy, SortKey};
use rune::PointerButton;

use super::Stage;
use crate::app::App;
use crate::list::Mode;
use crate::place;
use crate::scenes::made_up;
use crate::scenes::manner::put_on;
use crate::tab::Moment;

/// What udisks answers here: it writes down what it was asked, and `lsblk` says it is so.
const UDISKS: &str = r#"D=$(dirname "$0"); S="$D/../home/"Mounted/stick; echo "$*" >> "$D/asked"
case "$1" in
mount) mkdir -p "$S"; echo hello > "$S/inside.txt"
  sed -i "/$(basename "$3")\"/s|MOUNTPOINTS=\"\"|MOUNTPOINTS=\"$(cd "$S"; pwd)\"|" "$D/rows"
  echo "Mounted $3 at somewhere" ;;
unmount) while [ -e "$D/slow" ]; do sleep 0.02; done
  if [ -e "$D/busy" ]; then echo "Error unmounting $3: target is busy" >&2; exit 1; fi
  sed -i "/$(basename "$3")\"/s|MOUNTPOINTS=\"[^\"]*\"|MOUNTPOINTS=\"\"|" "$D/rows" ;;
unlock) if [ "$(cat)" != "open sesame" ]; then
    echo "Error unlocking $3: No key available with this passphrase" >&2; exit 1; fi
  echo "PATH=\"/dev/dm-0\" PKNAME=\"sdc1\" LABEL=\"Vault\" FSTYPE=\"ext4\" SIZE=\"1000\" RM=\"1\" HOTPLUG=\"1\" TYPE=\"crypt\" MOUNTPOINTS=\"\"" >> "$D/rows" ;;
esac"#;

/// A window on the page of made-up drives.
fn stage() -> Stage {
    let stage = Stage::with((1100.0, 700.0), &["note.txt"], |around, home| {
        let kernel = around.kernel.mounts.parent().unwrap().to_owned();
        made_up::drives(&kernel, &home.with_file_name("tools")).unwrap();
        let app = App::open(around, &[place::COMPUTER.into(), home]);
        made_up::rooms(&app.engines.rooms);
        app
    });
    stage.tool("udisksctl", UDISKS);
    stage
}

impl Stage {
    fn asked(&self) -> String {
        fs::read_to_string(self.folder.path().join("tools/asked")).unwrap_or_default()
    }

    /// Changes what `lsblk` prints.
    fn plug(&mut self, change: impl FnOnce(String) -> String) {
        let rows = self.folder.path().join("tools/rows");
        let text = change(fs::read_to_string(&rows).unwrap());
        fs::write(rows, text).unwrap();
        self.app().engines.devices.look_again();
    }

    pub(super) fn says(&mut self, words: &str) -> bool {
        let all = self.app().notices.all();
        all.iter().any(|notice| notice.words.contains(words))
    }

    fn open(&mut self, name: &str) {
        let key = self.item(name);
        self.click(&key);
        self.run(Command::Activate);
    }

    fn menu(&mut self, name: &str, deed: &str) {
        let key = self.item(name);
        self.press_with(&key, PointerButton::Secondary);
        self.press_words(deed);
    }

    /// Presses the line of a menu, or the button, that says `words`.
    pub fn press_words(&mut self, words: &str) {
        let key = self
            .window
            .elements()
            .iter()
            .filter(|el| !el.exiting && el.label.as_deref() == Some(words))
            .find_map(|el| el.key.clone());
        let key = key.unwrap_or_else(|| panic!("nothing says {words}"));
        self.click(&key);
    }
}

#[test]
fn a_drive_can_be_shown_in_the_file_manager_of_the_system() {
    if !can::MOUNT {
        return;
    }
    let mut stage = stage();
    let shown = |stage: &mut Stage| {
        let is_offered = stage.app().fits(Command::ShowInSystem);
        let path = stage.app().for_the_system();
        assert_eq!(is_offered, path.is_some());
        path
    };
    assert_eq!(shown(&mut stage), None, "nothing is chosen");
    let key = stage.item("System");
    stage.click(&key);
    let path = shown(&mut stage).unwrap();
    assert!(path.is_absolute(), "{path:?}");
    let key = stage.item("Old Windows");
    stage.click(&key);
    assert_eq!(stage.app().tab().targets(), [place::of_drive("/dev/sda2")]);
    assert_eq!(shown(&mut stage), None, "it is not mounted");
}

#[test]
fn the_page_shows_drives_with_their_room() {
    if !can::MOUNT {
        return;
    }
    let mut stage = stage();
    let names = [
        "Archive",
        "Encrypted 128 GB",
        "Old Windows",
        "Studio",
        "System",
        "Trip to Norway",
    ];
    assert_eq!(stage.names(), names);
    for words in [
        "1.7 TB of 2.0 TB",
        "260 GB free",
        "exFAT",
        "Not mounted",
        "Locked",
        "6 drives",
    ] {
        assert!(stage.shows(words), "{words}");
    }
    assert_eq!(stage.window.a11y_audit(), []);
    stage.app().tab_mut().sort_by(SortKey::Usage, Some(true));
    stage.rest();
    let order = [
        "Trip to Norway",
        "Archive",
        "System",
        "Studio",
        "Old Windows",
        "Encrypted 128 GB",
    ];
    assert_eq!(stage.names(), order, "the fullest first");
    stage.app().tab_mut().sort_by(SortKey::Size, Some(true));
    stage.rest();
    assert_eq!(stage.names()[..3], ["Studio", "Archive", "System"]);
    stage.app().tab_mut().group_by(GroupBy::FileSystem);
    stage.rest();
    assert!(stage.shows("NFS") && stage.shows("Btrfs"));
}

#[test]
fn going_to_a_drive_says_what_is_free_only_where_that_is_known() {
    if !can::MOUNT {
        return;
    }
    let mut stage = stage();
    stage.run(Command::GoTo);
    let rows = stage.labels("option");
    for row in ["Old Windows", "Trip to Norway, 1.0 GB free"] {
        assert!(rows.iter().any(|label| label == row), "{rows:?}");
    }
}

#[test]
fn a_drive_that_comes_or_goes_shows_at_once() {
    if !can::MOUNT {
        return;
    }
    let mut stage = stage();
    stage.plug(|rows| {
        rows + "PATH=\"/dev/sdd1\" PKNAME=\"\" LABEL=\"Camera\" FSTYPE=\"vfat\" SIZE=\"1000\" \
                RM=\"1\" HOTPLUG=\"1\" TYPE=\"part\" MOUNTPOINTS=\"\"\n"
    });
    stage.comes_to("it is listed", |stage| {
        stage.names().contains(&"Camera".into())
    });
    let key = stage.item("Camera");
    stage.click(&key);
    stage.plug(|rows| rows.replace("Old Windows", "Older Windows"));
    stage.comes_to("another name", |stage| {
        stage.names().contains(&"Older Windows".into())
    });
    assert_eq!(stage.app().tab().targets(), [place::of_drive("/dev/sdd1")]);
}

#[test]
fn opening_a_drive_mounts_it_first() {
    if !can::MOUNT {
        return;
    }
    let mut stage = stage();
    stage.open("Old Windows");
    stage.comes_to("it is open", |stage| stage.names() == ["inside.txt"]);
    assert_eq!(stage.asked(), "mount -b /dev/sda2\n");
    assert_eq!(stage.path("Mounted/stick"), stage.window.state.tab().path);
    // Back is the page of drives, which never was left for a drive that is not there.
    stage.run(Command::Back);
    assert!(place::is_computer(&stage.app().tab().path));
}

#[test]
fn who_went_elsewhere_stays_there_when_a_drive_is_mounted() {
    if !can::MOUNT {
        return;
    }
    let mut stage = stage();
    let key = stage.item("Old Windows");
    stage.click(&key);
    stage.window.update(|app, tx| {
        app.run(Command::Activate, tx);
        app.run(Command::Home, tx);
    });
    stage.comes_to("it is mounted", |stage| stage.says("Mounted Old Windows"));
    let home = stage.path("");
    assert_eq!(stage.app().tab().path, home);
}

/// The drives stay in sight until the folder is read that one goes to.
#[test]
fn drives_are_not_added_up_on_the_way_out() {
    let mut stage = stage();
    let home = stage.path("");
    let app = stage.app();
    app.tab_mut().path = home;
    assert!(app.tab().shows_drives());
    stage.window.frame(0.02);
    let totals = &stage.app().engines.totals;
    assert!(totals.is_idle(), "{totals:?}");
}

#[test]
fn a_locked_drive_asks_for_its_passphrase() {
    if !can::MOUNT {
        return;
    }
    let mut stage = stage();
    stage.open("Encrypted 128 GB");
    assert!(stage.shows("Unlock “Encrypted 128 GB”"));
    assert_eq!(stage.asked(), "", "nothing before there is a passphrase");
    stage.write("open");
    assert_eq!(stage.window.a11y_audit(), []);
    stage.press("enter");
    stage.comes_to("it was wrong", |stage| stage.shows("Wrong passphrase"));
    stage.write("open sesame");
    stage.press("enter");
    stage.comes_to("it is open", |stage| stage.names() == ["inside.txt"]);
    assert!(stage.app().over.dialog.is_none());
    let asked = stage.asked();
    assert!(
        asked.contains("unlock -b /dev/sdc1") && !asked.contains("sesame"),
        "{asked}"
    );
}

#[test]
fn tabs_leave_a_drive_that_is_unmounted_or_ejected() {
    if !can::MOUNT {
        return;
    }
    let mut stage = stage();
    stage.open("Old Windows");
    stage.comes_to("it is open", |stage| stage.names() == ["inside.txt"]);
    stage.comes_to("it is known", |stage| {
        let drive = stage.app().drive("/dev/sda2");
        drive.is_some_and(|drive| drive.is_mounted())
    });
    stage
        .window
        .update(|app, _| app.drive_act("/dev/sda2", &maia_desktop::drives::Act::Unmount, None));
    assert!(
        place::is_computer(&stage.app().tab().path),
        "before anything is asked"
    );
    stage.comes_to("it is over", |stage| stage.says("Unmounted Old Windows"));
    stage.menu("Trip to Norway", "Eject");
    stage.comes_to("it is out", |stage| {
        stage.says("Trip to Norway can be safely removed")
    });
    let asked = stage.asked();
    assert!(
        asked.ends_with("unmount -b /dev/sdb1\npower-off -b /dev/sdb\n"),
        "{asked}"
    );
}

#[test]
fn a_drive_in_use_says_by_what() {
    if !can::MOUNT {
        return;
    }
    let mut stage = stage();
    fs::write(stage.folder.path().join("tools/busy"), "").unwrap();
    stage.menu("Trip to Norway", "Unmount");
    stage.comes_to("it is told", |stage| {
        stage.shows("“Trip to Norway” is in use") && !stage.shows("Looking for what uses it")
    });
    assert_eq!(stage.window.a11y_audit(), []);
    fs::remove_file(stage.folder.path().join("tools/busy")).unwrap();
    stage.press_words("Try Again");
    stage.comes_to("it is unmounted", |stage| {
        stage.says("Unmounted Trip to Norway")
    });
}

#[test]
fn formatting_takes_the_name_of_the_drive() {
    if !can::FORMAT {
        return;
    }
    let mut stage = stage();
    stage.menu("Trip to Norway", "Format…");
    for words in [
        "31.0 GB, SanDisk Ultra, /dev/sdb",
        "every partition and every file. It holds “Trip to Norway”.",
    ] {
        assert!(stage.shows(words), "{words}");
    }
    assert_eq!(stage.window.a11y_audit(), []);
    // Return in the field of the new name only goes on to the next one.
    stage.press("enter");
    stage.write("Trip to Norwa");
    stage.press("enter");
    stage.click("format/yes");
    assert_eq!(stage.asked(), "", "it is not the whole name");
    let drive = stage.app().drive("/dev/sdb1").unwrap();
    assert!(!stage.app().is_drive_busy(&drive));
    stage.click("format/name");
    stage.press("end");
    stage.write("y");
    stage.click("format/yes");
    // There is no system bus here, so that nothing could be erased.
    stage.comes_to("it was begun", |stage| {
        stage.shows("This needs udisks and the system's message bus")
    });
    assert!(
        stage.shows("Format “Trip to Norway”"),
        "it can be tried again"
    );
}

#[test]
fn a_format_that_is_asked_for_is_off_when_the_drive_is_another() {
    if !can::FORMAT {
        return;
    }
    let mut stage = stage();
    stage.menu("Trip to Norway", "Format…");
    stage.press("enter");
    stage.write("Trip to Norway");
    // Another stick in the same port, with the same name.
    stage.plug(|rows| {
        rows.replace("SanDisk Ultra", "Kingston")
            .replace("31000000000", "64000000000")
    });
    stage.comes_to("it is gone", |stage| stage.app().over.dialog.is_none());
    assert!(stage.says("Trip to Norway is no longer connected. Nothing was erased."));
    assert_eq!(stage.asked(), "");
}

/// The disk may be empty by the time that something goes wrong.
#[test]
fn a_format_that_failed_never_says_that_nothing_was_erased() {
    if !can::FORMAT {
        return;
    }
    let mut stage = stage();
    stage.menu("Trip to Norway", "Format…");
    stage.press("enter");
    stage.write("Trip to Norway");
    stage.press("enter");
    let why = "This needs udisks and the system's message bus";
    stage.comes_to("it failed", |stage| stage.shows(why));
    stage.plug(|rows| {
        let rows = rows.lines().filter(|row| !row.contains("/dev/sdb1"));
        rows.fold(String::new(), |all, row| all + row + "\n")
    });
    stage.comes_to("its partition is gone", |stage| {
        stage.app().over.dialog.is_none()
    });
    assert!(stage.says(&format!("Couldn’t format Trip to Norway: {why}")));
    assert!(!stage.says("Nothing was erased"));
}

#[test]
fn a_question_about_a_drive_hears_only_its_own_answer() {
    if !can::FORMAT {
        return;
    }
    let mut stage = stage();
    stage.menu("Trip to Norway", "Format…");
    stage.press("enter");
    stage.write("Trip to Norway");
    let slow = stage.folder.path().join("tools/slow");
    fs::write(&slow, "").unwrap();
    let unmount = maia_desktop::drives::Act::Unmount;
    stage.app().drive_act("/dev/sdb1", &unmount, None);
    stage.strike("enter");
    stage.soon("it is refused", |stage| {
        stage.shows("Trip to Norway is busy")
    });
    fs::remove_file(slow).unwrap();
    stage.comes_to("it is unmounted", |stage| {
        stage.says("Unmounted Trip to Norway")
    });
    assert!(stage.shows("Format “Trip to Norway”"), "it is still asked");
    stage.write("Trip to Norway");
    let yes = stage.window.elements().into_iter();
    let mut yes = yes.filter(|el| el.key.as_deref() == Some("format/yes"));
    assert!(yes.any(|el| !el.disabled), "it can be tried again");
}

#[test]
fn only_what_comes_out_can_be_formatted() {
    if !can::FORMAT {
        return;
    }
    let mut stage = stage();
    for device in ["/dev/nvme0n1p2", "/dev/sda1", "/dev/sda2"] {
        stage.window.update(|app, _| app.ask_format(device));
        assert!(stage.app().over.dialog.is_none(), "{device}");
    }
    assert!(stage.says("Only a removable drive can be formatted here"));
}

#[test]
fn a_drive_at_a_place_everyone_has_stands_in_the_sidebar_once() {
    let mut stage = Stage::with((1000.0, 700.0), &[], |around, home| {
        let line = |at: usize, path: &Path| {
            format!(
                "{at} 1 8:{at} / {} rw - ext4 /dev/sda{at} rw\n",
                path.display()
            )
        };
        let table = line(1, Path::new("/")) + &line(2, &home);
        fs::write(&around.kernel.mounts, table).unwrap();
        App::open(around, &[home])
    });
    let home = stage.app().engines.around.folders.home.clone();
    let keys: Vec<String> = stage
        .window
        .elements()
        .iter()
        .filter_map(|el| el.key.clone())
        .collect();
    let of_home = |key: &&String| key.contains("place/") && key.ends_with(home.to_str().unwrap());
    assert_eq!(keys.iter().filter(of_home).count(), 1, "{keys:?}");
    // The page of drives has it.
    stage.run(Command::Computer);
    assert_eq!(stage.names(), ["home", "System"]);
}

fn to_drives(stage: &mut Stage) {
    let id = stage.app().panels.active();
    stage.app().go(id, Moment::new(place::COMPUTER.into()));
    stage.rest();
}

/// The page of the drives in the manner of Windows.
fn as_cards() -> Stage {
    let mut stage = stage();
    put_on(stage.app(), Scheme::Light, [0.0, 0.47, 0.83]);
    stage.go("");
    to_drives(&mut stage);
    stage
}

#[test]
fn in_the_manner_of_windows_drives_are_cards_with_their_room() {
    let mut stage = as_cards();
    let has_columns = |stage: &mut Stage| stage.app().tab().mode() == Mode::Details;
    assert!(!has_columns(&mut stage));
    assert!(stage.shows("1.0 GB free of 30.0 GB"));
    let card = stage.rect(&stage.item("Trip to Norway"));
    assert!(card[2] > card[3] * 2.0, "{card:?}");
    // Other folders are as they were.
    stage.go("");
    assert!(has_columns(&mut stage));
}

#[test]
fn who_wants_the_drives_otherwise_keeps_them_so() {
    let mut stage = as_cards();
    assert!(stage.app().tab().scope.is_none());
    stage.app().tab_mut().sort_by(SortKey::Usage, Some(true));
    stage.rest();
    stage.go("");
    to_drives(&mut stage);
    assert_eq!(stage.app().tab().settings.sort, SortKey::Usage);
    assert!(stage.shows("1.0 GB free of 30.0 GB"));
    stage.app().set_zoom(0.0);
    stage.rest();
    stage.go("");
    to_drives(&mut stage);
    assert_eq!(stage.app().tab().mode(), Mode::Details);
}

#[test]
fn the_view_of_the_drives_is_not_that_of_the_next_window() {
    let mut stage = as_cards();
    let zoom = stage.app().tab().settings.zoom;
    let left = stage.app().tab().own_view().zoom;
    assert!(zoom > left, "{zoom} {left}");
}

/// It says in words that it is not mounted, and those must be read.
#[test]
fn a_drive_that_is_not_mounted_is_not_faint_with_the_strongest_contrast() {
    if !can::MOUNT {
        return;
    }
    let mut stage = stage();
    let faint = |stage: &mut Stage| {
        let app = stage.app();
        let tab = app.tab();
        let all = tab.view.items.iter();
        all.filter(|id| app.is_cut(tab, **id)).count()
    };
    assert_eq!(faint(&mut stage), 2);
    let strong = maia_theme::by_id("HighContrastLight").colors();
    std::rc::Rc::make_mut(&mut stage.app().look).colors = strong;
    assert_eq!(faint(&mut stage), 0);
}

/// Each of them would take the view that the other kept for a choice, and write its own.
#[test]
fn two_windows_on_the_drives_come_to_rest() {
    let mut stage = as_cards();
    let folder = stage.folder.path().to_owned();
    let around = stage.app().engines.around.clone();
    let mut other = App::open(around, &[place::COMPUTER.into()]);
    put_on(&mut other, Scheme::Light, [0.0, 0.47, 0.83]);
    let id = other.panels.active();
    other.go(id, Moment::new(folder));
    other.go(id, Moment::new(place::COMPUTER.into()));
    stage.app().tab_mut().sort_by(SortKey::Usage, Some(true));
    other.tab_mut().sort_by(SortKey::Size, Some(true));
    other.poll_view_of_drives();
    stage.rest();
    let kept = |app: &App| {
        let view = app.saved.views.get(Path::new(place::COMPUTER));
        view.map(|kept| kept.view.sort)
    };
    let mut now = 0.0;
    let mut turn = |stage: &mut Stage, other: &mut App| {
        now += 1.0;
        // What a watch says when the other has written.
        for app in [stage.app(), &mut *other] {
            app.kept_elsewhere();
        }
        other.poll_keep(now);
        other.poll_view_of_drives();
        stage.window.frame(0.1);
        std::thread::sleep(std::time::Duration::from_millis(5));
        [kept(stage.app()), kept(other)]
    };
    // Until each has taken in what the other wrote.
    let mut last = turn(&mut stage, &mut other);
    for _ in 0..2_000 {
        if last[0].is_some() && last[0] == last[1] {
            break;
        }
        last = turn(&mut stage, &mut other);
    }
    assert_eq!(last[0], last[1], "each has heard of the other");
    for _ in 0..400 {
        assert_eq!(turn(&mut stage, &mut other), last, "nobody chose anything");
    }
    // Each has the page as it was.
    assert_eq!(stage.app().tab().settings.sort, SortKey::Usage);
    assert_eq!(other.tab().settings.sort, SortKey::Size);
}

#[test]
fn another_panel_with_the_keyboard_keeps_no_view_of_the_drives() {
    let mut stage = as_cards();
    stage.run(Command::SplitRight);
    let right = stage.app().panels.active();
    stage.app().go(right, Moment::new(place::COMPUTER.into()));
    stage.rest();
    let left = stage.app().panels.other().unwrap();
    // Both have one of their own, the right one the newer.
    stage.app().panels.focus(left);
    stage.app().tab_mut().sort_by(SortKey::Size, Some(true));
    stage.rest();
    stage.app().panels.focus(right);
    stage.app().tab_mut().sort_by(SortKey::Usage, Some(true));
    stage.rest();
    let kept = |stage: &mut Stage| {
        let views = &stage.app().saved.views;
        views
            .get(Path::new(place::COMPUTER))
            .cloned()
            .unwrap()
            .view
            .sort
    };
    assert_eq!(kept(&mut stage), SortKey::Usage);
    stage.app().panels.focus(left);
    stage.rest();
    assert_eq!(
        kept(&mut stage),
        SortKey::Usage,
        "nobody chose the older one"
    );
    // What is chosen there is kept.
    stage.app().tab_mut().sort_by(SortKey::Type, Some(true));
    stage.rest();
    assert_eq!(kept(&mut stage), SortKey::Type);
}

/// The drives have a view for themselves, whether it is kept or not. What is opened from there has
/// the one that the person has elsewhere, now and when the window opens again.
#[test]
fn what_is_opened_beside_the_drives_has_not_their_view() {
    if !can::MOUNT {
        return;
    }
    for is_kept in [false, true] {
        let mut stage = as_cards();
        let own = stage.app().tab().lent().cloned().unwrap();
        if is_kept {
            stage.app().tab_mut().sort_by(SortKey::Usage, Some(true));
            stage.rest();
        }
        let id = stage.app().panels.active();
        let has_own = |stage: &mut Stage, way: &str| {
            let tab = stage.app().tab();
            assert_eq!(
                (&tab.settings, tab.own_view()),
                (&own, &own),
                "{way}, {is_kept}"
            );
        };

        // A drive whose folder is one of these.
        let films = stage.path("films");
        fs::create_dir(&films).unwrap();
        let mounts = stage.app().engines.around.kernel.mounts.clone();
        let line = format!("61 1 0:71 / {} rw - nfs4 nas:/films rw\n", films.display());
        let all = fs::read_to_string(&mounts).unwrap() + &line;
        fs::write(&mounts, all).unwrap();
        stage.app().engines.devices.look_again();
        stage.comes_to("it is listed", |stage| {
            stage.names().contains(&"films".into())
        });
        stage.app().settings.middle_click = MiddleClick::OpenInNewTab;
        stage.press_with(&stage.item("films"), PointerButton::Middle);
        let panel = stage.app().panels.now_mut();
        let front = panel.front();
        let is_new = |tab: &crate::tab::Tab| tab.path == films;
        let new = panel.tabs().iter().position(is_new).unwrap();
        panel.show(new);
        has_own(&mut stage, "the middle button");
        stage.app().panels.now_mut().show(front);

        let home = Moment::new(stage.path(""));
        stage.app().new_tab(id, home.clone(), true);
        has_own(&mut stage, "a new tab");
        to_drives(&mut stage);
        stage
            .app()
            .new_tab(id, Moment::new(place::COMPUTER.into()), true);
        assert_ne!(stage.app().tab().settings, own);
        stage.app().go(id, home.clone());
        has_own(&mut stage, "a tab on the drives, and on");

        to_drives(&mut stage);
        stage.run(Command::SplitRight);
        assert!(place::is_computer(&stage.app().tab().path));
        assert_ne!(stage.app().tab().settings, own);
        let right = stage.app().panels.active();
        assert_ne!(right, id);
        stage.app().go(right, home);
        has_own(&mut stage, "a split, and on");
    }
}

/// It is ordered by days, which a tab made from it took along.
#[test]
fn what_is_opened_beside_the_timeline_has_not_its_view() {
    let mut stage = Stage::new(&["a.txt"]);
    let own = stage.app().tab().settings.clone();
    stage.run(Command::Timeline);
    assert_ne!(stage.app().tab().settings, own);
    let (id, home) = (stage.app().panels.active(), Moment::new(stage.path("")));
    stage.app().new_tab(id, home.clone(), true);
    assert_eq!(stage.app().tab().settings, own);
    stage.run(Command::Timeline);
    stage.app().split(id, home, crate::panels::Edge::Right);
    assert_eq!(stage.app().tab().settings, own);
    // Nor has it the cards of the drives.
    let mut stage = as_cards();
    let size = stage.app().tab().own_view().zoom;
    stage.run(Command::Timeline);
    assert_eq!(stage.app().tab().settings.zoom, size);
}

/// The sort and the size of the view of the tab in front.
fn view(stage: &mut Stage) -> (SortKey, f32) {
    let view = &stage.app().tab().settings;
    (view.sort, view.zoom)
}

#[test]
fn drives_whose_view_is_kept_nowhere_are_cards_again_and_other_folders_as_before() {
    for is_kept in [false, true] {
        let mut stage = as_cards();
        let cards = view(&mut stage);
        stage.go("");
        let folder = view(&mut stage);
        assert_ne!(folder, cards);
        to_drives(&mut stage);
        if is_kept {
            stage.app().tab_mut().sort_by(SortKey::Usage, Some(true));
            stage.app().set_zoom(0.0);
            stage.rest();
            assert!(!stage.app().saved.views.is_empty());
        }
        stage.run(Command::SavedView);
        stage.click(&stage.called("menuitemcheckbox", "Nowhere"));
        stage.rest();
        assert!(stage.app().saved.views.is_empty(), "{is_kept}");
        assert_eq!(view(&mut stage), cards, "{is_kept}");
        stage.go("");
        assert_eq!(view(&mut stage), folder, "{is_kept}");
    }
}

#[test]
fn the_drives_are_not_in_days_after_the_timeline() {
    let mut stage = as_cards();
    let own = stage.app().tab().settings.clone();
    stage.run(Command::Timeline);
    assert_eq!(stage.app().tab().settings.group, GroupBy::Modified);
    to_drives(&mut stage);
    assert_eq!(stage.app().tab().settings, own);
}
