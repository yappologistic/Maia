//! With the shells and programs of Linux and macOS.

use maia_base::tool::{Tool, Tools};

use super::*;

fn start(program: &str, arguments: &[&str]) -> Pty {
    let tool = Tool::program(Path::new(program))
        .unwrap()
        .args(arguments)
        .env("LESSHISTFILE", "-")
        .env("HOME", "/nowhere");
    Pty::start(tool, SIZE, Wake::none()).unwrap()
}

fn row(pty: &Pty, index: usize) -> String {
    text(pty).lines().nth(index).unwrap_or_default().to_owned()
}
/// Whether the process of this number has not ended, or was not waited for.
fn is_there(number: &str) -> bool {
    let kill = Tools::system().tool("kill").unwrap();
    kill.args(["-0", number]).run().unwrap().ok()
}

/// A plain shell that reads no settings of anyone.
fn plain_shell() -> Program {
    Program::new("/bin/bash").args(["--norc", "--noprofile", "--noediting"])
}

fn at_prompt(shells: &mut Shells) {
    wait_for("the prompt", || {
        let pty = shells.shown().unwrap().pty();
        pty.is_idle() && text(pty).ends_with('$') | text(pty).ends_with('#')
    });
}

#[test]
fn a_program_runs_and_ends() {
    let pty = start("/bin/sh", &["-c", "printf 'h\\303\\251llo'; exit 3"]);
    wait_for("the end", || pty.has_ended());
    assert_eq!(
        text(&pty),
        "héllo",
        "all it said is there by the time it ended"
    );
    // The terminal echoes what is typed, then cat writes it back.
    let pty = start("/bin/sh", &["-c", "echo $$ set; exec cat"]);
    wait_for("its number", || text(&pty).ends_with("set"));
    let said = text(&pty);
    let number = said.trim_end_matches(" set");
    pty.send(b"abc\r");
    wait_for("both", || text(&pty) == format!("{said}\nabc\nabc"));
    assert!(is_there(number));
    drop(pty);
    wait_for("it to be hung up and reaped", || !is_there(number));
    let pty = start(
        "/bin/sh",
        &[
            "-c",
            "read x; stty size; echo $TERM $COLORTERM ${COLUMNS-none}",
        ],
    );
    pty.resize(Size {
        columns: 33,
        rows: 7,
    });
    pty.send(b"\r");
    wait_for("its new size", || {
        text(&pty).ends_with("7 33\nxterm-256color truecolor none")
    });
}

/// A shell that left something running in the background is over when it ends itself.
#[test]
fn what_runs_on_in_the_background_does_not_keep_it_open() {
    let pty = start("/bin/sh", &["-c", "trap '' HUP; sleep 5 & echo bye"]);
    let begun = Instant::now();
    wait_for("the end", || pty.has_ended());
    assert!(begun.elapsed() < Duration::from_secs(3));
    assert_eq!(text(&pty), "bye");
}

/// One that ignores the hangup is killed, and nobody waits for it here.
#[test]
fn a_stubborn_program_is_killed() {
    let pty = start(
        "/bin/sh",
        &[
            "-c",
            "trap '' HUP; echo $$ set; while :; do sleep 0.1; done",
        ],
    );
    wait_for("the trap", || text(&pty).ends_with("set"));
    let said = text(&pty);
    let number = said.trim_end_matches(" set");
    let begun = Instant::now();
    drop(pty);
    assert!(begun.elapsed() < Duration::from_millis(200));
    wait_for("its end", || !is_there(number));
}

/// A program is told that its terminal closed, and may tidy up.
#[test]
fn closing_hangs_the_program_up() {
    let folder = TempFolder::new();
    let told = folder.path().join("told");
    let script = "trap 'echo yes > \"$0\"; exit' HUP; echo set; while :; do sleep 0.05; done";
    let pty = start("/bin/sh", &["-c", script, told.to_str().unwrap()]);
    wait_for("the trap", || text(&pty) == "set");
    drop(pty);
    wait_for("the hangup", || told.exists());
}

/// More input than the terminal holds arrives whole and in order, though the program is slow to
/// read it, and input without an end is refused.
#[test]
fn much_input_arrives_whole() {
    let folder = TempFolder::new();
    let copy = folder.path().join("copy");
    let pty = start(
        "/bin/sh",
        &[
            "-c",
            "stty raw -echo; echo go; sleep 0.2; head -c 300000 > \"$0\"; echo done",
            copy.to_str().unwrap(),
        ],
    );
    wait_for("raw input", || text(&pty).contains("go"));
    let sent: Vec<u8> = (0..300_000_u32).map(|n| b'a' + (n % 23) as u8).collect();
    assert!(sent.chunks(70_000).all(|part| pty.send(part)));
    wait_for("all of it", || text(&pty).contains("done"));
    assert!(std::fs::read(copy).unwrap() == sent);
    // Of a line that is too long macOS drops the rest, and says that it was taken.
    let deaf = start("/bin/sh", &["-c", "stty raw; echo deaf; exec sleep 60"]);
    wait_for("raw input", || text(&deaf).contains("deaf"));
    assert!(deaf.send(&vec![b'x'; 10 << 20]));
    assert!(!deaf.send(&vec![b'x'; 10 << 20]));
}

/// Output that never ends does not keep the interface from the screen, and wakes it only once
/// until it has looked.
#[test]
fn a_flood_leaves_room_for_the_interface() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let wakes = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&wakes);
    let wake = Wake::new(move || _ = count.fetch_add(1, Ordering::Relaxed));
    let tool = Tool::program(Path::new("/bin/sh"))
        .unwrap()
        .args(["-c", "yes 'a line of output that goes on and on'"]);
    let pty = Pty::start(tool, SIZE, wake).unwrap();
    wait_for("the flood", || pty.screen(|screen| screen.history()) > 1000);
    assert_eq!(wakes.load(Ordering::Relaxed), 1);
    let mut longest = Duration::ZERO;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(2));
        let begun = Instant::now();
        assert_eq!(pty.screen(Screen::view).lines.len(), 10);
        longest = longest.max(begun.elapsed());
    }
    assert!(
        longest < Duration::from_millis(100),
        "waited {longest:?} for the screen"
    );
    pty.set_shown(false);
    std::thread::sleep(Duration::from_millis(5));
    let before = wakes.load(Ordering::Relaxed);
    assert!(pty.is_fresh());
    wait_for("more of it", || pty.is_fresh());
    assert_eq!(
        wakes.load(Ordering::Relaxed),
        before,
        "hidden, it wakes nobody"
    );
}

#[test]
fn the_shell_goes_along_with_the_panel() {
    let folder = TempFolder::new();
    let (docs, odd) = (
        subfolder(&folder, "docs"),
        subfolder(&folder, r"it's \'; echo no; $HOME"),
    );
    let mut shells = Shells::new(plain_shell(), Wake::none());
    shells.open(panel(folder.path())).unwrap();
    at_prompt(&mut shells);
    let is_in = |shells: &mut Shells, folder: &Path| {
        let shell = shells.shown().unwrap();
        shell.pty().is_idle() && shell.pty().folder().as_deref() == Some(folder)
    };
    assert!(
        is_in(&mut shells, folder.path()),
        "started in the folder shown"
    );
    // A command that is half typed stays, and so does the shell until the next move after it.
    shells.shown().unwrap().text("echo half a com", false);
    shells.follow(panel(&docs));
    std::thread::sleep(Duration::from_millis(150));
    assert!(is_in(&mut shells, folder.path()));
    enter(&mut shells, "mand");
    wait_for("the whole of it", || {
        let shown = text(shells.shown().unwrap().pty());
        shown.lines().any(|line| line == "half a command")
    });
    at_prompt(&mut shells);
    shells.follow(panel(folder.path()));
    shells.follow(panel(&docs));
    wait_for("docs", || is_in(&mut shells, &docs));
    shells.follow(panel(&odd));
    wait_for("the odd one", || is_in(&mut shells, &odd));
    assert!(
        !text(shells.shown().unwrap().pty())
            .lines()
            .any(|line| line == "no")
    );
    // A view that is no folder leaves it where it is, and so does a program that runs.
    shells.follow(Panel {
        shows: Path::new("computer"),
        folder: None,
    });
    at_prompt(&mut shells);
    enter(&mut shells, "cat");
    wait_for("cat", || {
        let pty = shells.shown().unwrap().pty();
        !pty.is_idle() && text(pty).ends_with("cat")
    });
    let before = text(shells.shown().unwrap().pty());
    shells.follow(panel(&docs));
    std::thread::sleep(Duration::from_millis(100));
    let after = text(shells.shown().unwrap().pty());
    assert_eq!(after, before, "nothing is typed into a program");
    shells.shown().unwrap().key(
        Key::Character('d'),
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    );
    wait_for("cat to end", || shells.shown().unwrap().pty().is_idle());
    shells.follow(panel(&docs));
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        is_in(&mut shells, &odd),
        "it goes with the next move, not with one that was"
    );
}

/// It may be a shell within the shell, or one on another computer.
#[test]
fn lines_are_taken_one_by_one_by_whatever_is_not_told_of_them() {
    let folder = TempFolder::new();
    for (modes, taken) in [("", 2), ("\\033[?2004h", 0), ("\\033[?1049h", 0)] {
        let script = format!("printf 'a{modes}b'; exec cat");
        let program = maia_testkit::stand_in(folder.path(), "waits", &script);
        let mut shells = Shells::new(Program::new(program), Wake::none());
        shells.open(panel(folder.path())).unwrap();
        let shell = shells.shown().unwrap();
        wait_for("the program", || text(shell.pty()).ends_with('b'));
        assert_eq!(shell.lines_taken("one\r\n\r\ntwo\n"), taken, "{modes}");
        assert_eq!(shell.lines_taken("one"), 0);
    }
}

/// The shell itself waits here as it does at its prompt, but what is typed is not a command.
#[test]
fn nothing_is_typed_into_a_command_that_goes_on() {
    let folder = TempFolder::new();
    let docs = subfolder(&folder, "docs");
    let mut shells = Shells::new(plain_shell(), Wake::none());
    shells.open(panel(folder.path())).unwrap();
    at_prompt(&mut shells);
    for (begin, waits, rest) in [
        ("for i in 1; do", ">", "echo it was $i; done"),
        ("echo \"it was", ">", "1\""),
        ("read it", "read it", "1"),
        ("read -p 'Which? ' it", "Which?", "1"),
    ] {
        shells.follow(panel(folder.path()));
        wait_for("the start", || {
            let shell = shells.shown().unwrap();
            shell.pty().is_idle() && shell.pty().folder().as_deref() == Some(folder.path())
        });
        at_prompt(&mut shells);
        enter(&mut shells, begin);
        wait_for("the rest to be asked for", || {
            let pty = shells.shown().unwrap().pty();
            let is_next = pty.screen(|screen| !screen.before_cursor().contains(begin));
            is_next && text(pty).ends_with(waits)
        });
        let before = text(shells.shown().unwrap().pty());
        shells.follow(panel(&docs));
        std::thread::sleep(Duration::from_millis(150));
        let pty = shells.shown().unwrap().pty();
        assert_eq!(text(pty), before, "nothing is typed after {begin}");
        enter(&mut shells, rest);
        at_prompt(&mut shells);
        // It goes along again with the next move.
        shells.follow(panel(folder.path()));
        shells.follow(panel(&docs));
        wait_for("docs", || {
            shells.shown().unwrap().pty().folder().as_ref() == Some(&docs)
        });
        at_prompt(&mut shells);
        enter(&mut shells, "clear");
        wait_for("a clear screen", || {
            text(shells.shown().unwrap().pty()).lines().count() == 1
        });
    }
}

/// One whose prompt looks as if a command went on can say that it is a new one.
#[test]
fn a_marked_prompt_is_gone_from() {
    let folder = TempFolder::new();
    let docs = subfolder(&folder, "docs");
    let mut shells = Shells::new(plain_shell(), Wake::none());
    shells.open(panel(folder.path())).unwrap();
    at_prompt(&mut shells);
    enter(&mut shells, r"PS1='\e]133;A\a> ' PS2='\e]133;A;k=s\a> '");
    let asks = |shells: &mut Shells, times: usize| {
        wait_for("the prompt", || {
            let shown = text(shells.shown().unwrap().pty());
            let rows = shown.lines().filter(|line| line.starts_with('>'));
            rows.count() == times && shown.ends_with('>')
        });
    };
    asks(&mut shells, 1);
    enter(&mut shells, "echo '");
    asks(&mut shells, 2);
    let before = text(shells.shown().unwrap().pty());
    shells.follow(panel(&docs));
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(text(shells.shown().unwrap().pty()), before);
    enter(&mut shells, "'");
    asks(&mut shells, 3);
    shells.follow(panel(folder.path()));
    shells.follow(panel(&docs));
    let pty = shells.shown().unwrap().pty();
    let is_there = || pty.folder().as_ref() == Some(&docs);
    assert!(comes(is_there), "not in docs\n{}", state(pty));
}

/// By another path to the folder it is in, there is nowhere to go.
#[test]
fn a_link_to_the_same_folder_is_no_move() {
    let folder = TempFolder::new();
    let docs = subfolder(&folder, "docs");
    std::os::unix::fs::symlink(&docs, folder.path().join("link")).unwrap();
    let mut shells = Shells::new(plain_shell(), Wake::none());
    shells.open(panel(&docs)).unwrap();
    at_prompt(&mut shells);
    let before = text(shells.shown().unwrap().pty());
    shells.follow(panel(&folder.path().join("link")));
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(text(shells.shown().unwrap().pty()), before);
}

#[test]
fn shells_have_tabs() {
    let folder = TempFolder::new();
    let (docs, music) = (subfolder(&folder, "docs"), subfolder(&folder, "music"));
    let mut shells = Shells::new(plain_shell(), Wake::none());
    shells.open(panel(&docs)).unwrap();
    at_prompt(&mut shells);
    shells.open(panel(&music)).unwrap();
    at_prompt(&mut shells);
    let ids = |shells: &Shells| shells.list().iter().map(Shell::id).collect::<Vec<_>>();
    assert_eq!((ids(&shells), shells.shown_index()), (vec![0, 1], 1));
    shells.switch(true, panel(&music));
    assert_eq!(shells.shown_index(), 0, "round the end");
    // Shown again, it goes on from where it was; the panel's next move takes it along.
    shells.follow(panel(&music));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(shells.shown().unwrap().pty().folder(), Some(docs.clone()));
    shells.follow(panel(folder.path()));
    wait_for("the move", || {
        shells.shown().unwrap().pty().folder().as_deref() == Some(folder.path())
    });
    assert_eq!(
        shells.list()[1].pty().folder(),
        Some(music.clone()),
        "the hidden one stayed"
    );
    assert_eq!(
        shells.list_mut()[1].name(),
        &Name {
            full: music.display().to_string(),
            short: "music".to_owned()
        }
    );
    // Another opens after the one shown.
    shells.open(panel(&docs)).unwrap();
    assert_eq!((ids(&shells), shells.shown_index()), (vec![0, 2, 1], 1));
    shells.close(0, panel(&docs));
    assert_eq!(
        (ids(&shells), shells.shown_index()),
        (vec![2, 1], 0),
        "the one shown stays shown"
    );
    shells.close(0, panel(&docs));
    assert_eq!((ids(&shells), shells.shown_index()), (vec![1], 0));
    at_prompt(&mut shells);
    enter(&mut shells, "printf '\\033]0;a title\\007'");
    wait_for("the title", || {
        shells.list_mut()[0].name().full == "a title"
    });
    shells.open(panel(&docs)).unwrap();
    at_prompt(&mut shells);
    enter(&mut shells, "exit");
    wait_for("its end", || shells.close_ended(panel(&docs)));
    assert_eq!((ids(&shells), shells.shown_index()), (vec![1], 0));
    at_prompt(&mut shells);
    enter(&mut shells, "clear; echo $$");
    let mut number = String::new();
    wait_for("its number", || {
        number = row(shells.list()[0].pty(), 0);
        number.parse::<u32>().is_ok()
    });
    shells.close(0, panel(&docs));
    assert!(shells.is_empty() && shells.shown().is_none());
    shells.switch(false, panel(&docs));
    wait_for("nothing to run", || !is_there(&number));
}

#[test]
fn it_scrolls_back_and_finds() {
    let folder = TempFolder::new();
    let mut shells = Shells::new(plain_shell(), Wake::none());
    shells.resize(SIZE);
    shells.open(panel(folder.path())).unwrap();
    at_prompt(&mut shells);
    enter(&mut shells, "clear; seq 1 400");
    wait_for("the numbers", || {
        text(shells.shown().unwrap().pty()).contains("400\n")
    });
    at_prompt(&mut shells);
    let shell = shells.shown().unwrap();
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let scrolled = |shell: &mut Shell| shell.view().scrolled;
    shell.key(Key::PageUp, shift);
    shell.key(Key::PageUp, shift);
    assert_eq!(scrolled(shell), 18);
    shell.key(Key::PageDown, shift);
    assert_eq!(scrolled(shell), 9);
    shell.key(Key::Home, shift);
    let view = shell.view();
    assert!(view.scrolled == view.history && view.history >= 390);
    shell.wheel(-5, 0, 0, Modifiers::default());
    assert_eq!(scrolled(shell), view.history - 5);
    let mut search = Search::default();
    search.set_query("37");
    shell.search = Some(search);
    let count = |shell: &Shell| shell.search.as_ref().unwrap().count();
    let shown = |shell: &mut Shell| {
        let found = shell.search.as_ref().and_then(Search::current).unwrap();
        let view = shell.view();
        assert!(
            (view.first..view.first + 10).contains(&found.from.row),
            "scrolled to it"
        );
        shell
            .pty()
            .screen(|screen| screen.text(screen.line(found.from.row)))
    };
    shell.view();
    assert_eq!(
        (count(shell).as_str(), shown(shell).as_str()),
        ("14 of 14", "379"),
        "the newest first"
    );
    shell.step_search(true);
    assert_eq!(
        (count(shell).as_str(), shown(shell).as_str()),
        ("1 of 14", "37")
    );
    shell.step_search(false);
    shell.step_search(false);
    assert_eq!(
        (count(shell).as_str(), shown(shell).as_str()),
        ("13 of 14", "378")
    );
}

/// More output leaves the match shown on its text, and is searched a while later.
#[test]
fn a_search_goes_on_while_output_streams_in() {
    let mut shell = Shell::start(
        &Program::new("/bin/cat"),
        "/".into(),
        SIZE,
        0,
        &Wake::none(),
    )
    .unwrap();
    shell.text("one two one\r", false);
    wait_for("both lines", || {
        text(shell.pty()).matches("one two one").count() == 2
    });
    let mut search = Search::default();
    search.set_query("one");
    shell.search = Some(search);
    shell.view();
    shell.step_search(false);
    let before = shell.search.as_ref().unwrap().current();
    assert_eq!(shell.search.as_ref().unwrap().count(), "3 of 4");
    shell.text("one\r", false);
    wait_for("the new ones", || {
        text(shell.pty()).matches("one").count() == 6
    });
    shell.view();
    assert!(
        shell
            .look_again()
            .is_some_and(|rest| rest <= Duration::from_millis(250)),
        "it rests between two searches"
    );
    wait_for("the search", || {
        shell.view();
        shell.look_again().is_none()
    });
    let search = shell.search.as_mut().unwrap();
    assert_eq!(
        (search.count().as_str(), search.current()),
        ("3 of 6", before)
    );
    assert_eq!(
        search
            .on_rows(1, 2)
            .map(|(_, shown)| shown)
            .collect::<Vec<_>>(),
        [true, false]
    );
    search.set_query("ONE");
    shell.view();
    assert_eq!(shell.search.as_ref().unwrap().count(), "No matches");
}

#[test]
fn links_lead_to_files_that_are_there() {
    let folder = TempFolder::new();
    file(&folder, "src/lib.rs", "pub fn one() {}\n");
    let mut shell = Shell::start(
        &plain_shell(),
        folder.path().to_owned(),
        SIZE,
        0,
        &Wake::none(),
    )
    .unwrap();
    wait_for("the prompt", || {
        shell.pty().is_idle() && !text(shell.pty()).is_empty()
    });
    shell.text(
        "clear; printf 'see https://example.com/docs.\\nerror: src/lib.rs:2:5: oops\\nlook in src\\n\\033]8;;https://x.example/a\\033\\\\linked\\033]8;;-h\\033\\\\ bad\\033]8;;\\033\\\\\\n'\r",
        false,
    );
    wait_for("the lines", || row(shell.pty(), 3) == "linked bad");
    wait_for("the prompt", || shell.pty().is_idle());
    let first = shell.view().first;
    let mut look = |row: u64, column: usize| {
        let mut found = None;
        let begun = Instant::now();
        while found.is_none() && begun.elapsed() < Duration::from_millis(300) {
            found = shell.link(Place {
                row: first + row,
                column,
            });
        }
        found.map(|(span, goal)| (shell.pty().screen(|screen| screen.text(span)), goal))
    };
    let address = |text: &str, is_read| Goal::Address {
        address: text.to_owned(),
        is_read,
    };
    let path = |name: &str, is_folder, line| Goal::Path {
        path: folder.path().join(name),
        is_folder,
        line,
    };
    assert_eq!(
        look(0, 10),
        Some((
            "https://example.com/docs".to_owned(),
            address("https://example.com/docs", true)
        ))
    );
    assert_eq!(
        look(1, 12),
        Some((
            "src/lib.rs:2:5".to_owned(),
            path("src/lib.rs", false, Some(2))
        ))
    );
    assert_eq!(
        look(2, 9),
        Some(("src".to_owned(), path("src", true, None)))
    );
    assert_eq!(look(2, 5), None, "a word that is no file");
    assert_eq!(
        look(3, 2),
        Some(("linked".to_owned(), address("https://x.example/a", false)))
    );
    assert_eq!(look(3, 8), None, "an address that would be an option");
}

/// A relative path starts from the folder the shell said it is in, which on another machine or
/// in a container is not the one its process is in.
#[test]
fn a_path_starts_from_the_folder_the_shell_told() {
    let folder = TempFolder::new();
    file(&folder, "far/there.txt", "");
    let script = "printf '\\033]7;file://h%s/far\\007there.txt' \"$0\"; read x";
    let program = Program::new("/bin/sh");
    let program = program.args(["-c", script, folder.path().to_str().unwrap()]);
    let mut shell = Shell::start(&program, "/".into(), SIZE, 0, &Wake::none()).unwrap();
    wait_for("the text", || text(shell.pty()) == "there.txt");
    let mut found = None;
    wait_for("the file", || {
        found = shell.link(Place { row: 0, column: 3 });
        found.is_some()
    });
    let path = folder.path().join("far/there.txt");
    assert_eq!(
        found.unwrap().1,
        Goal::Path {
            path,
            is_folder: false,
            line: None
        }
    );
}

#[cfg(target_os = "linux")]
#[test]
fn ls_links_its_names() {
    let folder = TempFolder::new();
    file(&folder, "a b.txt", "x");
    file(&folder, "notes.md", "y");
    let pty = start(
        "/bin/ls",
        &[
            "--hyperlink=always",
            "--color=never",
            "-N",
            "-1",
            folder.path().to_str().unwrap(),
        ],
    );
    wait_for("the end", || pty.has_ended());
    assert_eq!(text(&pty), "a b.txt\nnotes.md");
    let path = |row, column| {
        pty.screen(|screen| screen.hyperlink(Place { row, column }))
            .map(|(address, _)| link::file_address(address.as_bytes()).unwrap())
    };
    assert_eq!(
        [path(0, 0), path(0, 6)],
        [
            Some(folder.path().join("a b.txt")),
            Some(folder.path().join("a b.txt"))
        ]
    );
    assert_eq!(
        [path(1, 3), path(1, 8), path(0, 7)],
        [Some(folder.path().join("notes.md")), None, None]
    );
}

#[test]
fn real_programs_hear_of_the_mouse() {
    let folder = TempFolder::new();
    let file = file(
        &folder,
        "lines.txt",
        &(1..=200)
            .map(|n| format!("line {n}\n"))
            .collect::<Vec<_>>()
            .concat(),
    );
    let none = Modifiers::default();
    let run = |program: &str, arguments: &[&str]| {
        Shell::start(
            &Program::new(program).args(arguments).args([&file]),
            folder.path().to_owned(),
            SIZE,
            0,
            &Wake::none(),
        )
        .unwrap()
    };
    let tracks = |shell: &Shell| shell.pty().screen(|screen| screen.mouse().is_wanted());
    if Path::new("/usr/bin/less").exists() {
        let mut less = run("/usr/bin/less", &["--mouse"]);
        wait_for("less", || tracks(&less) && row(less.pty(), 0) == "line 1");
        less.wheel(-3, 5, 5, none);
        wait_for("it to scroll", || row(less.pty(), 0) != "line 1");
        less.wheel(10, 5, 5, none);
        wait_for("it to scroll back", || row(less.pty(), 0) == "line 1");
        assert!(
            !less.mouse(
                MouseEvent::Press(Button::Left),
                0,
                0,
                Modifiers {
                    shift: true,
                    ..none
                }
            ),
            "Shift selects"
        );
        less.text("q", false);
        wait_for("its end", || less.pty().has_ended());
        assert!(!tracks(&less));
        // Without the mouse, the wheel moves through a full-screen program with the arrow keys.
        let mut less = run("/usr/bin/less", &[]);
        wait_for("less", || {
            less.pty().screen(|screen| screen.is_alternate()) && row(less.pty(), 0) == "line 1"
        });
        less.wheel(-3, 5, 5, none);
        wait_for("it to scroll", || row(less.pty(), 0) == "line 4");
    }
    if Path::new("/usr/bin/vim").exists() {
        let mut vim = run(
            "/usr/bin/vim",
            &["-u", "NONE", "-i", "NONE", "-n", "-N", "-c", "set mouse=a"],
        );
        wait_for("vim", || tracks(&vim) && row(vim.pty(), 0) == "line 1");
        assert!(vim.mouse(MouseEvent::Press(Button::Left), 2, 5, none));
        assert!(vim.mouse(MouseEvent::Release(Button::Left), 2, 5, none));
        std::thread::sleep(Duration::from_millis(100));
        vim.text("iX", false);
        vim.key(Key::Escape, none);
        wait_for("the X where it was clicked", || {
            row(vim.pty(), 5) == "liXne 6"
        });
        vim.text(":q!\r", false);
        wait_for("its end", || vim.pty().has_ended());
    }
}

/// A selection begins at a cell and is taken further, and typing or another size ends neither
/// more nor less than it should.
#[test]
fn text_is_selected() {
    let mut shell = Shell::start(
        &Program::new("/bin/cat"),
        "/".into(),
        SIZE,
        0,
        &Wake::none(),
    )
    .unwrap();
    shell.text("one two three", false);
    wait_for("the text", || text(shell.pty()) == "one two three");
    let at = |column| Place { row: 0, column };
    shell.select(at(6), false);
    shell.select(at(2), true);
    assert_eq!(
        shell.selected_text().as_deref(),
        Some("e two"),
        "from right to left"
    );
    shell.select_word(at(9));
    assert_eq!(shell.selected_text().as_deref(), Some("three"));
    shell.select_line(at(9));
    assert_eq!(shell.selected_text().as_deref(), Some("one two three"));
    shell.resize(Size {
        columns: 5,
        rows: 5,
    });
    assert_eq!(shell.selection(), None);
}
