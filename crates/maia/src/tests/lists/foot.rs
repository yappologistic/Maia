use super::*;

/// The words at the foot of the panel in front.
fn foot(stage: &Stage) -> String {
    let within = format!("foot%2F{}/", stage.window.state.panels.active());
    let all = stage.window.elements();
    let mut words = all
        .into_iter()
        .filter(|el| !el.exiting && el.path.contains(&within));
    words.find_map(|el| el.text).unwrap_or_default()
}

fn files() -> Stage {
    Stage::new(&[
        "one/a.txt",
        "one/deep/b.png",
        "two/",
        "c.txt",
        "d.rs",
        ".dot",
    ])
}

#[test]
fn the_foot_says_when_folders_or_files_are_not_listed() {
    let mut stage = files();
    assert_eq!(foot(&stage), "2 folders, 2 files · 9 B · 1 hidden");
    stage.app().settings.show_hidden = true;
    stage.app().settings_changed();
    let turn = |stage: &mut Stage, folders: bool, files: bool| {
        let tab = stage.app().tab_mut();
        (tab.settings.show_folders, tab.settings.show_files) = (folders, files);
        tab.refresh();
        stage.rest();
        foot(stage)
    };
    assert_eq!(
        turn(&mut stage, false, true),
        "3 files · 13 B · folders hidden"
    );
    assert_eq!(turn(&mut stage, true, false), "2 folders · files hidden");
    assert_eq!(turn(&mut stage, true, true), "2 folders, 3 files · 13 B");
}

#[test]
fn a_list_of_all_folders_says_how_long_it_took_and_where_it_ended() {
    let mut stage = files();
    stage.run(Command::ToggleFlatten);
    let words = foot(&stage);
    let (what, time) = words.split_once(" · read in ").unwrap();
    assert!(
        what.starts_with("4 files · ") && !what.contains("filtered"),
        "{words}"
    );
    let seconds: f64 = time.strip_suffix(" s").unwrap().parse().unwrap();
    assert!((0.01..60.0).contains(&seconds), "{words}");
    stage.app().tab_mut().more = true;
    stage.window.update(|_, _| ());
    stage.rest();
    assert!(foot(&stage).starts_with("4 files of the first 4,000,000 items · "));
    stage.run(Command::ToggleFlatten);
    assert!(!foot(&stage).contains("read in"));
}

#[test]
fn a_ring_shows_the_kinds_of_things_and_names_them() {
    let mut stage = files();
    let kinds = |stage: &Stage| stage.labels("img").pop().unwrap_or_default();
    assert_eq!(kinds(&stage), "Folders 50%, Code 25%, Text 25%");
    let all = stage.window.elements();
    let ring = all.iter().find(|el| el.key.as_deref() == Some("kinds"));
    assert_eq!(
        ring.unwrap().help.as_deref(),
        Some("Folders 50%\nCode 25%\nText 25%")
    );
    // It follows what is listed, and is gone where there is nothing to say or no room.
    stage.app().tab_mut().set_filter("txt");
    stage.rest();
    assert_eq!(kinds(&stage), "Text 100%");
    stage.run(Command::Computer);
    assert_eq!(kinds(&stage), "");
    let mut narrow = Stage::sized((400.0, 600.0), &["a.txt"]);
    narrow.app().sidebar.open = false;
    narrow.rest();
    assert_eq!(kinds(&narrow), "");
}
