use maia_config::Command;

use crate::tab::Moment;
use crate::tests::Stage;

/// A window with `secret.zip`, or `secret.7z`, which even hides its names; both open with "sesame".
fn stage(archive: &str) -> Option<Stage> {
    let mut stage = Stage::new(&["letters/a.txt", "letters/b.txt"]);
    if !stage.lend(&["bsdtar", "7z"]) {
        return None;
    }
    // Made elsewhere: one that is made here is known to open.
    let mut args = vec!["a", "-psesame", archive, "letters"];
    args.extend(archive.ends_with("7z").then_some("-mhe=on"));
    assert!(stage.done_by("7z", &args));
    stage.run(Command::Refresh);
    assert!(stage.is(archive));
    Some(stage)
}

#[test]
fn a_job_goes_on_once_the_password_is_right() {
    let Some(mut stage) = stage("secret.zip") else {
        return;
    };
    let archive = stage.path("secret.zip");
    std::fs::remove_dir_all(stage.path("letters")).unwrap();
    stage.app().tab_mut().choose_path(&archive);
    stage.run(Command::ExtractHere);
    assert!(stage.shows("“secret.zip” is locked"));
    assert!(!stage.is("letters/a.txt"));
    stage.write("wrong");
    stage.press("enter");
    stage.rest();
    assert!(stage.shows("That was not the password. Try again."));
    stage.write("sesame");
    stage.press("enter");
    stage.rest();
    assert!(stage.app().over.dialog.is_none() && stage.is("letters/a.txt"));
    assert!(
        stage.app().files.transfers.ended.is_empty(),
        "no failure is told"
    );
}

#[test]
fn a_job_asks_for_the_password_after_the_dialog_that_is_open() {
    let Some(mut stage) = stage("secret.zip") else {
        return;
    };
    let archive = stage.path("secret.zip");
    std::fs::remove_dir_all(stage.path("letters")).unwrap();
    stage.app().tab_mut().choose_path(&archive);
    // At once, so that the job ends after the dialog is open.
    stage.window.update(|app, tx| {
        app.run(Command::ExtractHere, tx);
        app.run(Command::SaveLayout, tx);
    });
    stage.rest();
    assert!(!stage.shows("“secret.zip” is locked"));
    stage.write("work");
    stage.press("enter");
    stage.sees("“secret.zip” is locked");
    stage.write("sesame");
    stage.press("enter");
    stage.rest();
    assert!(stage.is("letters/a.txt"));
}

#[test]
fn a_second_press_does_not_close_the_password_of_a_job_unseen() {
    for way in ["escape", "a click on Cancel"] {
        let Some(mut stage) = stage("secret.zip") else {
            return;
        };
        let archive = stage.path("secret.zip");
        stage.app().tab_mut().choose_path(&archive);
        stage.window.update(|app, tx| {
            app.run(Command::ExtractHere, tx);
            app.run(Command::SaveLayout, tx);
        });
        stage.rest();
        stage.press("escape");
        stage.sees("“secret.zip” is locked");
        let press = |stage: &mut Stage| match way {
            "escape" => stage.press(way),
            _ => stage.click("password/no"),
        };
        press(&mut stage);
        stage.rest();
        assert!(stage.shows("“secret.zip” is locked"), "{way}");
        stage.pause();
        press(&mut stage);
        stage.rest();
        assert!(!stage.shows("“secret.zip” is locked"), "{way}");
    }
}

#[test]
fn a_locked_archive_asks_when_it_is_looked_into() {
    let Some(mut stage) = stage("secret.7z") else {
        return;
    };
    let (archive, panel) = (stage.path("secret.7z"), stage.app().panels.active());
    stage
        .window
        .update(move |app, _| app.go(panel, Moment::new(archive)));
    stage.rest();
    assert!(stage.shows("The password is needed to see what is in it."));
    // Closed, it stays closed until it is asked for.
    stage.press("escape");
    assert!(stage.app().over.dialog.is_none() && stage.shows("This archive is locked"));
    stage.click("unlock");
    for wrong in ["one", "two"] {
        stage.write(wrong);
        stage.press("enter");
        stage.rest();
        assert!(stage.shows("Try again."), "after {wrong}");
    }
    stage.write("sesame");
    stage.press("enter");
    stage.rest();
    assert_eq!(stage.names(), ["letters"]);
}
