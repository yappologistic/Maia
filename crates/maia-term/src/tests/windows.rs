//! With the shells of Windows.

use maia_base::tool::Tools;

use super::*;
use crate::sys::windows::{cmd, powershell};

/// `cmd` with a line to carry out.
fn start(line: &str) -> Pty {
    let program = cmd().args(["/d", "/s", "/c", line]);
    let tool = program.tool(&std::env::temp_dir()).unwrap();
    Pty::start(tool, SIZE, Wake::none()).unwrap()
}

#[test]
fn a_program_runs_and_ends() {
    let pty = start("echo héllo& echo bye");
    wait_for("the end", || pty.has_ended());
    let all = text(&pty);
    assert_eq!(
        all, "héllo\nbye",
        "all it said is there by the time it ended"
    );
}

#[test]
fn a_program_is_told_what_is_typed_and_of_its_size() {
    let pty = start("set /p x=& mode con");
    pty.resize(Size {
        columns: 77,
        rows: 11,
    });
    pty.send(b"abc\r");
    wait_for("the end", || pty.has_ended());
    let all = text(&pty);
    assert!(all.contains("abc") && all.contains(" 77"), "{all}");
}

#[test]
fn a_closed_terminal_leaves_nothing_behind() {
    let folder = TempFolder::new();
    let line = "echo ready& for /l %i in (1,1,600) do @(echo %i>beat& ping -n 2 127.0.0.1 >nul)";
    let program = cmd().args(["/d", "/s", "/c", line]);
    let tool = program.tool(folder.path()).unwrap();
    let pty = Pty::start(tool, SIZE, Wake::none()).unwrap();
    let beat = folder.path().join("beat");
    wait_for("its first sign", || beat.exists());
    let begun = Instant::now();
    drop(pty);
    assert!(begun.elapsed() < Duration::from_millis(200));
    // A folder that a process is in cannot be deleted.
    let moved = folder.path().with_extension("moved");
    wait_for("its end", || std::fs::rename(folder.path(), &moved).is_ok());
    std::fs::rename(&moved, folder.path()).unwrap();
}

/// One that never reads does not hold up whoever types.
#[test]
fn input_that_nobody_reads_is_bounded() {
    let pty = start("ping -n 60 127.0.0.1 >nul");
    let begun = Instant::now();
    let more = vec![b'x'; 1 << 20];
    let taken = (0..200).take_while(|_| pty.send(&more)).count();
    assert!(taken < 200);
    assert!(begun.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_flood_arrives_whole() {
    let pty = start("for /l %i in (1,1,5000) do @echo line %i");
    wait_for("the end", || pty.has_ended());
    assert!(text(&pty).ends_with("line 4999\nline 5000"));
}

#[test]
fn the_shells_go_along_with_the_panel() {
    let mut programs = vec![cmd()];
    let names = ["powershell", "pwsh"];
    programs.extend(
        names
            .iter()
            .filter_map(|name| Tools::system().find(name))
            .map(powershell),
    );
    for program in programs {
        goes_along(program);
    }
}

/// Waits until the shell shown asks for a command in `folder`, and has done so more often than
/// `before`. Returns how often it did.
fn wait_in(shells: &mut Shells, folder: &Path, before: u64) -> u64 {
    let pty = shells.shown().unwrap().pty();
    let asks = |screen: &mut Screen| {
        screen.marked() > Some(before) && !screen.before_cursor().trim().is_empty()
    };
    let is_in = || pty.is_idle() && pty.folder().as_deref() == Some(folder) && pty.screen(asks);
    assert!(comes(is_in), "not in {}\n{}", folder.display(), state(pty));
    pty.screen(|screen| screen.marked().unwrap_or(0))
}

fn goes_along(program: Program) {
    let folder = TempFolder::new();
    let odd = subfolder(&folder, "a b & echo no; it's 100% \u{2019}[1]");
    let docs = subfolder(&folder, "docs");
    let mut shells = Shells::new(program, Wake::none());
    shells.open(panel(folder.path())).unwrap();
    let asked = wait_in(&mut shells, folder.path(), 0);
    assert_eq!(
        shells.shown().unwrap().name().short,
        folder.path().file_name().unwrap().to_string_lossy()
    );
    shells.follow(panel(&odd));
    let asked = wait_in(&mut shells, &odd, asked);
    let shown = text(shells.shown().unwrap().pty());
    assert!(!shown.lines().any(|line| line.trim() == "no"), "{shown}");
    // Nothing is typed after a command that is half typed, nor into a program.
    shells.shown().unwrap().text("echo half", false);
    shells.follow(panel(&docs));
    std::thread::sleep(Duration::from_millis(300));
    wait_in(&mut shells, &odd, 0);
    enter(&mut shells, "");
    let asked = wait_in(&mut shells, &odd, asked);
    let shown = text(shells.shown().unwrap().pty());
    assert!(shown.lines().any(|line| line == "half"), "{shown}");
    enter(&mut shells, "findstr x");
    std::thread::sleep(Duration::from_millis(500));
    let pty = shells.shown().unwrap().pty();
    let before = text(pty);
    assert!(!pty.is_idle(), "{}", state(pty));
    shells.follow(panel(folder.path()));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(text(shells.shown().unwrap().pty()), before);
    let ctrl = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    shells.shown().unwrap().key(Key::Character('c'), ctrl);
    let asked = wait_in(&mut shells, &odd, asked);
    shells.follow(panel(&docs));
    wait_in(&mut shells, &docs, asked);
}
