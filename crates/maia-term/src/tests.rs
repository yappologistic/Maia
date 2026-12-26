//! Real programs on real terminals, and what the pane does with them.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::tool::Tool;

use super::*;

/// A folder of its own for a test, gone after it.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("maia-term-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn folder(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(
            begun.elapsed() < Duration::from_secs(10),
            "waited too long for {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

const SIZE: Size = Size {
    columns: 60,
    rows: 10,
};

fn start(program: &str, arguments: &[&str]) -> Pty {
    let tool = Tool::program(Path::new(program))
        .unwrap()
        .args(arguments)
        .env("LESSHISTFILE", "-")
        .env("HOME", "/nowhere");
    Pty::start(tool, SIZE, Wake::none()).unwrap()
}

/// The rows of a screen that have text.
fn text(pty: &Pty) -> String {
    pty.screen(|screen| {
        let view = screen.view();
        let from = Place {
            row: view.first,
            column: 0,
        };
        let to = Place {
            row: view.first + view.lines.len() as u64 - 1,
            column: 5000,
        };
        screen.text(Span { from, to }).trim_end().to_owned()
    })
}

fn row(pty: &Pty, index: usize) -> String {
    text(pty).lines().nth(index).unwrap_or_default().to_owned()
}

/// A plain shell that reads no settings of anyone.
fn plain_shell() -> Program {
    let arguments = ["--norc", "--noprofile", "--noediting"]
        .map(Into::into)
        .to_vec();
    Program {
        path: "/bin/bash".into(),
        arguments,
    }
}

fn panel(folder: &Path) -> Panel<'_> {
    Panel {
        shows: folder,
        folder: Some(folder),
    }
}

fn at_prompt(shells: &mut Shells) {
    wait_for("the prompt", || {
        let pty = shells.shown().unwrap().pty();
        pty.is_idle() && text(pty).ends_with('$') | text(pty).ends_with('#')
    });
}

fn enter(shells: &mut Shells, command: &str) {
    let shell = shells.shown().unwrap();
    shell.text(command, false);
    shell.key(Key::Enter, Modifiers::default());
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
    let pty = start("/bin/cat", &[]);
    pty.send(b"abc\r");
    wait_for("both", || text(&pty) == "abc\nabc");
    let process = PathBuf::from(format!("/proc/{}", pty.pid()));
    assert!(process.exists());
    drop(pty);
    wait_for("it to be hung up and reaped", || !process.exists());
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
        &["-c", "trap '' HUP; echo set; while :; do sleep 0.1; done"],
    );
    wait_for("the trap", || text(&pty) == "set");
    let process = PathBuf::from(format!("/proc/{}", pty.pid()));
    let begun = Instant::now();
    drop(pty);
    assert!(begun.elapsed() < Duration::from_millis(200));
    wait_for("its end", || !process.exists());
}

/// A program is told that its terminal closed, and may tidy up.
#[test]
fn closing_hangs_the_program_up() {
    let folder = Folder::new("hangup");
    let told = folder.0.join("told");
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
    let folder = Folder::new("input");
    let copy = folder.0.join("copy");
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
    let deaf = start("/bin/sleep", &["60"]);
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
    let folder = Folder::new("follow");
    let (docs, odd) = (
        folder.folder("docs"),
        folder.folder(r"it's \'; echo no; $HOME"),
    );
    let mut shells = Shells::new(plain_shell(), Wake::none());
    shells.open(panel(&folder.0)).unwrap();
    at_prompt(&mut shells);
    let is_in = |shells: &mut Shells, folder: &Path| {
        let shell = shells.shown().unwrap();
        shell.pty().is_idle() && shell.pty().folder().as_deref() == Some(folder)
    };
    assert!(is_in(&mut shells, &folder.0), "started in the folder shown");
    // A command that is half typed stays, and so does the shell until the next move after it.
    shells.shown().unwrap().text("echo half a com", false);
    shells.follow(panel(&docs));
    std::thread::sleep(Duration::from_millis(150));
    assert!(is_in(&mut shells, &folder.0));
    enter(&mut shells, "mand");
    wait_for("the whole of it", || {
        let shown = text(shells.shown().unwrap().pty());
        shown.lines().any(|line| line == "half a command")
    });
    at_prompt(&mut shells);
    shells.follow(panel(&folder.0));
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

/// The shell itself waits here as it does at its prompt, but what is typed is not a command.
#[test]
fn nothing_is_typed_into_a_command_that_goes_on() {
    let folder = Folder::new("goes-on");
    let docs = folder.folder("docs");
    let mut shells = Shells::new(plain_shell(), Wake::none());
    shells.open(panel(&folder.0)).unwrap();
    at_prompt(&mut shells);
    for (begin, waits, rest) in [
        ("for i in 1; do", ">", "echo it was $i; done"),
        ("echo \"it was", ">", "1\""),
        ("read it", "read it", "1"),
        ("read -p 'Which? ' it", "Which?", "1"),
    ] {
        shells.follow(panel(&folder.0));
        wait_for("the start", || {
            let shell = shells.shown().unwrap();
            shell.pty().is_idle() && shell.pty().folder().as_ref() == Some(&folder.0)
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
        shells.follow(panel(&folder.0));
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
    let folder = Folder::new("marked");
    let docs = folder.folder("docs");
    let mut shells = Shells::new(plain_shell(), Wake::none());
    shells.open(panel(&folder.0)).unwrap();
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
    shells.follow(panel(&folder.0));
    shells.follow(panel(&docs));
    wait_for("docs", || {
        shells.shown().unwrap().pty().folder().as_ref() == Some(&docs)
    });
}

/// By another path to the folder it is in, there is nowhere to go.
#[test]
fn a_link_to_the_same_folder_is_no_move() {
    let folder = Folder::new("same");
    let docs = folder.folder("docs");
    std::os::unix::fs::symlink(&docs, folder.0.join("link")).unwrap();
    let mut shells = Shells::new(plain_shell(), Wake::none());
    shells.open(panel(&docs)).unwrap();
    at_prompt(&mut shells);
    let before = text(shells.shown().unwrap().pty());
    shells.follow(panel(&folder.0.join("link")));
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(text(shells.shown().unwrap().pty()), before);
}

#[test]
fn shells_have_tabs() {
    let folder = Folder::new("tabs");
    let (docs, music) = (folder.folder("docs"), folder.folder("music"));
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
    shells.follow(panel(&folder.0));
    wait_for("the move", || {
        shells.shown().unwrap().pty().folder().as_ref() == Some(&folder.0)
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
    let process = PathBuf::from(format!("/proc/{}", shells.list()[0].pty().pid()));
    shells.close(0, panel(&docs));
    assert!(shells.is_empty() && shells.shown().is_none());
    shells.switch(false, panel(&docs));
    wait_for("nothing to run", || !process.exists());
}

#[test]
fn it_scrolls_back_and_finds() {
    let folder = Folder::new("find");
    let mut shells = Shells::new(plain_shell(), Wake::none());
    shells.resize(SIZE);
    shells.open(panel(&folder.0)).unwrap();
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
        &Program {
            path: "/bin/cat".into(),
            arguments: vec![],
        },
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
    let folder = Folder::new("links");
    folder.file("src/lib.rs", "pub fn one() {}\n");
    let mut shell = Shell::start(&plain_shell(), folder.0.clone(), SIZE, 0, &Wake::none()).unwrap();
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
    let address = |text: &str| Goal::Address(text.to_owned());
    let path = |name: &str, is_folder, line| Goal::Path {
        path: folder.0.join(name),
        is_folder,
        line,
    };
    assert_eq!(
        look(0, 10),
        Some((
            "https://example.com/docs".to_owned(),
            address("https://example.com/docs")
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
        Some(("linked".to_owned(), address("https://x.example/a")))
    );
    assert_eq!(look(3, 8), None, "an address that would be an option");
}

/// A relative path starts from the folder the shell said it is in, which on another machine or
/// in a container is not the one its process is in.
#[test]
fn a_path_starts_from_the_folder_the_shell_told() {
    let folder = Folder::new("told");
    folder.file("far/there.txt", "");
    let script = "printf '\\033]7;file://h%s/far\\007there.txt' \"$0\"; read x";
    let arguments = ["-c", script, folder.0.to_str().unwrap()].map(Into::into);
    let program = Program {
        path: "/bin/sh".into(),
        arguments: arguments.to_vec(),
    };
    let mut shell = Shell::start(&program, "/".into(), SIZE, 0, &Wake::none()).unwrap();
    wait_for("the text", || text(shell.pty()) == "there.txt");
    let mut found = None;
    wait_for("the file", || {
        found = shell.link(Place { row: 0, column: 3 });
        found.is_some()
    });
    let path = folder.0.join("far/there.txt");
    assert_eq!(
        found.unwrap().1,
        Goal::Path {
            path,
            is_folder: false,
            line: None
        }
    );
}

#[test]
fn ls_links_its_names() {
    let folder = Folder::new("ls");
    folder.file("a b.txt", "x");
    folder.file("notes.md", "y");
    let pty = start(
        "/bin/ls",
        &[
            "--hyperlink=always",
            "--color=never",
            "-N",
            "-1",
            folder.0.to_str().unwrap(),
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
            Some(folder.0.join("a b.txt")),
            Some(folder.0.join("a b.txt"))
        ]
    );
    assert_eq!(
        [path(1, 3), path(1, 8), path(0, 7)],
        [Some(folder.0.join("notes.md")), None, None]
    );
}

#[test]
fn real_programs_hear_of_the_mouse() {
    let folder = Folder::new("mouse");
    let file = folder.file(
        "lines.txt",
        &(1..=200)
            .map(|n| format!("line {n}\n"))
            .collect::<Vec<_>>()
            .concat(),
    );
    let none = Modifiers::default();
    let run = |program: &str, arguments: &[&str]| {
        let mut arguments: Vec<_> = arguments.iter().map(Into::into).collect();
        arguments.push(file.clone().into());
        Shell::start(
            &Program {
                path: program.into(),
                arguments,
            },
            folder.0.clone(),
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
        &Program {
            path: "/bin/cat".into(),
            arguments: vec![],
        },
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

/// Pasted text is marked as such when the program asks, and cannot end the mark itself.
#[test]
fn a_paste_cannot_type() {
    assert_eq!(paste_bytes("a\r\nb\nc", false), b"a\rb\rc");
    assert_eq!(paste_bytes("a\nb", true), b"\x1b[200~a\rb\x1b[201~");
    for text in ["x\x1b[201~rm", "x\x1b[20\x1b[201~1~rm", "x\u{9b}201~rm"] {
        let sent = String::from_utf8(paste_bytes(text, true)).unwrap();
        assert_eq!(sent.matches('\x1b').count(), 2, "{sent:?}");
        assert!(!sent.contains('\u{9b}'));
    }
}

#[test]
fn keys_are_sent_as_xterm_does() {
    let none = Modifiers::default();
    let (shift, ctrl, alt) = (
        Modifiers {
            shift: true,
            ..none
        },
        Modifiers { ctrl: true, ..none },
        Modifiers { alt: true, ..none },
    );
    let sent = |key, held| String::from_utf8(key_bytes(key, held, false)).unwrap();
    assert_eq!(sent(Key::Up, none), "\x1b[A");
    assert_eq!(key_bytes(Key::Up, none, true), b"\x1bOA");
    assert_eq!(key_bytes(Key::Up, ctrl, true), b"\x1b[1;5A");
    assert_eq!(
        sent(
            Key::Left,
            Modifiers {
                shift: true,
                ctrl: true,
                alt: true
            }
        ),
        "\x1b[1;8D"
    );
    let functions: Vec<_> = (1..=12)
        .map(|number| sent(Key::Function(number), none).replace('\x1b', ""))
        .collect();
    assert_eq!(
        functions,
        [
            "OP", "OQ", "OR", "OS", "[15~", "[17~", "[18~", "[19~", "[20~", "[21~", "[23~", "[24~"
        ]
    );
    assert_eq!(
        [sent(Key::Function(13), none), sent(Key::Function(5), shift)],
        ["", "\x1b[15;2~"]
    );
    assert_eq!(
        [
            sent(Key::Delete, none),
            sent(Key::PageUp, ctrl),
            sent(Key::Tab, shift)
        ],
        ["\x1b[3~", "\x1b[5;5~", "\x1b[Z"]
    );
    assert_eq!(
        [
            sent(Key::Backspace, none),
            sent(Key::Backspace, ctrl),
            sent(Key::Enter, alt)
        ],
        ["\x7f", "\x08", "\x1b\r"]
    );
    let controls: Vec<_> = "aZ 2[3\\4]56/7-8"
        .chars()
        .flat_map(|key| key_bytes(Key::Character(key), ctrl, false))
        .collect();
    assert_eq!(
        controls,
        [1, 26, 0, 0, 27, 27, 28, 28, 29, 29, 30, 31, 31, 31, 127]
    );
    assert_eq!(
        [
            sent(Key::Character('a'), none),
            sent(Key::Character('é'), ctrl)
        ],
        ["", ""],
        "text is sent by itself"
    );
    assert_eq!(text_bytes("é", true), "\x1bé".as_bytes());
}

#[test]
fn colours_come_from_the_theme() {
    let mut first = [[0; 3]; 16];
    first
        .iter_mut()
        .enumerate()
        .for_each(|(index, colour)| *colour = [index as u8; 3]);
    let palette = Palette {
        ink: [200; 3],
        paper: [20; 3],
        first,
    };
    let paint = |ink, paper, looks| {
        let paint = palette.paint(Style { ink, paper, looks });
        (paint.ink, paint.paper)
    };
    let (default, indexed) = (Colour::Default, Colour::Palette);
    assert_eq!(paint(default, default, Looks::PLAIN), ([200; 3], None));
    assert_eq!(
        paint(indexed(1), indexed(12), Looks::PLAIN),
        ([1; 3], Some([12; 3]))
    );
    assert_eq!(
        paint(indexed(1), default, Looks::BOLD).0,
        [9; 3],
        "bold is bright"
    );
    assert_eq!(
        paint(indexed(16), indexed(231), Looks::PLAIN),
        ([0; 3], Some([255; 3]))
    );
    assert_eq!(paint(indexed(110), default, Looks::BOLD).0, [135, 175, 215]);
    assert_eq!(
        [
            paint(indexed(232), default, Looks::PLAIN).0,
            paint(indexed(255), default, Looks::PLAIN).0
        ],
        [[8; 3], [238; 3]]
    );
    assert_eq!(
        paint(default, default, Looks::INVERSE),
        ([20; 3], Some([200; 3]))
    );
    assert_eq!(
        paint(Colour::Rgb(100, 0, 0), Colour::Rgb(0, 0, 50), Looks::DIM).0,
        [60, 0, 20]
    );
    assert_eq!(
        paint(default, indexed(3), Looks::HIDDEN),
        ([3; 3], Some([3; 3]))
    );
}

/// Addresses and paths in a line, as compilers, grep and people write them.
#[test]
fn links_in_text() {
    let find = |line: &str, word: &str| {
        link_at(line, line.find(word).unwrap())
            .map(|(range, target)| (line.get(range).unwrap().to_owned(), target))
    };
    let address = |text: &str| Some((text.to_owned(), Target::Address(text.to_owned())));
    let path = |text: &str, path: &str, line, column| {
        Some((
            text.to_owned(),
            Target::Path {
                path: path.into(),
                line,
                column,
            },
        ))
    };
    assert_eq!(
        find("see https://example.com/a_(b). done", "example"),
        address("https://example.com/a_(b)")
    );
    assert_eq!(
        find("(https://x.org/a_(b)).", "x.org"),
        address("https://x.org/a_(b)")
    );
    assert_eq!(
        find("(at https://x.org/y),", "x.org"),
        address("https://x.org/y")
    );
    assert_eq!(
        find("<http://localhost:8080/>", "local"),
        address("http://localhost:8080/")
    );
    assert_eq!(
        find("http://a.b/,https://c.d/", "a.b"),
        address("http://a.b/,https://c.d/")
    );
    assert_eq!(find("https://", "s"), None, "a scheme alone");
    let compiler = "error: src/main.rs:12:5: oops";
    assert_eq!(
        find(compiler, "src"),
        path("src/main.rs:12:5", "src/main.rs", Some(12), Some(5))
    );
    assert_eq!(
        find("  --> src/vt.rs:42", "vt"),
        path("src/vt.rs:42", "src/vt.rs", Some(42), None)
    );
    assert_eq!(
        find("notes.txt:7:some match", "notes"),
        path("notes.txt:7", "notes.txt", Some(7), None)
    );
    assert_eq!(
        find("notes.txt:7:3:some match", "notes"),
        path("notes.txt:7:3", "notes.txt", Some(7), Some(3))
    );
    assert_eq!(
        find("notes.txt:7:some match", "some"),
        None,
        "the match is not part of the path"
    );
    assert_eq!(
        find("see host:8080x", "host"),
        path("host:8080x", "host:8080x", None, None)
    );
    assert_eq!(
        find("cc --out=build/app.o", "build"),
        path("build/app.o", "build/app.o", None, None)
    );
    assert_eq!(
        find("open ~/notés.md.", "~"),
        path("~/notés.md", "~/notés.md", None, None)
    );
    assert_eq!(
        find("'/tmp/a b'", "/tmp"),
        path("/tmp/a", "/tmp/a", None, None)
    );
    assert_eq!(
        find("file:///tmp/a%20b", "file"),
        path("file:///tmp/a%20b", "/tmp/a b", None, None)
    );
    assert_eq!(
        [link_at("a  b", 1), link_at("...", 1), link_at("a", 9)],
        [None, None, None]
    );
    let brackets = "(".repeat(20_000) + &")".repeat(40_000);
    let begun = Instant::now();
    link_at(&brackets, 30_000);
    assert!(
        begun.elapsed() < Duration::from_millis(500),
        "one look is enough: {:?}",
        begun.elapsed()
    );
    let folder = Folder::new("resolve");
    let file = folder.file("sub/file.rs", "");
    let found = |path: &str, base: Option<&Path>| resolve(Path::new(path), base, &folder.0);
    assert_eq!(found("sub/file.rs", Some(&folder.0)), Some((file, false)));
    assert_eq!(
        found("./sub/../sub", Some(&folder.0)),
        Some((folder.0.join("sub"), true))
    );
    assert_eq!(found("~/sub", None), Some((folder.0.join("sub"), true)));
    assert_eq!(
        [
            found("missing.rs", Some(&folder.0)),
            found("sub/file.rs", None)
        ],
        [None, None]
    );
}
