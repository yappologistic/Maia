use std::fs;
use std::io::{BufRead, BufReader};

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
fn what_starts_beside_a_program_does_not_hold_its_input_open() {
    let is_over = AtomicBool::new(false);
    std::thread::scope(|threads| {
        threads.spawn(|| {
            let mut others = Vec::new();
            while !is_over.load(Ordering::SeqCst) && others.len() < 200 {
                let other = sh("exec sleep 60");
                others.push(other.start(Stdio::null(), Stdio::null(), Stdio::null()));
            }
        });
        let ended = (0..100).all(|_| {
            let cat = sh("exec cat").input("yes").timeout(Duration::from_secs(20));
            cat.run().is_ok_and(|answer| answer.text() == "yes")
        });
        is_over.store(true, Ordering::SeqCst);
        assert!(ended, "it waited for the end of what it reads");
    });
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
    if !crate::can::CONFINE || !maia_testkit::needs(&["bash"]) {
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

/// Windows asks in another way, which has a test of its own.
#[cfg(unix)]
#[test]
fn a_program_stopped_gently_can_clean_up_but_not_stay() {
    let lock = std::env::temp_dir().join(format!("maia-gently-{}", std::process::id()));
    fs::write(&lock, "").unwrap();
    let script = format!(
        "trap 'rm \"{}\"; exit' TERM; while :; do sleep 0.01; done",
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
    assert!(stopped("trap '' TERM; while :; do sleep 0.01; done").is_err());
    assert!(
        begun.elapsed() < Duration::from_secs(5),
        "one that will not end is killed"
    );
}

#[test]
fn strangers_files_go_to_programs_that_can_be_shut_in() {
    let system = Tools::system();
    let name = if cfg!(windows) { "cmd" } else { "sh" };
    let path = system.find(name).unwrap();
    let careful = system.for_strangers();
    assert_eq!(careful.have(name), crate::can::CONFINE);
    assert_eq!(careful.have(path.to_str().unwrap()), crate::can::CONFINE);
    let folder = path.parent().unwrap();
    let pretended = Tools::stand_ins(folder).for_strangers();
    assert_eq!(pretended.find(name), Some(path), "those of a test stay");
}

#[test]
fn stand_ins_hide_the_system() {
    let nothing = std::env::temp_dir().join("maia-no-such-tools");
    assert!(!Tools::stand_ins(&nothing).have("sh"));
    assert!(Tools::system().have("sh"));
    assert!(Tools::stand_ins(&nothing).reach_the_system().is_err());
    assert!(Tools::system().reach_the_system().is_ok());
    assert!(!Tools::system().have("./sh") && !Tools::stand_ins(&nothing).have("bin/sh"));
    let shell = if cfg!(windows) { "cmd" } else { "sh" };
    let shell = Tools::system().find_trusted(shell).unwrap();
    let path = shell.to_str().unwrap();
    assert!(
        Tools::stand_ins(&nothing).have(path),
        "a full path is itself"
    );
    assert_eq!(Tools::system().find_trusted(path), None);
    assert!(Tool::program(&shell).is_ok());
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
fn a_paused_program_stands_still_with_what_it_started() {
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
    let running = sh("(while :; do echo x >> log; done) & wait")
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
    let answer = tool.file("", names.as_bytes()).unwrap().run().unwrap();
    assert_eq!(answer.text(), names);
    // There the second look goes on where the first one stopped.
    if !cfg!(target_os = "macos") {
        assert_eq!(answer.complaint.trim(), "20000", "it can be read twice");
    }
}

/// To confine a program may take another one that starts it.
#[test]
fn a_confined_program_has_its_file_and_ends_with_all_it_started() {
    let tool = sh(r#"cat "$1"; sleep 60 & echo $!; wait"#).arg("sh");
    let tool = tool.file("", b"a name\n").unwrap();
    let tool = tool.confined(NOWHERE, Sockets::None);
    let mut running = tool
        .start(Stdio::null(), Stdio::piped(), Stdio::inherit())
        .unwrap();
    let mut said = BufReader::new(running.child.stdout.take().unwrap()).lines();
    assert_eq!(said.next().unwrap().unwrap(), "a name");
    let started = said.next().unwrap().unwrap();
    drop(running);
    // It held the other end of the pipe.
    assert!(said.next().is_none(), "{started} is still there");
}

/// The test runs itself once more, as the Maia that ends. The shell that is asked to end says so
/// first, which has to work, or it would end before it does what it does then.
#[cfg(unix)]
#[test]
fn what_a_program_started_ends_with_us() {
    const FOLDER: &str = "MAIA_TEST_ENDS_IN";
    let comes = |file: &Path| {
        let begun = Instant::now();
        while !file.exists() {
            assert!(begun.elapsed() < Duration::from_secs(20), "{file:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    if let Some(folder) = std::env::var_os(FOLDER).map(PathBuf::from) {
        let at = folder.display();
        let started = format!(
            "trap 'echo > \"{at}/told\"; exit' TERM; echo > '{at}/begun'; n=0
             while [ $n -lt 200 ]; do n=$((n+1)); sleep 0.1; done"
        );
        let run = || {
            sh("sh -c \"$STARTED\" & wait")
                .env("STARTED", started)
                .gently(Duration::from_secs(5))
                .run()
        };
        std::thread::scope(|threads| {
            threads.spawn(run);
            comes(&folder.join("begun"));
            leave();
            // A job that goes on meanwhile starts nothing more.
            let more = sh("echo > \"$MORE\"")
                .env("MORE", folder.join("more"))
                .run();
            assert_eq!(more.unwrap_err().kind(), io::ErrorKind::Interrupted);
            std::process::exit(0);
        });
    }
    let folder = std::env::temp_dir().join(format!("maia-ends-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let ended = Tool::program(&std::env::current_exe().unwrap())
        .unwrap()
        .args([
            "--exact",
            "tool::tests::what_a_program_started_ends_with_us",
        ])
        .env(FOLDER, &folder)
        .run()
        .unwrap();
    eprintln!("{ended:?}");
    comes(&folder.join("told"));
    assert!(ended.ok() && !folder.join("more").exists());
    fs::remove_dir_all(folder).unwrap();
}
