use super::*;

/// The folder and what is chosen in it, for every tab of every panel.
fn tabs(stage: &mut Stage) -> Vec<(String, Vec<String>)> {
    let app = stage.app();
    let leaves = app.panels.tree.leaves();
    let panels = leaves.iter().filter_map(|id| app.panels.get(*id));
    let name = |path: &std::path::PathBuf| path.file_name().unwrap().display().to_string();
    panels
        .flat_map(crate::panel::Panel::tabs)
        .map(|tab| (name(&tab.path), tab.targets().iter().map(name).collect()))
        .collect()
}

fn tab(name: &str, chosen: &[&str]) -> (String, Vec<String>) {
    let chosen = chosen.iter().map(|&name| name.to_owned());
    (name.to_owned(), chosen.collect())
}

fn files() -> Stage {
    Stage::new(&["one/a.txt", "one/b.txt", "one/inner/", "two/c.txt"])
}

#[test]
fn files_open_their_folder_in_a_tab_a_panel_and_a_window() {
    let mut stage = files();
    stage.go("one");
    stage.select(&["a.txt", "b.txt", "inner"]);
    stage.press("ctrl enter");
    let own = tab("one", &["inner", "a.txt", "b.txt"]);
    let new = [own, tab("one", &["a.txt", "b.txt"]), tab("inner", &[])];
    let mut wanted = new.to_vec();
    wanted.sort();
    // Tabs behind the one in front are read when there is time.
    stage.wait_until(|stage| {
        let mut found = tabs(stage);
        found.sort();
        found == wanted
    });

    let mut stage = files();
    stage.go("one");
    stage.select(&["b.txt"]);
    stage.run(Command::OpenInRightSplit);
    let same = tab("one", &["b.txt"]);
    assert_eq!(tabs(&mut stage), [same.clone(), same]);
    assert_eq!(stage.app().panels.count(), 2);

    let out = stage.folder.path().join("window.out");
    let script = format!(
        "echo \"$@\" > '{0}.part'\nmv '{0}.part' '{0}'",
        out.display()
    );
    stage.tool("maia", &script);
    stage.run(Command::OpenInNewWindow);
    let file = stage.path("one/b.txt");
    assert_eq!(
        stage.written(&out).trim(),
        format!("--window {}", file.display())
    );
}

#[test]
fn the_menu_of_a_file_says_where_it_opens() {
    let mut stage = files();
    stage.go("one");
    let key = stage.item("a.txt");
    stage.right_click(&key);
    let line = stage.called("menuitem", "Open In");
    stage.click(&line);
    let line = stage.called("menuitem", "New Tab");
    stage.click(&line);
    stage.wait_until(|stage| tabs(stage).get(1) == Some(&tab("one", &["a.txt"])));
}

#[test]
fn the_wheel_button_shows_where_an_item_of_many_folders_is() {
    let mut stage = files();
    stage.run(Command::ToggleFlatten);
    let key = stage.item("c.txt");
    stage.press_with(&key, rune::PointerButton::Middle);
    let app = stage.app();
    assert_eq!(app.panels.now().tabs().len(), 2);
    assert!(app.tab().flat, "the list stays in front");
    stage.run(Command::NextTab);
    assert_eq!(stage.names(), ["c.txt"]);
    assert_eq!(stage.chosen(), ["c.txt"]);
}
