use super::*;

/// A window with a `gh` that answers for an invented person, one of whose repositories is here.
fn at_github() -> Stage {
    let mut stage = Stage::harbor(demo::clean);
    let folder = stage.folder.path().to_owned();
    demo::person(&folder.join("answers")).unwrap();
    let head = stage.git(&["rev-parse", "HEAD"]);
    let lately = folder.join("answers/lately.json");
    let text = std::fs::read_to_string(&lately).unwrap();
    let text = text.replace("4be1a0c2d3e4f5061728394a5b6c7d8e9f001122", &head);
    std::fs::write(&lately, text).unwrap();
    stage.git(&[
        "remote",
        "set-url",
        "origin",
        "git@github.com:ada-lovelace/harbor.git",
    ]);
    program(
        &folder,
        "gh",
        &format!(
            "cd '{}'; echo asked >> asked\ncase $* in\n*'id=U_example') cat lately.json;;\n\
             *graphql*) cat who.json;;\n*) exit 1;; esac",
            folder.join("answers").display()
        ),
    );
    program(&folder, "xdg-open", "echo \"$1\" > \"$0.asked\"");
    let state = stage.app().engines.around.state.clone();
    std::fs::create_dir_all(&state).unwrap();
    let root = stage.path("harbor");
    std::fs::write(state.join("projects"), format!("{}\n", root.display())).unwrap();
    stage.go("");
    stage.run(Command::GitHubProfile);
    until(&mut stage, |stage| stage.shows("Ada Lovelace"));
    stage
}

fn asked(stage: &Stage) -> usize {
    let asked = stage.folder.path().join("answers/asked");
    std::fs::read_to_string(asked).unwrap().lines().count()
}

#[test]
fn the_page_shows_a_person_their_year_and_what_they_did() {
    let mut stage = at_github();
    for words in [
        "@ada-lovelace · she/her",
        "At the pier until noon",
        "The Harbour Office",
        "ada.example",
        "Joined December 2015",
        "1,204 followers · 12 following",
        "Organisations",
        "Languages",
        "1,318 contributions in the last year",
        "Read when the ships are due",
        "Released Harbor 0.2.0",
        "Updated just now",
    ] {
        assert!(stage.shows(words), "{words}");
    }
    // It is asked for again only when one asks for that.
    let before = asked(&stage);
    stage.run(Command::Refresh);
    until(&mut stage, |stage| asked(stage) > before);
    stage.press("escape");
    assert!(stage.shows("Ada Lovelace"), "there is no list behind it");
}

#[test]
fn what_is_on_this_computer_opens_here_and_the_rest_on_the_web() {
    let mut stage = at_github();
    // The first commit is in the work tree here: its files are known, and Enter shows it.
    until(&mut stage, |stage| stage.shows("src/ships.rs"));
    assert!(stage.shows("On this computer at ~/harbor"));
    stage.press("enter");
    until(&mut stage, |stage| {
        let app = &stage.window.state;
        let reader = crate::git::reader_in(app, app.panels.active());
        let told = reader.and_then(|reader| reader.told());
        told.is_some_and(|told| told.subject == "Read when the ships are due")
    });
    let root = stage.path("harbor");
    assert_eq!(stage.app().tab().path, root);
    stage.run(Command::Back);
    until(&mut stage, |stage| stage.shows("Ada Lovelace"));
    let opened = stage.folder.path().join("tools/xdg-open.asked");
    let was_opened = |words: &str| {
        let opened = std::fs::read_to_string(&opened).unwrap_or_default();
        opened.contains(words)
    };
    stage.press("down");
    until(&mut stage, |stage| !stage.shows("On this computer"));
    stage.press("enter");
    until(&mut stage, |_| was_opened("/tables/commit/7e14d3f5"));
    // And on the web when that is asked for.
    stage.press("home");
    stage.press("o");
    until(&mut stage, |_| was_opened("/harbor/commit/"));
    stage.click("github/site");
    until(&mut stage, |_| was_opened("https://ada.example"));
}

#[test]
fn without_gh_it_says_what_to_do() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::GitHubProfile);
    until(&mut stage, |stage| {
        stage.shows("once GitHub's gh is installed")
    });
    assert!(stage.shows("Try Again"));
    stage.run(Command::Back);
    assert_eq!(stage.names(), ["a.txt"]);
}
