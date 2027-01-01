use maia_base::meant::Meant;
use maia_base::the_bin;
use maia_ops::administrator::Errand;

use super::*;
use crate::files::Way;
use crate::tab::{Moment, Reach, Step};

/// On a slow disk the list of the folder one leaves stays in sight for a while.
#[test]
fn keys_on_the_way_into_a_folder_do_nothing_to_the_one_before() {
    let mut stage = Stage::new(&["Box/", "a.txt", "b.txt"]);
    stage.select(&["Box"]);
    let all = [
        &[Command::Trash][..],
        &[Command::SelectAll, Command::Trash],
        &[Command::InvertSelection, Command::Cut],
        &[Command::Activate, Command::Duplicate],
    ];
    for then in all {
        stage.window.update(|app, tx| {
            app.run(Command::Activate, tx);
            assert!(!app.tab().is_here(), "it was read at once");
            app.tab_mut().step(Step::By(1), Reach::One);
            for command in then {
                app.run(*command, tx);
            }
        });
        stage.rest();
        assert_eq!(stage.names(), [] as [&str; 0]);
        assert_eq!((stage.trashed(), stage.copied()), (0, String::new()));
        stage.run(Command::Back);
        assert_eq!(stage.names(), ["Box", "a.txt", "b.txt"]);
        assert_eq!(stage.chosen(), ["Box"]);
    }
}

#[test]
fn what_a_filter_found_first_is_renamed_and_does_not_get_out_of_sight() {
    let mut stage = Stage::new(&["a.txt", "server.log"]);
    stage.press("ctrl f");
    stage.write("log");
    assert_eq!(stage.names(), ["server.log"]);
    stage.press("f2");
    stage.write("badge");
    stage.press("enter");
    stage.comes_to("the new name", |stage| stage.names() == ["badge.log"]);
    assert_eq!(stage.chosen(), ["badge.log"]);
    // It takes the whole name, and the filter would hide it.
    stage.press("f2");
    stage.press("ctrl a");
    stage.write("badge");
    stage.press("enter");
    stage.comes_to("all of them", |stage| stage.names() == ["a.txt", "badge"]);
    assert_eq!(stage.chosen(), ["badge"]);
}

#[test]
fn what_a_filter_found_and_opened_is_still_in_hand_when_all_are_shown_again() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "server.log"]);
    let Some(out) = stage.application("reader", "Reader", "text/plain") else {
        return;
    };
    stage.press("ctrl f");
    stage.write("b");
    assert_eq!(stage.names(), ["b.txt"]);
    stage.press("enter");
    assert!(stage.written(&out).contains("b.txt"));
    stage.press("escape");
    assert_eq!(stage.names(), ["a.txt", "b.txt", "server.log"]);
    assert_eq!(stage.chosen(), ["b.txt"]);
}

#[test]
fn a_new_folder_is_seen_and_named_though_a_filter_would_hide_it() {
    let mut stage = Stage::new(&["a.txt", "server.log"]);
    stage.press("ctrl f");
    stage.write("log");
    stage.press("ctrl shift n");
    stage.comes_to("the new folder", |stage| stage.names().len() == 3);
    stage.write("Old");
    stage.press("enter");
    stage.comes_to("its name", |stage| stage.is("Old"));
    assert_eq!(stage.names(), ["Old", "a.txt", "server.log"]);
}

/// A copy may take an hour, and Return would open it in place of what was looked for since.
#[test]
fn a_filter_typed_while_something_is_made_stays() {
    let mut stage = Stage::new(&["lamp.txt", "in/other.txt"]);
    let (from, into) = (stage.path("in/other.txt"), stage.path(""));
    stage.window.update(|app, _| {
        app.bring(vec![from], into, Way::Copy);
        app.tab_mut().set_filter("lamp");
    });
    stage.comes_to("the copy", |stage| stage.is("other.txt"));
    assert_eq!(stage.names(), ["lamp.txt"]);
    let tab = stage.app().tab();
    assert_eq!((tab.filter.text.as_str(), tab.targets().len()), ("lamp", 0));
}

#[test]
fn a_new_folder_is_made_and_named() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::NewFolder);
    assert!(
        stage.app().underway.rename.is_some(),
        "its name is not asked for"
    );
    stage.write("Lamps");
    stage.press("enter");
    assert!(stage.is("Lamps") && !stage.is("New folder"));
    assert_eq!(stage.chosen(), ["Lamps"]);
}

/// What was typed stays, and another part of it is chosen each time.
#[test]
fn rename_pressed_again_chooses_the_next_part_of_the_name() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.press("down");
    stage.press("f2");
    stage.write("b");
    let mut chosen = || {
        stage.press("f2");
        let edit = &stage.app().underway.rename.as_ref().unwrap().edit;
        let part = edit.anchor.min(edit.focus)..edit.anchor.max(edit.focus);
        edit.text.get(part).unwrap().to_owned()
    };
    assert_eq!([chosen(), chosen(), chosen()], ["b", "b.txt", "txt"]);
}

/// What has another name now is chosen in the tab it was given it in, and in no other.
#[test]
fn a_name_that_is_taken_on_the_way_to_another_tab_is_chosen_in_its_own() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "in/x.txt"]);
    let within = stage.path("in");
    let panel = stage.app().panels.active();
    stage
        .window
        .update(move |app, _| app.new_tab(panel, Moment::new(within), false));
    stage.rest();
    stage.select(&["a.txt"]);
    stage.run(Command::Rename);
    stage.write("c");
    stage.run(Command::NextTab);
    assert_eq!(stage.names(), ["x.txt"]);
    stage.run(Command::PrevTab);
    stage.comes_to("the new name", |stage| stage.is("c.txt"));
    assert_eq!(stage.chosen(), ["c.txt"]);
}

#[test]
fn a_name_that_is_taken_as_its_tab_closes_changes_nothing_in_the_one_beside_it() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    stage.select(&["b.txt"]);
    stage.run(Command::DuplicateTab);
    stage.select(&["a.txt"]);
    stage.run(Command::Rename);
    stage.write("c");
    stage.run(Command::CloseTab);
    stage.comes_to("the new name", |stage| stage.names() == ["b.txt", "c.txt"]);
    assert_eq!(stage.chosen(), ["b.txt"]);
}

/// The tab it is typed in says whether that is a name in an archive, not the one gone to.
#[test]
fn a_name_that_is_taken_on_the_way_into_an_archive_is_given_and_the_other_way_round() {
    let mut stage = Stage::new(&["a.txt", "in/x.txt", "in/y.txt"]);
    if !stage.lend(&["bsdtar", "7z"]) {
        return;
    }
    assert!(stage.done_by("bsdtar", &["-a", "-cf", "all.zip", "in"]));
    let within = stage.path("all.zip/in");
    let panel = stage.app().panels.active();
    stage
        .window
        .update(move |app, _| app.new_tab(panel, Moment::new(within), false));
    stage.run(Command::Refresh);
    stage.select(&["a.txt"]);
    stage.run(Command::Rename);
    stage.write("c");
    stage.run(Command::NextTab);
    stage.comes_to("the archive", |stage| stage.names() == ["x.txt", "y.txt"]);
    assert!(stage.path("c.txt").exists() && !stage.path("a.txt").exists());
    stage.select(&["x.txt"]);
    stage.run(Command::Rename);
    stage.write("z");
    stage.run(Command::PrevTab);
    stage.rest();
    assert!(stage.app().files.transfers.ended.is_empty());
    stage.run(Command::NextTab);
    stage.comes_to("the new name", |stage| stage.names() == ["y.txt", "z.txt"]);
}

/// The folder can be read again in the moment in which the person goes to another tab. That the list
/// is a new one then is no reason to keep the field.
#[test]
fn a_name_is_given_on_the_way_to_another_tab_while_the_folder_is_read() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    stage.run(Command::NewTab);
    stage.select(&["a.txt"]);
    stage.run(Command::Rename);
    stage.write("c");
    let tab = stage.app().tab_mut();
    tab.view = std::sync::Arc::new((*tab.view).clone());
    stage.run(Command::PrevTab);
    assert!(stage.app().underway.rename.is_none(), "the field is left");
    stage.comes_to("the new name", |stage| stage.names() == ["b.txt", "c.txt"]);
}

/// Going elsewhere takes the name. What was gone to stays chosen, in this list and in the other.
#[test]
fn a_press_elsewhere_takes_the_name_and_keeps_what_was_pressed() {
    let mut stage = Stage::sized((1600.0, 1000.0), &["a.txt", "b.txt"]);
    stage.click(&stage.item("a.txt"));
    stage.run(Command::Rename);
    stage.write("c");
    stage.click(&stage.item("b.txt"));
    stage.comes_to("the new name", |stage| stage.names() == ["b.txt", "c.txt"]);
    assert_eq!(stage.chosen(), ["b.txt"]);
    stage.run(Command::SplitRight);
    let left = stage.item("b.txt");
    stage.run(Command::FocusNextPanel);
    stage.click(&stage.item("c.txt"));
    stage.run(Command::Rename);
    stage.write("d");
    stage.click(&left);
    stage.comes_to("the new name", |stage| stage.names() == ["b.txt", "d.txt"]);
    assert_eq!(stage.chosen(), ["b.txt"]);
}

/// It is of a kind that opens, and typing leaves that to it.
#[test]
fn a_new_file_keeps_its_extension_when_it_is_named() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::NewFile);
    stage.write("Notes");
    stage.press("enter");
    assert!(stage.is("Notes.txt") && !stage.is("New file.txt"));
}

#[test]
fn what_is_copied_is_named_and_told_once() {
    let mut stage = Stage::new(&["a.txt", "into/"]);
    let (file, into) = (stage.path("a.txt"), stage.path("into"));
    stage.app().tab_mut().choose_path(&file);
    stage.run(Command::Copy);
    assert!(stage.shows("Copied a.txt"));
    let id = stage.app().panels.active();
    let moment = Moment::new(into);
    stage.window.update(move |app, _| app.go(id, moment));
    stage.rest();
    stage.run(Command::Paste);
    stage.comes_to("it is there", |stage| stage.is("into/a.txt"));
    let told: Vec<String> = stage
        .app()
        .notices
        .all()
        .iter()
        .map(|it| it.words.clone())
        .collect();
    assert_eq!(told, ["Copied a.txt to into"]);
}

#[test]
fn a_name_that_is_taken_is_refused_where_it_is_typed() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    stage.press("down");
    stage.run(Command::Rename);
    // The end of the name is not chosen, so it stays.
    stage.write("b");
    stage.press("enter");
    assert!(stage.app().underway.rename.is_some());
    stage.write("c");
    stage.press("enter");
    assert!(
        stage.is("bc.txt") && !stage.is("a.txt"),
        "{:?}",
        stage.app().underway.rename
    );
}

#[test]
fn the_trash_takes_files_and_gives_them_back() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    stage.press("down");
    stage.press("delete");
    assert!(!stage.is("a.txt"));
    assert_eq!(stage.names(), ["b.txt"]);
    assert!(stage.shows(concat!("Moved a.txt to ", the_bin!())));
    stage.run(Command::Undo);
    assert!(stage.is("a.txt"));
}

#[test]
fn what_needs_a_choice_says_so() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    let all = [
        (Command::Copy, "copy"),
        (Command::Cut, "cut"),
        (Command::Duplicate, "duplicate"),
        (Command::Trash, "delete"),
        (Command::DeletePermanent, "delete"),
        (Command::Rename, "rename"),
    ];
    for (command, what) in all {
        assert!(!stage.app().can(command), "{command:?}");
        stage.run(command);
        let words = format!("Choose what to {what} first");
        assert!(stage.shows(&words), "{words}");
    }
    stage.run(Command::Computer);
    assert!(!stage.app().can(Command::Copy));
}

#[test]
fn the_keyboard_goes_on_when_the_trash_takes_a_file_again() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt"]);
    stage.select(&["b.txt"]);
    stage.press("delete");
    assert!(!stage.is("b.txt"));
    stage.run(Command::Undo);
    assert!(stage.is("b.txt"));
    stage.run(Command::Redo);
    assert!(!stage.is("b.txt"));
    assert_eq!(stage.app().tab().targets(), [stage.path("c.txt")]);
}

#[test]
fn deleting_for_good_asks_first() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    stage.press("down");
    stage.run(Command::DeletePermanent);
    assert!(stage.is("a.txt") && stage.shows("This cannot be undone"));
    stage.click("ask/no");
    assert!(stage.is("a.txt"));
    stage.run(Command::DeletePermanent);
    stage.click("ask/0");
    assert!(!stage.is("a.txt") && stage.is("b.txt"));
}

/// Not even the trash would have it then.
#[test]
fn deleting_as_administrator_says_first_that_it_is_for_good() {
    let mut stage = Stage::new(&["a.txt"]);
    let what = vec![Meant::now(stage.path("a.txt"))];
    stage.app().ask_administrator(Errand::Delete(what));
    stage.rest();
    stage.sees("Delete “a.txt” for good as administrator?");
    stage.sees("This cannot be undone");
    stage.click("administrator/no");
    assert!(stage.is("a.txt") && !stage.shows("as administrator?"));
}

/// The question comes a moment later, and nothing takes back what the administrator did.
#[test]
fn enter_does_nothing_as_administrator_and_runs_no_program() {
    fn focused(stage: &Stage) -> String {
        let all = stage.window.elements().into_iter();
        all.filter(|el| el.focused)
            .filter_map(|el| el.key)
            .collect()
    }
    let mut stage = Stage::new(&["a.txt"]);
    let (from, to) = (stage.path("a.txt"), stage.path("b.txt"));
    let errand = Errand::Rename(from.clone(), to);
    stage.app().ask_administrator(errand);
    stage.rest();
    stage.sees("Rename “a.txt” as administrator?");
    assert!(focused(&stage).ends_with("administrator/no"));
    stage.press("enter");
    assert!(!stage.shows("as administrator?") && stage.is("a.txt"));

    stage.app().ask_run(&from);
    stage.rest();
    stage.sees("Run “a.txt”?");
    assert!(focused(&stage).ends_with("ask/no"));
    stage.press("enter");
    assert!(!stage.shows("Run “a.txt”?") && stage.window.state.notices.all().is_empty());
}

#[test]
fn what_is_copied_can_be_pasted_beside_itself() {
    let mut stage = Stage::new(&["a.txt", "into/"]);
    let file = stage.path("a.txt");
    stage.app().tab_mut().choose_path(&file);
    stage.run(Command::Duplicate);
    assert_eq!(stage.names().len(), 3);
    assert_eq!(std::fs::read(stage.path("a (1).txt")).unwrap(), b"a.txt");
}

#[test]
fn a_copy_stands_beside_its_file_wherever_that_is_listed() {
    let mut stage = Stage::new(&["one/a.txt", "two/a.txt"]);
    stage.run(Command::ToggleFlatten);
    stage.run(Command::SelectAll);
    stage.run(Command::Duplicate);
    stage.comes_to("each has its copy", |stage| {
        stage.is("one/a (1).txt") && stage.is("two/a (1).txt")
    });
    assert!(!stage.is("a.txt"), "nothing in the folder above them");
}

#[test]
fn what_comes_after_is_chosen_when_something_is_taken_away() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt", "d.txt"]);
    stage.select(&["b.txt"]);
    stage.press("delete");
    stage.comes_to("it is gone", |stage| !stage.is("b.txt"));
    assert_eq!(
        (stage.names().len(), stage.chosen()),
        (3, vec!["c.txt".to_owned()])
    );
    // One that is asked about goes only once that is answered.
    stage.press("shift delete");
    assert_eq!(stage.chosen(), ["c.txt"]);
    stage.click("ask/0");
    stage.comes_to("it is gone", |stage| !stage.is("c.txt"));
    assert_eq!(stage.chosen(), ["d.txt"]);
    stage.press("delete");
    stage.comes_to("it is gone", |stage| !stage.is("d.txt"));
    assert_eq!(
        stage.chosen(),
        ["a.txt"],
        "the last one hands on to the one before"
    );
}

#[test]
fn a_list_of_everything_below_has_what_was_made_there() {
    let mut stage = Stage::new(&["in/deep/one.txt", "two.txt", "three.txt"]);
    stage.run(Command::ToggleFlatten);
    assert_eq!(stage.names(), ["one.txt", "three.txt", "two.txt"]);
    stage.select(&["three.txt"]);
    let (from, into) = (stage.path("two.txt"), stage.path("in/deep"));
    let app = stage.app();
    app.transfer(vec![from], into, false, maia_ops::Conflict::KeepBoth);
    stage.comes_to("both are listed", |stage| {
        stage.names() == ["one.txt", "three.txt", "two.txt", "two.txt"]
    });
    assert_eq!(stage.chosen(), ["three.txt"], "the rest stays as it is");
    assert!(stage.app().tab().flat);
}

#[test]
fn what_is_carried_says_whether_it_is_a_folder() {
    let mut stage = Stage::new(&["a.txt", "in/b.txt"]);
    let panel = stage.app().panels.active();
    let tab = stage.app().tab();
    let ids = tab.view.items.clone();
    let is_folder = |id: &u32| stage.window.state.carried(panel, *id).unwrap().is_folder;
    assert_eq!(ids.iter().map(is_folder).collect::<Vec<_>>(), [true, false]);
}

#[test]
fn undo_is_offered_for_the_last_change_only() {
    let offers = |stage: &Stage| -> Vec<(String, Option<Command>)> {
        let all = stage.window.state.notices.all().iter();
        all.map(|it| (it.words.clone(), it.offer.as_ref().map(|(_, of)| *of)))
            .collect()
    };
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt"]);
    let moved = |name: &str| format!("Moved {name} to {}", maia_base::words::THE_BIN);
    for name in ["a.txt", "b.txt"] {
        let path = stage.path(name);
        stage.app().trash(vec![path]);
        stage.rest();
        assert_eq!(offers(&stage), [(moved(name), Some(Command::Undo))]);
    }
    stage.run(Command::Undo);
    let it = format!("Move b.txt to {}", maia_base::words::THE_BIN);
    let undone = [(format!("Undid “{it}”"), Some(Command::Redo))];
    assert_eq!(offers(&stage), undone);
    stage.run(Command::Redo);
    let redone = [(format!("Redid “{it}”"), Some(Command::Undo))];
    assert_eq!(offers(&stage), redone);
    // Making something says nothing, and yet it is what Undo is about now.
    stage.run(Command::NewFolder);
    stage.press("escape");
    assert_eq!(offers(&stage), []);
}

#[test]
fn a_folder_that_is_copied_and_pasted_at_once_stands_twice() {
    let mut stage = Stage::new(&["in/b.txt", "to/c.txt"]);
    stage.select(&["in"]);
    stage.run(Command::Copy);
    stage.run(Command::Paste);
    stage.comes_to("a second one", |stage| stage.is("in (1)/b.txt"));
    // Another folder that is chosen takes it in.
    stage.select(&["to"]);
    stage.run(Command::Paste);
    stage.comes_to("one in the other", |stage| stage.is("to/in/b.txt"));
}

/// A share of Windows has the name of another computer in its address, and such an address is not
/// followed when it comes from elsewhere. What stands for one here is a path that is no whole one.
#[test]
fn what_was_copied_here_is_pasted_whatever_its_address() {
    let mut stage = Stage::new(&["a.txt"]);
    let far = vec![PathBuf::from("nas/photos/a.jpg")];
    let address = maia_base::uri::from_path(&far[0]);
    assert_eq!(maia_base::uri::to_path(&address), None);
    stage.app().note_copied(&far, false);
    stage.board.set_offer(crate::clipboard::offer(&far, false));
    stage.run(Command::Paste);
    // It was looked for, and no text file was made of its path.
    stage.sees("a.jpg");
    let there = std::fs::read_dir(stage.path("")).unwrap();
    assert_eq!(there.count(), 1);
    // Copied by somebody else, as another window of Maia, it is not even looked for, and it is not
    // the text with its path that is pasted.
    for offer in [
        rune::ClipboardOffer::new()
            .mime("text/uri-list", address)
            .text("nas/photos/a.jpg"),
        crate::clipboard::offer(&far, true),
    ] {
        let mut stage = Stage::new(&["a.txt"]);
        stage.board.set_offer(offer);
        stage.run(Command::Paste);
        stage.sees("There is nothing to paste");
        let there = std::fs::read_dir(stage.path("")).unwrap();
        assert_eq!(there.count(), 1);
    }
}

/// `name` on the clipboard as the file manager of Windows puts it there.
fn of_another_program(stage: &Stage, name: &str, note: Option<&[u8]>) -> rune::ClipboardOffer {
    let list = maia_base::uri::from_path(&stage.path(name));
    let offer = rune::ClipboardOffer::new().mime("text/uri-list", list);
    match note {
        Some(note) => offer.mime("x-test/cut-note", note),
        None => offer,
    }
}

const MOVE: Option<&[u8]> = Some(&[2, 0, 0, 0]);

#[test]
fn what_another_program_cut_moves_once_and_can_be_undone() {
    let mut stage = Stage::new(&["a.txt", "to/"]);
    let cut = of_another_program(&stage, "a.txt", MOVE);
    stage.board.set_offer(cut);
    // Where it is already it stays, and it is still cut.
    stage.run(Command::Paste);
    stage.sees("Already in that folder");
    stage.go("to");
    stage.run(Command::Paste);
    stage.comes_to("it moved", |stage| {
        stage.is("to/a.txt") && !stage.is("a.txt")
    });
    // Another file of that name is none that anybody cut.
    std::fs::write(stage.path("a.txt"), "another").unwrap();
    stage.run(Command::Paste);
    stage.sees("There is nothing to paste");
    assert_eq!(std::fs::read(stage.path("a.txt")).unwrap(), b"another");
    std::fs::remove_file(stage.path("a.txt")).unwrap();
    stage.run(Command::Undo);
    stage.comes_to("it is back", |stage| {
        stage.is("a.txt") && !stage.is("to/a.txt")
    });
}

#[test]
fn what_another_program_cut_asks_before_it_takes_a_name() {
    let mut stage = Stage::new(&["a.txt", "to/a.txt"]);
    std::fs::write(stage.path("to/a.txt"), "there before").unwrap();
    let cut = of_another_program(&stage, "a.txt", MOVE);
    stage.go("to");
    stage.board.set_offer(cut);
    stage.run(Command::Paste);
    stage.sees("Replace");
    assert_eq!(
        std::fs::read(stage.path("to/a.txt")).unwrap(),
        b"there before"
    );
    assert!(stage.is("a.txt"));
}

#[test]
fn without_a_plain_word_that_it_was_cut_it_is_copied() {
    let notes: [Option<&[u8]>; 5] = [
        None,
        Some(&[5, 0, 0, 0]),
        Some(&[3, 0, 0, 0]),
        Some(&[2]),
        Some(b""),
    ];
    for note in notes {
        let mut stage = Stage::new(&["a.txt", "to/"]);
        let copied = of_another_program(&stage, "a.txt", note);
        stage.go("to");
        stage.board.set_offer(copied);
        stage.run(Command::Paste);
        stage.comes_to("a copy", |stage| stage.is("to/a.txt"));
        stage.rest();
        assert!(stage.is("a.txt"), "{note:?}");
        assert!(stage.board.read_format("text/uri-list").is_some());
    }
}

#[test]
fn a_cut_that_came_while_the_clipboard_was_read_moves_nothing_that_was_copied() {
    let mut stage = Stage::new(&["copied.txt", "cut.txt", "to/"]);
    let lists = ["copied.txt", "cut.txt"].map(|name| maia_base::uri::from_path(&stage.path(name)));
    // Whoever reads the note does so after something else was cut.
    let is_cut = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (now, later, order) = (
        is_cut.clone(),
        is_cut.clone(),
        std::sync::atomic::Ordering::Relaxed,
    );
    let list = move || Some(lists[usize::from(now.load(order))].clone().into_bytes());
    let note = move || {
        later.store(true, order);
        Some(vec![2, 0, 0, 0])
    };
    let offer = rune::ClipboardOffer::new()
        .mime_lazy("text/uri-list", list)
        .mime_lazy("x-test/cut-note", note);
    stage.go("to");
    stage.board.set_offer(offer);
    // The board looked at everything once as it took it.
    is_cut.store(false, order);
    stage.run(Command::Paste);
    stage.comes_to("a copy", |stage| stage.is("to/copied.txt"));
    stage.rest();
    assert!(stage.is("copied.txt") && stage.is("cut.txt"));
}

#[test]
fn a_cut_of_which_some_cannot_be_pasted_moves_nothing() {
    let mut stage = Stage::new(&["a.txt", "to/"]);
    let near = maia_base::uri::from_path(&stage.path("a.txt"));
    let list = format!("{near}\r\nfile://nas/photos/b.jpg\r\n");
    let offer = rune::ClipboardOffer::new()
        .mime("text/uri-list", list)
        .mime("x-test/cut-note", [2, 0, 0, 0]);
    stage.go("to");
    stage.board.set_offer(offer);
    stage.run(Command::Paste);
    stage.comes_to("a copy", |stage| stage.is("to/a.txt"));
    stage.rest();
    assert!(stage.is("a.txt"));
    assert!(stage.board.read_format("text/uri-list").is_some());
}
