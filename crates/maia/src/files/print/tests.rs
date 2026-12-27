use maia_config::Command;

use super::*;
use crate::tests::Stage;

/// Stand-ins for the programs of CUPS with two printers; `lp` writes what it is told.
fn cups(stage: &Stage) -> PathBuf {
    let out = stage.folder.path().join("lp.out");
    let programs = [
        ("lpstat", "case \"$*\" in *-d*) echo 'system default destination: Office';; *) printf 'Hall\\nOffice\\n';; esac".to_owned()),
        ("lp", format!("printf '%s\\n' \"$@\" > '{0}.part'; mv '{0}.part' '{0}'", out.display())),
    ];
    for (name, text) in programs {
        stage.tool(name, &text);
    }
    out
}

#[test]
fn files_go_to_the_printer_that_is_chosen() {
    if !can::PRINTERS {
        return;
    }
    let mut stage = Stage::new(&["a.pdf"]);
    stage.select(&["a.pdf"]);
    stage.run(Command::Print);
    assert!(stage.shows("Printing needs CUPS"));
    let out = cups(&stage);
    stage.run(Command::Print);

    assert!(stage.shows("Hall") && stage.shows("Usual"));
    // The usual one is chosen. Up goes to the other, right makes it two copies.
    stage.press("up");
    stage.press("right");
    stage.press("enter");
    let given = stage.written(&out);
    assert!(given.contains("Hall") && given.contains("a.pdf"), "{given}");
    assert!(given.contains('2'), "{given}");
    assert!(stage.app().over.dialog.is_none());
}

#[test]
fn copies_are_asked_for_where_maia_prints_them_itself() {
    let mut stage = Stage::new(&["a.pdf"]);
    let printers = Printers {
        names: vec!["Office".to_owned()],
        default: Some(0),
    };
    let file = stage.path("a.pdf");
    stage.app().show_print(vec![file], Some(printers));
    stage.rest();
    assert!(stage.shows("Office"));
    assert_eq!(stage.shows("Copies"), can::PRINTERS);
}

#[test]
fn what_cannot_be_printed_is_not_sent() {
    let mut stage = Stage::new(&["song.mp3"]);
    cups(&stage);
    stage.select(&["song.mp3"]);
    stage.run(Command::Print);
    assert!(stage.shows("song.mp3 cannot be printed as it is"));
    assert!(stage.app().over.dialog.is_none());
}

#[test]
fn without_a_printer_there_is_nothing_to_send() {
    let mut stage = Stage::new(&["a.txt"]);
    let file = stage.path("a.txt");
    stage
        .app()
        .show_print(vec![file], Some(Printers::default()));
    stage.rest();
    assert!(stage.shows("No printer is set up"));
    stage.click("print/yes");
    assert!(stage.app().over.dialog.is_some());
    stage.click("print/no");
    assert!(stage.app().over.dialog.is_none());
}
