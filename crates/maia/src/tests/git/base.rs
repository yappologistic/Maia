use super::*;

/// The letters at the ends of the rows in front, by name.
fn marks(stage: &Stage) -> Vec<String> {
    let tab = stage.window.state.tab();
    let look = &stage.window.state.look;
    tab.view
        .items
        .iter()
        .filter_map(|&id| {
            let mark = tab.mark_of(id)?;
            let sign = crate::git::sign_of_mark(look, mark);
            Some(format!("{} {}", tab.item(id)?.text(), sign.word))
        })
        .collect()
}

#[test]
fn the_number_of_changes_at_the_foot_leads_to_the_page_to_commit_them() {
    let mut stage = Stage::harbor(demo::changed);
    let chip = format!("changes/{}", stage.app().panels.active());
    let many = stage.app().tab().status().unwrap().counts().paths;
    let said = format!("{many} changes");
    assert!(many > 1 && stage.labels("button").contains(&said));
    stage.click(&chip);
    assert!(stage.shows("Stage All"));
    let is_there = stage.labels("button").contains(&said);
    assert!(!is_there, "the page has the number");
}

#[test]
fn lists_mark_what_changed_and_folders_that_lead_there() {
    let mut stage = Stage::harbor(demo::changed);
    assert_eq!(
        marks(&stage),
        [
            "data Changes inside",
            "docs Changes inside",
            "src Changes inside",
            "notes.txt Not tracked"
        ]
    );
    assert!(stage.shows("U"), "a row has its letter");
    stage.go("harbor/src");
    assert_eq!(marks(&stage), ["main.rs Modified", "tide.rs Modified"]);
    stage.go("harbor/docs");
    assert_eq!(marks(&stage), ["pier Changes inside", "watch.md Staged"]);
    stage.go("harbor/data");
    assert_eq!(marks(&stage), ["arrivals.csv Renamed"]);
    // The menu of the folder leads to a search of the project.
    let search = |stage: &mut Stage| {
        stage.run(Command::ContextMenu);
        let has = stage.labels("menuitem").contains(&"Search Code".to_owned());
        stage.press("escape");
        has
    };
    assert!(search(&mut stage));
    stage.go("");
    assert!(!search(&mut stage));
    stage.go("harbor/data");
    // Every view has them.
    for stop in crate::list::STOPS {
        stage.app().set_zoom(stop);
        stage.rest();
        let elements = stage.window.elements();
        let mut labels = elements.iter().filter_map(|el| el.label.as_deref());
        assert!(labels.any(|label| label == "Renamed"), "{stop}");
    }
    stage.go("");
    assert_eq!(marks(&stage), [""; 0], "outside of a work tree");
}

#[test]
fn marks_follow_the_files_and_the_index() {
    let mut stage = Stage::harbor(demo::clean);
    assert_eq!(marks(&stage), [""; 0]);
    stage.write_file("README.md", "changed\n");
    until(&mut stage, |stage| marks(stage) == ["README.md Modified"]);
    stage.git(&["add", "README.md"]);
    until(&mut stage, |stage| marks(stage) == ["README.md Staged"]);
}

#[test]
fn what_was_stopped_part_way_is_said_beside_the_branch() {
    let mut stage = Stage::harbor(demo::in_conflict);
    assert!(stage.shows("Merging"));
    stage.git(&["merge", "--abort"]);
    until(&mut stage, |stage| !stage.shows("Merging"));
}

#[test]
fn ignored_files_are_faint_or_gone_or_like_others_as_the_settings_say() {
    let mut stage = Stage::harbor(demo::changed);
    let faint = |stage: &Stage| {
        let tab = stage.window.state.tab();
        let ids = tab
            .view
            .items
            .iter()
            .copied()
            .filter(|id| tab.is_faint(*id));
        ids.map(|id| tab.item(id).unwrap().text().into_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(faint(&stage), ["target", "harbor.log"]);
    let count = stage.names().len();
    stage.app().settings.git_ignored = IgnoredFiles::Hide;
    stage.rest();
    assert_eq!(stage.names().len(), count - 2);
    assert!(!stage.names().contains(&"target".to_owned()));
    // It is as empty of them on the way in, and an ignored folder shows what is in it.
    stage.go("harbor/target/debug");
    assert_eq!(stage.names(), ["harbor"]);
    stage.go("harbor");
    assert_eq!(stage.names().len(), count - 2);
    stage.app().settings.git_ignored = IgnoredFiles::Show;
    stage.rest();
    assert_eq!(stage.names().len(), count);
    assert_eq!(faint(&stage), [""; 0]);
}

#[test]
fn only_changed_files_are_listed_until_it_is_asked_again() {
    let mut stage = Stage::harbor(demo::changed);
    let all = stage.names();
    stage.press("apart shift g");
    assert_eq!(stage.names(), ["data", "docs", "src", "notes.txt"]);
    assert_eq!(stage.said(), "Showing only changed files");
    assert_eq!(stage.app().is_on(Command::OnlyChanged), Some(true));
    // On through the folders of the same repository.
    stage.go("harbor/src");
    assert_eq!(stage.names(), ["main.rs", "tide.rs"]);
    // It goes by what git says now.
    stage.write_file("src/lamp.rs", "// dark\n");
    until(&mut stage, |stage| stage.names().len() == 3);
    stage.go("harbor");
    stage.run(Command::OnlyChanged);
    assert_eq!(stage.names(), all);
    assert_eq!(stage.said(), "Showing every file");
    stage.run(Command::OnlyChanged);
    stage.go("");
    assert_eq!(stage.names(), ["harbor"], "elsewhere it ends");
    stage.run(Command::OnlyChanged);
    assert_eq!(stage.app().is_on(Command::OnlyChanged), Some(false));
}

#[test]
fn a_clean_folder_says_that_nothing_changed() {
    let mut stage = Stage::harbor(demo::clean);
    stage.run(Command::OnlyChanged);
    assert!(stage.shows("Nothing changed here"));
}

#[test]
fn the_foot_names_the_branch_and_opens_its_menu() {
    let mut stage = Stage::harbor(demo::clean);
    let id = stage.app().panels.active();
    assert!(stage.shows("main") && stage.shows("\u{2191}1"));
    stage.click(&format!("branch/{id}"));
    // It hangs from the name, which stays in sight, and lets the files be seen.
    let menu = stage.rect("branches");
    let name = stage.rect(&format!("branch/{id}"));
    assert!(menu[1] + menu[3] <= name[1], "{menu:?} covers {name:?}");
    assert!(stage.shows("Push 1") && stage.shows("README.md"));
    stage.press("escape");
    stage.go("");
    assert!(!stage.shows("\u{2191}1"));
}

#[test]
fn the_menu_is_there_at_once_and_stays_at_its_line() {
    let mut stage = Stage::harbor(demo::clean);
    stage.run(Command::GitBranches);
    stage.press("escape");
    // One that is newer than all, which comes above them once it is read.
    stage.git(&["branch", "aaa", "main"]);
    // The key comes before what is read then, however fast git is.
    let down = Stage::key_of("down");
    stage.window.update(|app, tx| {
        app.branch_menu(None, tx);
        assert!(app.dialog_key(&down, tx));
    });
    stage.window.frame(1.0 / 60.0);
    assert!(stage.shows("fix/lamp"));
    until(&mut stage, |stage| stage.shows("aaa"));
    stage.press("enter");
    until(&mut stage, |stage| {
        stage.git(&["branch", "--show-current"]) == "fix/lamp"
    });
}

#[test]
fn the_menu_switches_makes_renames_and_deletes_branches() {
    let mut stage = Stage::harbor(demo::clean);
    stage.run(Command::GitBranches);
    for words in [
        "Branches",
        "main",
        "feature/tides",
        "fix/lamp",
        "Pull",
        "Push 1",
        "Fetch",
    ] {
        assert!(stage.shows(words), "{words}");
    }
    stage.write("fix");
    stage.press("enter");
    assert_eq!(stage.git(&["branch", "--show-current"]), "fix/lamp");
    until(&mut stage, |stage| stage.shows("fix/lamp"));
    // A name that is not there becomes a branch.
    stage.run(Command::GitBranches);
    stage.write("night");
    assert!(stage.shows("New branch “night”"));
    stage.press("down");
    stage.press("enter");
    assert_eq!(stage.git(&["branch", "--show-current"]), "night");
    // Another name for it.
    stage.run(Command::GitBranches);
    stage.press("f2");
    stage.write("dawn");
    stage.press("enter");
    assert_eq!(stage.git(&["branch", "--show-current"]), "dawn");
    // One with commits that no other has is only deleted when that is known.
    stage.git(&["switch", "-q", "main"]);
    stage.run(Command::GitBranches);
    stage.write("fix");
    stage.press("menu");
    for words in [
        "Switch to It",
        "Compare with main",
        "Merge into main",
        "Delete",
    ] {
        assert!(stage.shows(words), "{words}");
    }
    stage.press("escape");
    for _ in 0..3 {
        stage.window.key(rune::KeyEvent {
            key: rune::Key::Backspace,
            mods: rune::Mods::default(),
        });
    }
    stage.rest();
    // The current one first, then the others by when they were worked on: dawn, fix/lamp.
    let lines = |stage: &Stage| stage.git(&["branch", "--format=%(refname:short)"]);
    assert_eq!(lines(&stage), "dawn\nfeature/tides\nfix/lamp\nmain");
    stage.press("down");
    stage.press("delete");
    assert!(stage.shows("Delete dawn?"));
    // The button is red, though what is lost is asked about once more and Return presses it.
    let all = stage.window.elements();
    let is_yes = |key: &String| key.ends_with("branches/yes");
    let yes = all.iter().find(|el| el.key.as_ref().is_some_and(is_yes));
    let red = stage.app().look.colors.danger;
    assert_eq!(yes.and_then(|el| el.effective_fill), Some(red));
    stage.press("escape");
    assert!(lines(&stage).contains("dawn"));
    // The second press of a double one is no answer, nor is Delete itself.
    stage.strike("delete");
    stage.strike("enter");
    stage.press("delete");
    assert!(lines(&stage).contains("dawn") && stage.shows("Delete dawn?"));
    stage.pause();
    stage.press("enter");
    until(&mut stage, |stage| !lines(stage).contains("dawn"));
    until(&mut stage, |stage| !stage.shows("dawn"));
    stage.press("menu");
    take(&mut stage, "Delete");
    until(&mut stage, |stage| stage.shows("Delete fix/lamp?"));
    stage.pause();
    stage.click("branches/yes");
    until(&mut stage, |stage| {
        stage.shows("Delete fix/lamp all the same?")
    });
    stage.click("refusal/delete");
    assert_eq!(lines(&stage), "feature/tides\nmain");
}

#[test]
fn stashes_are_applied_and_dropped_from_the_menu() {
    let mut stage = Stage::harbor(demo::changed);
    stage.run(Command::GitBranches);
    stage.write("shorter");
    stage.press("enter");
    for words in ["Apply", "Apply and Drop", "Drop\u{2026}"] {
        assert!(stage.shows(words), "{words}");
    }
    stage.press("a");
    stage.press("enter");
    let text = std::fs::read_to_string(stage.path("harbor/README.md")).unwrap();
    assert_eq!(text, "# Harbor\n\nKeeps the lamp lit.\n");
    assert_eq!(stage.git(&["stash", "list"]).lines().count(), 1);
    stage.press("enter");
    stage.press("d");
    stage.press("enter");
    assert!(stage.shows("Drop stash@{0}?"));
    stage.click("confirm/yes");
    assert_eq!(stage.git(&["stash", "list"]), "");
}

#[test]
fn what_is_chosen_is_shared_and_ignored() {
    let mut stage = Stage::harbor(demo::clean);
    stage.pick("README.md");
    stage.run(Command::CopyWebLink);
    let head = stage.git(&["rev-parse", "HEAD"]);
    let link = format!("https://github.com/example/harbor/blob/{head}/README.md");
    assert_eq!(stage.copied(), link);
    assert!(
        stage
            .said()
            .starts_with("Copied the link, but this commit isn't pushed")
    );
    stage.run(Command::CopyCodeBlocks);
    assert!(
        stage
            .copied()
            .starts_with("README.md\n```markdown\n# Harbor")
    );
    assert_eq!(stage.said(), "Copied 1 file as code blocks");
    stage.run(Command::GitIgnore);
    let said = stage.said();
    assert!(said.contains("git still tracks README.md"), "{said}");
    let lines = || std::fs::read_to_string(stage.path("harbor/.gitignore")).unwrap();
    assert!(lines().contains("/README.md"));
    stage.run(Command::GitIgnoreExt);
    let lines = std::fs::read_to_string(stage.path("harbor/.gitignore")).unwrap();
    assert!(lines.contains("*.md"));
}

#[test]
fn a_web_link_is_opened_with_the_desktops_own_tool() {
    let mut stage = Stage::harbor(demo::clean);
    let Some(asked) = opens_pages(&stage) else {
        return;
    };
    stage.pick("src");
    stage.run(Command::OpenWebLink);
    let asked = stage.written(&asked);
    assert!(
        asked.starts_with("https://github.com/example/harbor/tree/"),
        "{asked}"
    );
    assert!(asked.trim_end().ends_with("/src"));
}

#[test]
fn outside_of_a_repository_the_commands_are_off() {
    let mut stage = Stage::new(&["a.txt"]);
    let app = stage.app();
    for command in [
        Command::GitHistory,
        Command::GitChanges,
        Command::GitBranches,
        Command::GitSearch,
        Command::OnlyChanged,
        Command::CopyWebLink,
        Command::OpenWebLink,
        Command::GitIgnore,
        Command::GitIgnoreExt,
    ] {
        assert!(!app.can(command), "{command:?}");
    }
    assert!(app.can(Command::CopyCodeBlocks));
    assert!(app.can(Command::GitHubProfile));
}

#[test]
fn outside_of_a_repository_the_commands_say_so() {
    for command in [
        Command::GitHistory,
        Command::GitSearch,
        Command::GitBranches,
        Command::OnlyChanged,
        Command::CopyWebLink,
        Command::GitIgnore,
    ] {
        let mut stage = Stage::new(&["a.txt"]);
        stage.select(&["a.txt"]);
        stage.run(command);
        assert!(stage.shows("Not in a git repository"), "{command:?}");
    }
}

#[test]
fn a_repositorys_own_programs_run_only_when_the_person_agrees() {
    let mut stage = Stage::harbor(demo::clean);
    let ran = stage.folder.path().join("ran");
    let filter = format!("touch '{}'; cat", ran.display());
    stage.git(&["config", "filter.odd.smudge", &filter]);
    stage.git(&["config", "filter.odd.clean", "cat"]);
    stage.write_file(".gitattributes", "*.rs filter=odd\n");
    let switch = |stage: &mut Stage| {
        stage.run(Command::GitBranches);
        stage.write("fix");
        stage.press("enter");
    };
    switch(&mut stage);
    assert!(stage.shows("Run this repository's own programs?"));
    assert!(stage.shows(&filter));
    assert!(stage.shows("filter.odd.smudge, when files are read or written"));
    stage.click("refusal/no");
    assert_eq!(stage.git(&["branch", "--show-current"]), "main");
    assert!(!ran.exists());
    switch(&mut stage);
    stage.click("refusal/run");
    assert_eq!(stage.git(&["branch", "--show-current"]), "fix/lamp");
    assert!(ran.exists());
    // They were agreed to; the same ones are not asked about again.
    stage.run(Command::GitBranches);
    stage.write("feature");
    stage.press("enter");
    assert_eq!(stage.git(&["branch", "--show-current"]), "feature/tides");
}

#[test]
fn trouble_is_said_in_gits_words() {
    let mut stage = Stage::harbor(demo::changed);
    stage.write_file("src/lamp.rs", "// mine\n");
    stage.run(Command::GitBranches);
    stage.write("fix");
    stage.press("enter");
    assert!(stage.shows("Couldn't switch to fix/lamp"));
    assert_eq!(stage.git(&["branch", "--show-current"]), "main");
}

fn dress(app: &mut App) {
    app.desktop_is(true);
}

#[test]
fn a_face_is_a_picture_only_when_pictures_are_wanted() {
    let mut stage = Stage::harbor(demo::clean);
    dress(stage.app());
    let status = stage.app().tab().status().cloned().unwrap();
    let ask = |stage: &mut Stage| {
        let faces = &stage.app().git.faces;
        faces.of_author("7+ada@users.noreply.github.com", "", status.repository())
    };
    assert!(ask(&mut stage).is_none());
    // One blue pixel.
    let png = "\\211\\120\\116\\107\\015\\012\\032\\012\\000\\000\\000\\015\\111\\110\\104\\122\\000\\000\\000\\001\\000\\000\\000\\001\\010\\002\\000\\000\\000\\220\\167\\123\\336\\000\\000\\000\\014\\111\\104\\101\\124\\170\\234\\143\\060\\155\\171\\002\\000\\002\\217\\001\\236\\236\\014\\227\\232\\000\\000\\000\\000\\111\\105\\116\\104\\256\\102\\140\\202";
    let folder = stage.folder.path().to_owned();
    program(&folder, "curl", &format!("printf '{png}\\n200'"));
    stage.app().settings.github_pictures = true;
    stage.rest();
    until(&mut stage, |stage| ask(stage).is_some());
    stage.app().settings.github_pictures = false;
    stage.rest();
    assert!(ask(&mut stage).is_none());
}

#[test]
fn a_tree_of_only_changed_files_goes_down_to_them() {
    let mut stage = Stage::harbor(demo::changed);
    let app = stage.app();
    app.set_zoom(crate::list::STOPS[1]);
    let all = app.tab().paths(app.tab().view.items.clone());
    let folders = all.into_iter().filter(|path| path.is_dir());
    for folder in folders {
        app.tab_mut().unfold(&folder, true);
    }
    app.tab_mut().show_only_changed(true);
    stage.rest();
    assert_eq!(
        stage.names(),
        [
            "data",
            "arrivals.csv",
            "docs",
            "pier",
            "watch.md",
            "src",
            "main.rs",
            "tide.rs",
            "notes.txt"
        ]
    );
}
