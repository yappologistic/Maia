//! Options, the themes, the person's own actions and what Maia is to this computer.

use maia_base::can;
use maia_config::settings::{NewTabShows, Startup};
use maia_config::{Command, Settings};
use maia_desktop::update::State;
use maia_ui::Style;

use super::command_bar::{WIDE, styled};
use super::{FRAME, Stage};
use crate::options::{Options, Part};

/// Lets the time pass after which what was typed holds, or a hand has rested.
fn wait(stage: &mut Stage, seconds: f64) {
    let mut passed = 0.0;
    while passed < seconds {
        stage.window.frame(FRAME);
        passed += FRAME;
    }
    stage.rest();
}

fn press(stage: &mut Stage, role: &str, label: &str) {
    let path = stage.called(role, label);
    stage.click(&path);
    stage.rest();
}

fn finding(stage: &mut Stage, text: &str) {
    stage.window.update(|app, _| {
        let options = Options::finding(app, text);
        app.show(options);
    });
    stage.rest();
}

#[test]
fn an_option_is_found_turned_and_put_back() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Options);
    stage.write("extens");
    press(&mut stage, "switch", "File extensions");
    assert!(!stage.app().settings.show_ext);
    press(&mut stage, "button", "Put back: File extensions");
    assert!(stage.app().settings.show_ext);
    // The keyboard alone: down to the first one found, Return turns it.
    stage.press("enter");
    assert!(!stage.app().settings.show_ext);
    stage.press("escape");
    assert!(stage.app().over.dialog.is_none());
}

#[test]
fn arrows_go_through_options_and_set_them() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Options);
    stage.press("ctrl pagedown");
    assert_eq!(stage.app().options_part, Part::Files);
    stage.press("down");
    stage.press("enter");
    assert!(
        stage.app().settings.show_hidden,
        "it is the first one there"
    );
    stage.press("left");
    assert!(!stage.app().settings.show_hidden);
    // It opens where it was the last time.
    stage.press("escape");
    stage.run(Command::Options);
    assert!(stage.shows("Hidden files"));
    stage.press("ctrl pageup");
    assert_eq!(stage.app().options_part, Part::Look);
}

#[test]
fn an_option_that_hangs_on_another_waits_for_it() {
    let mut stage = Stage::new(&["a.txt"]);
    finding(&mut stage, "only folders");
    stage.press("enter");
    assert!(!stage.app().settings.single_click_folders_only);
    stage.app().settings.single_click = true;
    stage.press("enter");
    assert!(stage.app().settings.single_click_folders_only);
}

#[test]
fn a_number_is_set_by_keys_and_by_pulling() {
    let mut stage = Stage::new(&["a.txt"]);
    finding(&mut stage, "spacing");
    stage.press("down");
    stage.press("up");
    stage.press("right");
    assert!((stage.app().settings.spacing - 1.05).abs() < 0.001);
    let slider = stage.called("slider", "Spacing");
    let (x, y) = stage.at(&slider);
    stage.carry((x, y), (x + 200.0, y));
    assert!((stage.app().settings.spacing - 1.6).abs() < 0.001);
}

#[test]
fn what_is_typed_for_an_option_holds_after_a_pause_and_when_it_closes() {
    let mut stage = Stage::new(&["a.txt"]);
    finding(&mut stage, "dates");
    press(&mut stage, "textbox", "Dates");
    stage.write("%Y");
    assert_eq!(stage.app().settings.date_format, "", "it may go on");
    wait(&mut stage, 1.0);
    assert_eq!(stage.app().settings.date_format, "%Y");
    stage.write("-%m");
    stage.press("escape");
    assert_eq!(stage.app().settings.date_format, "%Y-%m");
}

#[test]
fn a_choice_opens_its_list_and_a_layout_can_be_the_start() {
    let mut stage = Stage::new(&["Work/"]);
    stage.app().keep_layout("Desk".into());
    finding(&mut stage, "first window");
    press(
        &mut stage,
        "combobox",
        "A first window shows: What the last one did",
    );
    press(&mut stage, "option", "Layout: Desk");
    assert_eq!(stage.app().settings.startup, Startup::Layout("Desk".into()));

    press(&mut stage, "combobox", "A first window shows: Layout: Desk");
    press(&mut stage, "option", "A folder…");
    let work = stage.path("Work");
    stage.write(&format!("{}/", work.display()));
    stage.press("enter");
    stage.rest();
    assert_eq!(stage.app().settings.startup, Startup::Custom(work.clone()));
    press(&mut stage, "combobox", "A first window shows: Work");
    assert!(stage.shows("Layout: Desk") && stage.shows("A folder…"));
    press(&mut stage, "option", "The drives");
    assert_eq!(stage.app().settings.startup, Startup::Computer);

    finding(&mut stage, "new tab shows");
    press(
        &mut stage,
        "combobox",
        "A new tab shows: The folder of this one",
    );
    press(&mut stage, "option", "A folder…");
    stage.write(&format!("{}/", work.display()));
    stage.press("enter");
    stage.rest();
    assert_eq!(stage.app().settings.new_tab, NewTabShows::Custom(work));
    assert!(
        stage.app().dialog_ref::<Options>().is_some(),
        "and it is back"
    );
}

/// A list of choices has its whole place in the window, however low that is, and scrolls in it.
#[test]
fn a_list_of_choices_stays_in_a_low_window() {
    for style in [Style::Own, Style::Windows, Style::Mac] {
        crate::manner::play(Some(style));
        let mut stage = Stage::sized((560.0, 300.0), &["a.txt"]);
        crate::manner::turn(&mut stage.app().settings, style != Style::Own);
        stage.app().settings_changed();
        for name in [
            "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten",
        ] {
            stage.app().keep_layout(name.into());
        }
        finding(&mut stage, "first window");
        press(
            &mut stage,
            "combobox",
            "A first window shows: What the last one did",
        );
        stage.rest();
        let all = stage.window.elements();
        let list = all.iter().find(|el| el.role == "listbox").unwrap();
        // What scrolls it, which is what has a place in the window.
        let frame = list.path.rsplit_once('/').unwrap().0;
        let frame = all.iter().find(|el| el.path == frame).unwrap();
        let [_, y, _, h] = frame.rect;
        assert!(frame.scroll_axes[1], "{style:?}");
        assert!(h > 60.0 && y >= 4.0 && y + h <= 296.0, "{style:?} {y} {h}");
    }
    crate::manner::play(None);
}

#[test]
fn the_keys_of_every_command_are_a_press_away() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Options);
    stage.write("duplicate tab");
    let rows = stage.labels("button");
    let row = rows.iter().find(|row| row.starts_with("Duplicate Tab:"));
    let row = row.unwrap().clone();
    press(&mut stage, "button", &row);
    assert!(
        stage
            .app()
            .dialog_ref::<crate::options::keys::KeyEditor>()
            .is_some()
    );
    // It has none, so it waits for them.
    assert!(stage.shows("Press the new keys"));
    stage.press("escape");
    stage.press("escape");
    assert!(stage.app().dialog_ref::<Options>().is_some());
}

#[test]
fn the_name_of_a_theme_typed_in_options_leads_to_it() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Options);
    stage.write("tokyo");
    stage.press("enter");
    let themes = stage
        .app()
        .dialog_ref::<crate::options::themes::Themes>()
        .is_some();
    assert!(themes);
    assert!(
        stage
            .labels("option")
            .iter()
            .all(|name| name.contains("Tokyo"))
    );
    stage.press("escape");
    // What is in no name of a theme opens all of them.
    stage.press("ctrl a");
    stage.write("colour theme");
    stage.press("enter");
    assert!(stage.labels("option").len() > 5);
}

#[test]
fn themes_are_tried_by_arrows_kept_by_return_and_left_by_escape() {
    let mut stage = Stage::new(&["a.txt"]);
    let was = stage.app().look.colors;
    stage.run(Command::ChooseTheme);
    stage.press("right");
    assert_ne!(stage.app().look.colors, was, "the window shows it");
    stage.press("escape");
    assert_eq!(stage.app().look.colors, was);
    assert_eq!(stage.app().settings.theme, "");

    stage.run(Command::ChooseTheme);
    stage.write("tokyo night");
    stage.press("enter");
    let kept = stage.app().settings.theme.clone();
    assert_eq!(maia_theme::by_id(&kept).name, "Tokyo Night");
    assert!(stage.app().look.colors.dark);
    assert!(
        !stage.app().settings.follow_system_theme,
        "the desktop is light"
    );
}

#[test]
fn an_action_of_ones_own_is_made_changed_and_deleted() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.app().settings.custom_actions.clear();
    stage.run(Command::CustomActions);
    assert!(stage.shows("No actions yet"));
    press(&mut stage, "button", "Add action");
    stage.write("Count");
    press(&mut stage, "textbox", "Command");
    stage.write("wc %F");
    press(&mut stage, "textbox", "Only for");
    stage.write("txt");
    press(&mut stage, "switch", "In a terminal");
    let action = stage.app().settings.custom_actions[0].clone();
    assert_eq!(
        (
            &*action.name,
            &*action.command,
            &*action.extensions,
            action.terminal
        ),
        ("Count", "wc %F", "txt", true)
    );
    press(&mut stage, "button", "Delete this action");
    assert_eq!(stage.app().settings.custom_actions, []);
}

#[test]
fn settings_are_reset_only_once_they_are_kept() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.app().settings.show_hidden = true;
    stage.run(Command::ResetConfig);
    press(&mut stage, "button", "Reset");
    assert_eq!(stage.app().settings, Settings::default());
    let kept = stage.app().engines.around.config.join("config.json.bak");
    assert!(
        std::fs::read_to_string(kept)
            .unwrap()
            .contains("\"show_hidden\": true")
    );

    // Where they can't be kept nothing is lost.
    let mut stage = Stage::new(&["a.txt"]);
    let config = stage.app().engines.around.config.clone();
    std::fs::remove_dir(&config).unwrap();
    std::fs::write(&config, "no folder").unwrap();
    stage.app().settings.show_hidden = true;
    stage.run(Command::ResetConfig);
    press(&mut stage, "button", "Reset");
    assert!(stage.app().settings.show_hidden);
    assert!(stage.shows("Nothing was reset"));
}

#[test]
fn the_folder_of_the_settings_opens_in_a_tab() {
    let mut stage = Stage::new(&["a.txt"]);
    let config = stage.app().engines.around.config.clone();
    std::fs::remove_dir(&config).unwrap();
    stage.run(Command::RevealConfig);
    assert_eq!(stage.app().tab().path, config);
    assert!(config.is_dir());
}

#[test]
fn the_file_of_the_settings_is_written_before_it_is_opened() {
    let mut stage = Stage::new(&["a.txt"]);
    let file = stage.app().engines.around.config.join("config.json");
    assert!(!file.exists());
    stage.run(Command::OpenConfig);
    assert!(file.is_file());
}

#[test]
fn maia_is_installed_made_the_default_and_taken_away() {
    let mut stage = Stage::new(&["a.txt"]);
    if !can::JOIN {
        stage.run(Command::Options);
        finding(&mut stage, "open folders in maia");
        assert_eq!(stage.shows("Open folders in Maia"), can::OPEN_FOLDERS);
        if can::OPEN_FOLDERS {
            // A test is no installed Maia, and changes nothing on the computer it runs on.
            let standing = stage.app().setup.known.as_ref().unwrap().desktop;
            assert!(stage.shows(standing.no_folders.unwrap()));
            stage.press("escape");
            stage.run(Command::SetDefault);
            assert!(!stage.app().setup.known.as_ref().unwrap().desktop.default);
        }
        return;
    }
    let maia = stage.app().engines.around.program.clone().unwrap().file;
    std::fs::write(&maia, "a program, io.github.yappologistic.Maia").unwrap();
    // Folders have to open in something once Maia gives them back.
    stage.application("other", "Other", "inode/directory");
    stage.run(Command::Options);
    assert!(!stage.app().setup.known.as_ref().unwrap().desktop.default);
    stage.press("escape");
    stage.run(Command::Install);
    assert!(stage.is(".local/bin/maia"));
    assert!(stage.is(".local/share/applications/io.github.yappologistic.Maia.desktop"));

    stage.run(Command::SetDefault);
    assert!(stage.app().setup.known.as_ref().unwrap().desktop.default);
    finding(&mut stage, "open folders in maia");
    press(&mut stage, "switch", "Open folders in Maia");
    assert!(!stage.app().setup.known.as_ref().unwrap().desktop.default);

    stage.run(Command::Uninstall);
    press(&mut stage, "button", "Uninstall");
    assert!(!stage.is(".local/bin/maia"));
}

#[test]
fn updates_are_looked_for_and_what_went_wrong_is_said() {
    let mut stage = Stage::new(&["a.txt"]);
    assert_eq!(
        stage.app().setup.update(),
        State::Idle,
        "nothing asks by itself"
    );
    stage.run(Command::CheckUpdates);
    // There is nothing to ask GitHub with here.
    while stage.app().setup.update() == State::Checking {
        std::thread::yield_now();
    }
    assert_eq!(stage.app().options_part, Part::System);
    let State::Failed(why) = stage.app().setup.update() else {
        panic!("it cannot be reached");
    };
    stage.rest();
    assert!(stage.shows(&why));
    assert!(stage.labels("button").contains(&"Try again".to_owned()));
}

#[test]
fn words_are_drawn_in_the_font_that_is_set() {
    let mut stage = Stage::new(&["a.txt"]);
    let wide = |stage: &mut Stage| {
        let elements = stage.window.elements();
        let word = elements
            .iter()
            .find(|it| it.text.as_deref() == Some("a.txt"));
        word.unwrap().rect
    };
    let before = wide(&mut stage);
    stage.app().settings.font_family = "JetBrains Mono".into();
    stage.app().keep_settings();
    stage.rest();
    let after = wide(&mut stage);
    assert_ne!(before, after);
    // One that nobody has changes nothing.
    stage.app().settings.font_family = "No Such Font".into();
    stage.app().keep_settings();
    stage.rest();
    assert_eq!(wide(&mut stage), before);
}

#[test]
fn the_dot_of_recent_files_goes_and_what_is_remembered_stays() {
    let mut stage = Stage::new(&["a.txt"]);
    let settings = |stage: &Stage| {
        let settings = &stage.window.state.settings;
        (settings.highlight_recents, settings.recents_store)
    };
    let (dot, store) = settings(&stage);
    stage.run(Command::ToggleRecents);
    assert_eq!(settings(&stage), (!dot, store));
    assert_eq!(stage.app().is_on(Command::ToggleRecents), Some(!dot));
    stage.run(Command::ToggleRecents);
    assert_eq!(settings(&stage), (dot, store));
}

#[test]
fn a_sheet_has_the_room_that_a_large_font_leaves_it() {
    let mut stage = Stage::sized((1000.0, 700.0), &["a.txt"]);
    stage.app().settings.font_size = 18.0;
    stage.app().settings_changed();
    // The window has 666 points now, and the sheets have room for all that is in them.
    for (command, field) in [
        (Command::Options, "options/find/field"),
        (Command::ChooseTheme, "themes/find/field"),
    ] {
        stage.run(command);
        let elements = stage.window.elements();
        let find = elements.iter().find(|el| el.key.as_deref() == Some(field));
        assert!(find.unwrap().rect[2] >= 240.0);
        stage.press("escape");
    }
}

#[test]
fn an_action_can_be_edited_in_a_small_window() {
    let mut stage = Stage::sized((520.0, 420.0), &["a.txt"]);
    stage.app().settings.custom_actions = vec![maia_config::settings::CustomAction::default()];
    stage.run(Command::CustomActions);
    let [.., high] = stage.rect("actions/form");
    assert!(high > 100.0, "{high}");
}

/// The key of the element that has the keyboard.
fn focused(stage: &Stage) -> String {
    let all = stage.window.elements().into_iter();
    let mut keys = all.filter(|el| el.focused).filter_map(|el| el.key);
    keys.next().unwrap_or_default()
}

#[test]
fn tab_goes_past_the_parts_and_the_arrows_through_them() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Options);
    stage.press("tab");
    stage.press("tab");
    assert_eq!(focused(&stage), "options/part/Appearance");
    stage.press("down");
    assert_eq!(focused(&stage), "options/part/Files & folders");
    stage.press("enter");
    assert_eq!(stage.app().options_part, Part::Files);
    stage.press("tab");
    assert!(
        focused(&stage).starts_with("options/set/"),
        "{}",
        focused(&stage)
    );
}

#[test]
fn letters_go_to_the_search_after_a_press_of_the_pointer_too() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Options);
    stage.click("options/part/Keys");
    stage.write(maia_base::bin!());
    assert!(stage.shows(concat!("Move to ", maia_base::bin!())) && !stage.shows("Go To"));
    stage.press("escape");
    stage.run(Command::ChooseTheme);
    let light = stage.called("radio", "Light");
    stage.click(&light);
    stage.write("alabas");
    assert!(stage.shows("Alabaster") && !stage.shows("Zenbones"));
    stage.press("escape");
    stage.run(Command::CodeSearch);
    let folder = stage.called("radio", "This Folder");
    stage.click(&folder);
    stage.write("lamp");
    assert_eq!(focused(&stage), "code/field");
}

/// Whether anything with a key that begins like this is drawn.
fn has(stage: &Stage, start: &str) -> bool {
    let elements = stage.window.elements();
    let mut keys = elements.iter().filter_map(|el| el.key.as_ref());
    keys.any(|key| key.starts_with(start))
}

#[test]
fn in_the_manner_of_windows_options_are_a_page() {
    let mut stage = styled(WIDE, &["a.txt"]);
    stage.run(Command::Options);
    let page = stage.rect("options");
    let zoom = stage.app().zoom();
    let whole = [0.0, 0.0, WIDE.0 / zoom, WIDE.1 / zoom];
    let off = page
        .iter()
        .zip(whole)
        .map(|(is, wanted)| (is - wanted).abs());
    assert!(off.fold(0.0, f32::max) < 0.1, "{page:?}");
    // A press beside the cards is no press beside a dialog.
    stage.double_click((WIDE.0 - 6.0, WIDE.1 - 6.0));
    stage.rest();
    assert!(stage.app().dialog_ref::<Options>().is_some());
    stage.click("options/close");
    stage.rest();
    assert!(stage.app().dialog_ref::<Options>().is_none());
    assert!(!has(&stage, "options"));
}

#[test]
fn the_page_of_options_stays_in_sight_under_two_dialogs() {
    let mut stage = styled(WIDE, &["a.txt"]);
    stage.run(Command::Options);
    for title in ["One?", "Another?"] {
        let ask = crate::ask::Ask::new(&maia_ui::icons::WRENCH, title, "");
        stage.app().show_over(ask);
        stage.rest();
        assert!(
            stage.shows(title) && has(&stage, "options/close"),
            "{title}"
        );
    }
}

#[test]
fn the_page_of_options_stays_in_sight_under_what_is_opened_from_it() {
    let mut stage = styled(WIDE, &["a.txt"]);
    stage.run(Command::Options);
    stage.write("duplicate tab");
    let rows = stage.labels("button");
    let row = rows.iter().find(|row| row.starts_with("Duplicate Tab:"));
    let row = row.unwrap().clone();
    press(&mut stage, "button", &row);
    assert!(stage.shows("Press the new keys"));
    assert!(has(&stage, "options/close"));
    // It is only seen: a press on its way back closes what is over it, as any press beside that.
    let (x, y) = stage.at("options/close");
    stage.window.pointer_move(x, y);
    stage.window.pointer_down(x, y);
    stage.window.pointer_up(x, y);
    stage.rest();
    let is_open = stage.app().over.dialog.as_ref();
    assert!(is_open.is_some_and(|open| (open.as_ref() as &dyn std::any::Any).is::<Options>()));
}
