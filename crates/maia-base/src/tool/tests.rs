use std::fs;

use super::*;

fn sh(script: &str) -> Tool {
    Tools::system().tool("sh").unwrap().args(["-c", script])
}

#[test]
fn it_says_what_the_program_said() {
    let answer = sh("cat; echo no >&2; exit 3").input("yes").run().unwrap();
    assert_eq!(
        (answer.text().as_str(), answer.status.code()),
        ("yes", Some(3))
    );
    assert_eq!(answer.or_complaint().unwrap_err().to_string(), "no");
}

#[test]
fn a_confined_program_changes_only_what_it_may() {
    let folder = std::env::temp_dir().join(format!("maia-confined-{}", std::process::id()));
    let (mine, other) = (folder.join("mine"), folder.join("other"));
    fs::create_dir_all(&mine).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("kept"), "kept").unwrap();
    let script = |folder: &Path| {
        let at = folder.display();
        format!("cd '{at}' && cat ../other/kept && echo new > made && mv made moved && rm moved")
    };
    let run = |at: &Path| {
        let tool = sh(&script(at)).confined([&mine], Sockets::None);
        tool.run().unwrap()
    };
    let answer = run(&mine);
    assert!(answer.ok(), "{answer:?}");
    assert_eq!(answer.text(), "kept", "it still reads");
    assert!(
        sh(&script(&other)).run().unwrap().ok(),
        "without it, it could"
    );
    if confine::keeps_files() {
        assert!(!run(&other).ok());
        let kept = other.join("kept");
        let at = kept.display();
        let harm = format!("echo gone > '{at}'; rm -f '{at}'; : > '{at}'");
        drop(sh(&harm).confined([&mine], Sockets::None).run().unwrap());
        assert_eq!(fs::read_to_string(&kept).unwrap(), "kept");
    }
    let gone = sh("true")
        .confined([folder.join("nowhere")], Sockets::None)
        .run();
    assert!(
        gone.is_err() || !confine::keeps_files(),
        "a wrong folder is no silent hole"
    );
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_confined_program_reaches_nobody() {
    if !crate::can::CONFINE || !Tools::system().have("bash") {
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let call = || {
        let bash = Tools::system().tool("bash").unwrap();
        bash.args(["-c", &format!("exec 3<>/dev/tcp/127.0.0.1/{port}")])
    };
    assert!(call().run().unwrap().ok(), "without it, it could");
    for sockets in [Sockets::None, Sockets::Own, Sockets::Local] {
        assert!(!call().confined(NOWHERE, sockets).run().unwrap().ok());
    }
}

#[test]
fn it_reads_an_open_file_from_where_that_stands() {
    use std::io::Seek;
    let path = std::env::temp_dir().join(format!("maia-tool-input-{}", std::process::id()));
    fs::write(&path, "not this\nbut this").unwrap();
    let mut file = File::open(&path).unwrap();
    fs::remove_file(&path).unwrap();
    file.seek(io::SeekFrom::Start(9)).unwrap();
    assert_eq!(sh("cat").input_file(file).run().unwrap().text(), "but this");
}

#[test]
fn neither_time_nor_output_is_without_end() {
    let begun = Instant::now();
    let slow = sh("sleep 20")
        .timeout(Duration::from_millis(50))
        .run()
        .unwrap_err();
    assert_eq!(slow.kind(), io::ErrorKind::TimedOut);
    let long = sh("exec yes").most_output(10_000).run().unwrap_err();
    assert_eq!(long.kind(), io::ErrorKind::FileTooLarge);
    assert!(begun.elapsed() < Duration::from_secs(5));
}

#[test]
fn long_talks_both_ways_do_not_lock_up() {
    let long = vec![b'x'; 3 << 20];
    let answer = sh("cat; head -c 300000 /dev/zero >&2")
        .input(long.clone())
        .run()
        .unwrap();
    assert!(answer.out == long);
    assert_eq!(answer.complaint.len(), LAST_WORDS);
    assert!(
        sh("exit 0").input(long).run().unwrap().ok(),
        "not listening is no failure"
    );
}

#[test]
fn a_child_left_behind_does_not_hold_us() {
    let begun = Instant::now();
    let answer = sh("sleep 3 & echo done").run().unwrap();
    assert_eq!(answer.text(), "done\n");
    assert!(begun.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_cancelled_program_ends_at_once() {
    let cancel = Cancel::new();
    let ours = cancel.clone();
    let (tx, answer) = std::sync::mpsc::channel();
    let run = move || tx.send(sh("sleep 20").cancel(&ours).run()).unwrap();
    crate::work::start("test", run);
    std::thread::sleep(Duration::from_millis(30));
    cancel.cancel();
    assert_eq!(
        answer.recv().unwrap().unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

/// Runs the test `name` in a program without a console, as Maia's window is one, and says whether
/// this is that program. One with a console of its own cannot reach into another's.
#[cfg(windows)]
#[expect(
    clippy::disallowed_methods,
    reason = "a program of `Tool` gets a console, which is what this is about"
)]
fn is_without_console(name: &str) -> bool {
    use std::os::windows::process::CommandExt;
    /// `DETACHED_PROCESS`
    const DETACHED: u32 = 8;
    if std::env::var_os("MAIA_TEST_DETACHED").is_some() {
        return true;
    }
    let ran = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env("MAIA_TEST_DETACHED", "1")
        .creation_flags(DETACHED)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&[ran.stdout, ran.stderr].concat()).into_owned();
    assert!(ran.status.success() && said.contains("1 passed"), "{said}");
    false
}

#[test]
fn a_program_stopped_gently_can_clean_up_but_not_stay() {
    #[cfg(windows)]
    if !is_without_console("tool::tests::a_program_stopped_gently_can_clean_up_but_not_stay") {
        return;
    }
    let lock = std::env::temp_dir().join(format!("maia-gently-{}", std::process::id()));
    fs::write(&lock, "").unwrap();
    let script = format!(
        "trap 'rm \"{}\"; exit' TERM INT; while :; do sleep 0.01; done",
        lock.display()
    );
    let stopped = |script: &str| {
        sh(script)
            .timeout(Duration::from_millis(100))
            .gently(Duration::from_millis(500))
            .run()
    };
    assert_eq!(
        stopped(&script).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    assert!(!lock.exists(), "it had the time to take its lock away");
    let begun = Instant::now();
    assert!(stopped("trap '' TERM INT; while :; do sleep 0.01; done").is_err());
    assert!(
        begun.elapsed() < Duration::from_secs(5),
        "one that will not end is killed"
    );
}

#[test]
fn stand_ins_hide_the_system() {
    let nothing = std::env::temp_dir().join("maia-no-such-tools");
    assert!(!Tools::stand_ins(&nothing).have("sh"));
    assert!(Tools::system().have("sh"));
    assert!(!Tools::system().have("./sh") && !Tools::stand_ins(&nothing).have("bin/sh"));
    let sh = Tools::system().find_trusted("sh").unwrap();
    let path = sh.to_str().unwrap();
    assert!(
        Tools::stand_ins(&nothing).have(path),
        "a full path is itself"
    );
    assert_eq!(Tools::system().find_trusted(path), None);
    assert!(Tool::program(&sh).is_ok());
    assert!(Tool::program(Path::new("sh")).is_err());
    let missing = Tools::system().tool("no-such-program").unwrap_err();
    assert_eq!(missing.to_string(), "no-such-program is not installed");
}

#[test]
fn a_dropped_program_is_gone_with_all_it_started() {
    let folder = std::env::temp_dir().join(format!("maia-dropped-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let script = "(sleep 1; echo late > child) & echo here > begun; sleep 1; echo late > own";
    let running = sh(script)
        .within(&folder)
        .start(Stdio::null(), Stdio::null(), Stdio::null())
        .unwrap();
    let begun = Instant::now();
    while !folder.join("begun").exists() {
        assert!(begun.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(running);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!folder.join("own").exists() && !folder.join("child").exists());
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_paused_program_stands_still() {
    let folder = std::env::temp_dir().join(format!("maia-paused-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let count = || fs::metadata(folder.join("log")).map_or(0, |about| about.len());
    let grows = |running: &Running, still: bool| {
        // What was on its way when it was stopped may still come.
        std::thread::sleep(Duration::from_millis(100));
        let before = count();
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(count() == before, still, "{running:?}");
    };
    let running = sh("while :; do echo x >> log; done")
        .within(&folder)
        .start(Stdio::null(), Stdio::null(), Stdio::null())
        .unwrap();
    grows(&running, false);
    running.pause();
    grows(&running, true);
    running.resume();
    grows(&running, false);
    drop(running);
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn it_is_given_a_file() {
    let names = "a name\nanother\n".repeat(10_000);
    let tool = sh(r#"cat "$1"; cat "$1" | wc -l >&2"#).arg("sh");
    let answer = tool.file(names.as_bytes()).unwrap().run().unwrap();
    assert_eq!(answer.text(), names);
    assert_eq!(answer.complaint.trim(), "20000", "it can be read twice");
}
