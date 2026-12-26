//! With the real programs, as it is their ways that matter. Each test makes its own archives.

use std::ffi::OsString;

use maia_base::folder::About;
use maia_base::names::composed;
use maia_testkit::{command_lines, lend, link, needs, no_text};

use super::*;
use crate::fixture::{Fixture, has_mode, over, read, set_mode, tree, until, write};
use crate::job::{Engine, Job, Note, Outcome, Task};
use crate::undo::Stack;

/// Only these programs of the system.
fn only(f: &Fixture, names: &[&str]) -> Tools {
    let folder = f.root().parent().unwrap().join(names.join("-"));
    fs::create_dir_all(&folder).unwrap();
    for name in names {
        assert!(lend(&folder, name), "{name}");
    }
    Tools::stand_ins(&folder)
}

/// A place for a test as it is, and one where bsdtar is told no names, as on Windows.
fn both(name: &str) -> [Fixture; 2] {
    let [whole, mut other] = [name, &format!("{name}-streams")].map(Fixture::new);
    other.engine = other.engine.clone().by_stream();
    [whole, other]
}

fn tool(program: &str, folder: &Path, args: &[&str]) -> Vec<u8> {
    let tool = Tools::system().tool(program).unwrap();
    let tool = tool.env("LC_ALL", "C.UTF-8").within(folder).args(args);
    let answer = tool.run().unwrap();
    assert!(answer.ok(), "{program} {args:?}: {}", answer.complaint);
    answer.out
}

fn secret(password: &str) -> Secret {
    Secret::new(password).unwrap()
}

fn compress_as(sources: &[PathBuf], to: PathBuf, password: Option<&str>) -> Task {
    Task::Compress {
        sources: sources.to_vec(),
        to,
        level: Level::Fast,
        password: password.map(secret),
    }
}

fn extract_from(archive: &Path, paths: &[&str], into: &Path) -> Task {
    Task::Extract {
        archive: archive.into(),
        paths: paths.iter().map(PathBuf::from).collect(),
        into: into.into(),
    }
}

fn change_in(archive: &Path, change: Change) -> Task {
    Task::ChangeArchive {
        archive: archive.into(),
        change,
    }
}

fn adding(sources: &[PathBuf], into: &str, replace: bool) -> Change {
    Change::Add {
        sources: sources.to_vec(),
        into: into.into(),
        replace,
    }
}

/// What 7z says of an archive, as it says it elsewhere.
fn said_by_seven(folder: &Path, args: &[&str]) -> String {
    let said = tool("7z", folder, &[&["l", "-slt", "-ba"], args].concat());
    let said = crate::sys::archives::printed(&said);
    String::from_utf8_lossy(&said).replace(std::path::MAIN_SEPARATOR, "/")
}

fn went_well(outcome: &Outcome, what: &str) {
    assert!(outcome.is_ok(), "{what}: {:?}", outcome.problems);
}

/// `text` as we write it: the archives of macOS have "é" as two letters.
fn spelt(text: &str) -> String {
    String::from_utf8(composed(text.as_bytes()).into_owned()).unwrap()
}

/// What is below `root`, spelt so.
fn spelt_tree(root: &Path) -> Vec<String> {
    tree(root).iter().map(|line| spelt(line)).collect()
}

/// The path of `item` as it is in the archive.
fn stored(item: &Item) -> String {
    let parts = item.path.iter().map(|part| part.to_str().unwrap());
    spelt(&parts.collect::<Vec<_>>().join("/"))
}

/// What is in an archive, by the programs themselves.
fn contents(archive: &Path, password: Option<&str>) -> Vec<String> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = format!("maia-contents-{}-{next}", std::process::id());
    let folder = std::env::temp_dir().join(name);
    fs::create_dir(&folder).unwrap();
    let path = archive.to_str().unwrap();
    match password {
        None => drop(tool("bsdtar", &folder, &["-xf", path])),
        Some(password) => {
            let password = format!("-p{password}");
            tool(
                "7z",
                &folder,
                &["x", "-bso0", "-bsp0", "-y", &password, "--", path],
            );
        }
    }
    let tree = tree(&folder);
    fs::remove_dir_all(folder).unwrap();
    tree
}

/// Bytes that no program can press, so that it takes its time.
fn noise(megabytes: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_7f4a_7c15_u64;
    let mut noise = Vec::with_capacity(megabytes << 20);
    while noise.len() < megabytes << 20 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        noise.extend_from_slice(&x.to_le_bytes());
    }
    noise
}

const KINDS: [&str; 8] = [
    "zip", "7z", "tar", "tgz", "tar.gz", "tar.xz", "tar.zst", "tar.bz2",
];

#[test]
fn what_is_compressed_comes_out_again() {
    if !needs(&["bsdtar"]) {
        return;
    }
    for f in both("archive") {
        f.write("in/Trip photos/beach – é.txt", "sand");
        f.write("in/-notes.txt", "hello");
        let odd = f.odd("@odd [x]*.txt", "@odd [x].txt");
        f.write(&format!("in/{odd}"), "odd");
        let mut names = vec!["Trip photos", "-notes.txt", odd];
        if link("-notes.txt", &f.path("in/link")) {
            names.push("link");
        }
        let sources: Vec<PathBuf> = names.iter().map(|name| f.path("in").join(name)).collect();
        let archives = f.engine.archives();
        for kind in KINDS {
            let archive = f.path(&format!("out/pack.{kind}"));
            f.folder("out");
            let outcome = f.run(compress_as(&sources, archive.clone(), None));
            went_well(&outcome, kind);
            assert_eq!(outcome.made, [archive.as_path()]);
            assert_eq!(
                fs::read_dir(f.path("out")).unwrap().count(),
                1,
                "{kind}: nothing beside it"
            );
            let inside = contents(&archive, None).join("\n");
            assert_eq!(spelt(&inside), tree(&f.path("in")).join("\n"), "{kind}");
            let listing = archives.list(&archive, &Cancel::new()).unwrap();
            assert_eq!(listing.folder(Path::new("")).len(), names.len(), "{kind}");
            let [inner] = listing.folder(Path::new("Trip photos")) else {
                panic!("{kind}: {listing:?}")
            };
            assert_eq!(
                (stored(inner).as_str(), inner.size),
                ("Trip photos/beach – é.txt", Some(4))
            );
            assert!(Arc::ptr_eq(&listing, &archives.listed(&archive).unwrap()));
            // One thing out of it, by a name full of what programs read something into.
            let outcome = f.run(extract_from(&archive, &[odd], &f.path("out")));
            went_well(&outcome, kind);
            assert_eq!(f.read(&format!("out/{odd}")), "odd", "{kind}");
            let page = archives.read(&archive, &inner.path, 4, &Cancel::new());
            assert_eq!(page.unwrap(), b"sand", "{kind}");
            assert!(
                archives
                    .read(&archive, &inner.path, 3, &Cancel::new())
                    .is_err()
            );
            // All of it: several things, so in a folder of their own.
            let mut stack = Stack::default();
            f.done(extract_from(&archive, &[], &f.path("out")), &mut stack);
            assert_eq!(
                spelt_tree(&f.path("out/pack")),
                tree(&f.path("in")),
                "{kind}"
            );
            f.undo(&mut stack);
            assert!(!f.path("out/pack").exists());
            fs::remove_dir_all(f.path("out")).unwrap();
        }
    }
}

#[test]
fn an_archive_of_one_thing_needs_no_folder_and_writes_over_nothing() {
    if !needs(&["bsdtar"]) {
        return;
    }
    for f in both("one") {
        f.write("in/docs/a.txt", "from the archive");
        f.write("docs/a.txt", "was here");
        // One that may not be written to, as in many a tarball.
        set_mode(&f.path("in/docs"), 0o555);
        let archive = f.path("x.tar.gz");
        went_well(
            &f.run(compress_as(&[f.path("in/docs")], archive.clone(), None)),
            "made",
        );
        let again = f.run(compress_as(&[f.path("in/docs")], archive.clone(), None));
        assert_eq!(
            again.made,
            [f.path("x (1).tar.gz")],
            "the first is still there"
        );
        let outcome = f.run(extract_from(&archive, &[], f.root()));
        went_well(&outcome, "extracted");
        assert_eq!(outcome.made, [f.path("docs (1)")]);
        assert_eq!(f.read("docs (1)/a.txt"), "from the archive");
        assert_eq!(f.read("docs/a.txt"), "was here");
        let gone = f.run(extract_from(&archive, &["docs/b.txt"], f.root()));
        assert_eq!(gone.problems.len(), 1);
        f.write("broken.zip", "PK, but no more");
        assert_eq!(
            f.run(extract_from(&f.path("broken.zip"), &[], f.root()))
                .problems
                .len(),
            1
        );
        assert!(
            !fs::read_dir(f.root())
                .unwrap()
                .flatten()
                .any(|e| is_hidden(&e.file_name()))
        );
    }
}

fn is_hidden(name: &std::ffi::OsStr) -> bool {
    name.as_encoded_bytes().starts_with(b".")
}

#[test]
fn same_names_from_two_folders_both_go_in_and_stay_as_they_were() {
    if !needs(&["bsdtar", "7z"]) {
        return;
    }
    for f in both("gather") {
        let one = f.write("a/x.txt", "from a");
        let two = f.write("b/x.txt", "from b");
        f.write("c/d/y.txt", "deep");
        let mut sources = vec![one, two, f.path("c/d")];
        if let Some(far) = &f.far {
            write(&far.join("far.txt"), "another disk");
            sources.push(far.join("far.txt"));
        }
        let mut expected = vec!["d/", "d/y.txt: deep", "x (1).txt: from b", "x.txt: from a"];
        if f.far.is_some() {
            expected.insert(2, "far.txt: another disk");
        }
        for (name, password) in [("x.zip", None), ("x.7z", Some("pa ss")), ("x.tar", None)] {
            let archive = f.path(name);
            went_well(
                &f.run(compress_as(&sources, archive.clone(), password)),
                name,
            );
            assert_eq!(contents(&archive, password), expected, "{name}");
            assert_eq!(
                (f.read("a/x.txt"), f.read("b/x.txt")),
                ("from a".into(), "from b".into())
            );
        }
        // An archive of a folder, made inside that folder, does not hold itself.
        for (name, password) in [("c/d/in.zip", None), ("c/d/in.7z", Some("p"))] {
            let archive = f.path(name);
            went_well(
                &f.run(compress_as(&[f.path("c")], archive.clone(), password)),
                name,
            );
            assert_eq!(
                contents(&archive, password),
                ["c/", "c/d/", "c/d/y.txt: deep"],
                "{name}"
            );
            fs::remove_file(archive).unwrap();
        }
        let refused = f.run(compress_as(&sources, f.path("x.tar.gz"), Some("p")));
        assert!(refused.problems[0].text.contains("Only zip and 7z"));
        let missing = f.run(compress_as(&[f.path("gone")], f.path("gone.zip"), None));
        assert_eq!(
            (missing.problems.len(), f.path("gone.zip").exists()),
            (1, false)
        );
    }
}

/// The same files locked in the ways there are: their names seen or not.
fn locked_archives(f: &Fixture) -> Vec<PathBuf> {
    f.write("in/notes.txt", "the secret plan");
    f.write("in/Trip photos/beach.txt", "sand");
    let kinds: [(&str, &[&str]); 4] = [
        ("aes.zip", &["-tzip", "-mem=AES256"]),
        ("crypto.zip", &["-tzip", "-mem=ZipCrypto"]),
        ("plain.7z", &["-t7z"]),
        ("hidden.7z", &["-t7z", "-mhe=on"]),
    ];
    let make = |(name, args): (&str, &[&str])| {
        let archive = f.path(name);
        let mut all = vec!["a", "-bso0", "-bsp0", "-phunter2"];
        all.extend_from_slice(args);
        all.extend(["--", archive.to_str().unwrap(), "notes.txt", "Trip photos"]);
        tool("7z", &f.path("in"), &all);
        archive
    };
    kinds.map(make).to_vec()
}

#[test]
fn a_locked_archive_opens_only_with_its_password() {
    if !needs(&["bsdtar", "7z"]) {
        return;
    }
    for f in both("locked") {
        let archives = f.engine.archives();
        let cancel = Cancel::new();
        let cache = f.path("cache");
        for archive in locked_archives(&f) {
            let name = archive.file_name().unwrap().to_str().unwrap();
            let hidden = name.starts_with("hidden");
            let notes = Path::new("notes.txt");
            match archives.list(&archive, &cancel) {
                Err(error) => assert!(hidden && Lock::of(&error) == Some(Lock::NeedsPassword)),
                Ok(listing) => assert!(!hidden && listing.get(notes).is_some(), "{name}"),
            }
            for (password, wanted) in [
                (None, Lock::NeedsPassword),
                (Some("no"), Lock::WrongPassword),
            ] {
                if let Some(password) = password {
                    archives.set_password(&archive, secret(password));
                }
                let refused = f.run(extract_from(&archive, &["notes.txt"], &f.folder("out")));
                let locked = refused
                    .locked
                    .unwrap_or_else(|| panic!("{name}: {:?}", refused.problems));
                assert_eq!(locked.archive, archive);
                assert_eq!(locked.wrong, wanted == Lock::WrongPassword, "{name}");
                let opened = archives.copy_to_open(&archive, notes, &cache, &cancel);
                assert_eq!(Lock::of(&opened.unwrap_err()), Some(wanted), "{name}");
                let bytes = archives.read(&archive, notes, 99, &cancel);
                assert_eq!(Lock::of(&bytes.unwrap_err()), Some(wanted), "{name}");
                // No file of zeros either.
                let left = tree(&cache)
                    .into_iter()
                    .filter(|path| path.contains("notes"));
                assert_eq!(left.count() + tree(&f.path("out")).len(), 0, "{name}");
            }
            archives.set_password(&archive, secret("hunter2"));
            let opened = archives
                .copy_to_open(&archive, notes, &cache, &cancel)
                .unwrap();
            assert_eq!(read(&opened), "the secret plan", "{name}");
            assert_eq!(
                archives.read(&archive, notes, 99, &cancel).unwrap(),
                b"the secret plan"
            );
            went_well(
                &f.run(extract_from(&archive, &["Trip photos"], &f.path("out"))),
                name,
            );
            assert_eq!(
                tree(&f.path("out")),
                ["Trip photos/", "Trip photos/beach.txt: sand"]
            );
            fs::remove_dir_all(&cache).unwrap();
            fs::remove_dir_all(f.path("out")).unwrap();
        }
    }
}

/// Its input is the archive, so bsdtar could only ask for ever.
#[test]
fn a_stream_is_not_asked_for_a_password() {
    if !needs(&["bsdtar", "7z"]) {
        return;
    }
    let f = Fixture::new("unasked");
    let less = Engine::new(f.trash.clone(), only(&f, &["bsdtar"]), Wake::none()).by_stream();
    for archive in locked_archives(&f) {
        let name = archive.file_name().unwrap().to_str().unwrap();
        let run = || {
            let task = extract_from(&archive, &[], &f.folder("out"));
            less.start(task, false).wait()
        };
        let refused = run();
        let is_zip = name.ends_with("zip");
        assert_eq!(refused.locked.is_some_and(|it| !it.wrong), is_zip, "{name}");
        less.archives().set_password(&archive, secret("hunter2"));
        let refused = run();
        assert!(refused.problems[0].text.ends_with("needs 7z"), "{name}");
        assert_eq!(tree(&f.path("out")).len(), 0, "{name}");
    }
}

#[test]
fn a_wrong_password_that_seems_right_at_first_is_still_a_wrong_one() {
    if !needs(&["bsdtar", "7z"]) {
        return;
    }
    let f = Fixture::new("garbled");
    f.write("in/stored", "sand");
    fs::write(f.path("in/pressed"), "sand".repeat(999)).unwrap();
    let made = [
        "a",
        "-bso0",
        "-bsp0",
        "-phunter2",
        "-tzip",
        "-mem=ZipCrypto",
        "--",
    ];
    let less = Engine::new(f.trash.clone(), only(&f, &["bsdtar"]), Wake::none());
    for name in ["stored", "pressed"] {
        let archive = f.path(&format!("{name}.zip"));
        let args = [&made[..], &[archive.to_str().unwrap(), name]].concat();
        tool("7z", &f.path("in"), &args);
        // One in 256 gets past the only byte there is to tell by.
        let seems_right = |password: &String| {
            let args = ["-xOf", archive.to_str().unwrap(), "--passphrase", password];
            let tool = Tools::system().tool("bsdtar").unwrap().env("LC_ALL", "C");
            let said = tool.args(args).run().unwrap().complaint;
            !said.contains("Incorrect passphrase")
        };
        let password = (0..100_000).map(|n| n.to_string()).find(seems_right);
        let password = password.unwrap();
        let engines = [&f.engine, &less];
        for engine in &engines[..if ONLY_STREAMS { 1 } else { 2 }] {
            engine.archives().set_password(&archive, secret(&password));
            let task = extract_from(&archive, &[], &f.folder("out"));
            let refused = engine.start(task, false).wait();
            let locked = refused
                .locked
                .unwrap_or_else(|| panic!("{:?}", refused.problems));
            assert!(locked.wrong, "{name} {password}");
            let read = engine
                .archives()
                .read(&archive, Path::new(name), 9999, &Cancel::new());
            assert_eq!(Lock::of(&read.unwrap_err()), Some(Lock::WrongPassword));
        }
    }
}

#[test]
fn a_password_is_on_no_command_line() {
    if !needs(&["bsdtar", "7z"]) {
        return;
    }
    let f = Fixture::new("secret");
    fs::write(f.path("noise"), noise(24)).unwrap();
    let password = "correct horse 9 battery";
    for (name, program) in [("x.zip", "bsdtar"), ("x.7z", "7z")] {
        let archive = f.path(name);
        let job = f.engine.start(
            compress_as(&[f.path("noise")], archive.clone(), Some(password)),
            false,
        );
        let mut seen = command_lines().is_none();
        let ours = f.root().to_str().unwrap();
        while !job.is_finished() {
            for line in command_lines().into_iter().flatten() {
                if line.contains(ours) {
                    seen |= line.contains(program);
                    assert!(!line.contains(password), "{line}");
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        went_well(&job.wait(), name);
        assert!(seen, "{program} was seen at work");
        // It opens with the password for the rest of the session, without asking.
        assert!(f.engine.archives().list(&archive, &Cancel::new()).is_ok());
        let fresh = Archives::new(Tools::system()).list(&archive, &Cancel::new());
        assert_eq!(
            fresh.is_err(),
            program == "7z",
            "a new 7z hides its names too"
        );
        let how = said_by_seven(f.root(), &[&format!("-p{password}"), name]);
        assert!(
            how.contains("Encrypted = +") && how.contains("AES"),
            "{how}"
        );
    }
}

#[test]
fn what_is_in_an_archive_changes_and_changes_back() {
    if !needs(&["bsdtar", "7z"]) {
        return;
    }
    let f = Fixture::new("change");
    f.write("in/notes.txt", "the notes");
    f.write("in/docs/a.txt", "first doc");
    let star = f.odd("b*.txt", "b[1].txt");
    f.write(&format!("in/docs/{star}"), "star");
    let star = format!("docs/{star}: star");
    f.write("in/Trip – ß/b.txt", "sand");
    let new = f.write("add/new.txt", "brand new");
    let more = f.path("add/more");
    f.write("add/more/c.txt", "more inside");
    let notes = f.write("add/notes.txt", "other notes");
    let docs = f.path("add/docs");
    f.write("add/docs/a.txt", "second doc");
    f.write("add/docs/e.txt", "extra");
    let less = Engine::new(f.trash.clone(), only(&f, &["bsdtar"]), Wake::none());
    let streams = less.clone().by_stream();
    for (engine, which) in [
        (&f.engine, "with 7z"),
        (&less, "without"),
        (&streams, "by streams"),
    ] {
        for kind in KINDS {
            let what = format!("{kind} {which}");
            let archive = f.path(&format!("pack.{kind}"));
            let flag = match kind {
                "zip" => "--format=zip",
                "7z" => "--format=7zip",
                "tgz" | "tar.gz" => "-z",
                "tar.xz" => "-J",
                "tar.zst" => "--zstd",
                "tar.bz2" => "-j",
                _ => "--format=pax",
            };
            // As others make them: "./" before each name.
            let top = if kind == "tgz" {
                "."
            } else {
                "notes.txt docs Trip"
            };
            let names: Vec<&str> = match top {
                "." => vec!["."],
                _ => vec!["notes.txt", "docs", "Trip – ß"],
            };
            let path = archive.to_str().unwrap();
            let mut args = vec!["-cf", path, flag];
            if kind == "zip" {
                args.extend(["--options", "zip:hdrcharset=UTF-8"]);
            }
            args.push("--");
            args.extend(names);
            tool("bsdtar", &f.path("in"), &args);
            set_mode(&archive, 0o640);
            let before = contents(&archive, None);
            let mut stack = Stack::default();
            let mut step = |change: Change| {
                let outcome = engine
                    .start(change_in(&archive, change.clone()), false)
                    .wait();
                went_well(&outcome, &format!("{what}: {change:?}"));
                stack.record(outcome.record.expect("something to undo"));
                assert!(has_mode(&archive, 0o640), "{what}");
                let hidden = fs::read_dir(f.root()).unwrap().flatten();
                assert_eq!(
                    hidden.filter(|e| is_hidden(&e.file_name())).count(),
                    0,
                    "{what}"
                );
                contents(&archive, None)
            };
            let has = |tree: &[String], line: &str| tree.iter().any(|known| known == line);
            let tree = step(adding(
                &[new.clone(), more.clone(), notes.clone()],
                "docs",
                false,
            ));
            for line in [
                "docs/new.txt: brand new",
                "docs/more/c.txt: more inside",
                "docs/notes.txt: other notes",
            ] {
                assert!(has(&tree, line), "{what}: {tree:?}");
            }
            let first = tree;
            let tree = step(adding(std::slice::from_ref(&notes), "", false));
            assert!(has(&tree, "notes.txt: the notes") && has(&tree, "notes (1).txt: other notes"));
            // Replaced, and a folder merged into.
            let tree = step(adding(&[notes.clone(), docs.clone()], "", true));
            for line in [
                "notes.txt: other notes",
                "docs/a.txt: second doc",
                "docs/e.txt: extra",
                &star,
            ] {
                assert!(has(&tree, line), "{what}: {tree:?}");
            }
            let tree = step(Change::Delete(vec!["docs/a.txt".into(), "Trip – ß".into()]));
            assert!(
                !tree
                    .iter()
                    .any(|line| line.contains("a.txt") || line.contains("Trip"))
            );
            assert!(has(&tree, &star) && has(&tree, "docs/new.txt: brand new"));
            let tree = step(Change::Rename(vec![
                ("notes (1).txt".into(), "kept.txt".into()),
                ("docs".into(), "papers".into()),
            ]));
            assert!(
                has(&tree, "kept.txt: other notes") && has(&tree, "papers/more/c.txt: more inside")
            );
            assert!(
                !tree.iter().any(|line| line.starts_with("docs")),
                "{what}: {tree:?}"
            );
            step(Change::Make {
                at: "papers/New".into(),
                folder: true,
            });
            let tree = step(Change::Make {
                at: "papers/New/empty.txt".into(),
                folder: false,
            });
            assert!(
                has(&tree, "papers/New/") && has(&tree, "papers/New/empty.txt: "),
                "{tree:?}"
            );
            for wrong in [
                Change::Rename(vec![("kept.txt".into(), "notes.txt".into())]),
                Change::Rename(vec![("kept.txt".into(), "a/b".into())]),
                Change::Delete(vec!["nope.txt".into()]),
                Change::Make {
                    at: "papers".into(),
                    folder: true,
                },
                adding(std::slice::from_ref(&notes), "nope", false),
            ] {
                let outcome = engine.start(change_in(&archive, wrong), false).wait();
                assert!(outcome.problems.len() == 1 && outcome.record.is_none());
            }
            for _ in 0..7 {
                went_well(&f.undo(&mut stack), &what);
            }
            assert_eq!(contents(&archive, None), before, "{what}: as it was");
            went_well(&f.redo(&mut stack), &what);
            assert_eq!(contents(&archive, None), first, "{what}: the first again");
            fs::remove_file(&archive).unwrap();
        }
    }
}

#[test]
fn a_locked_archive_stays_locked_the_way_it_was() {
    if !needs(&["bsdtar", "7z"]) {
        return;
    }
    let f = Fixture::new("relock");
    let late = f.write("add/late.txt", "added later");
    let less = Engine::new(f.trash.clone(), only(&f, &["bsdtar"]), Wake::none());
    let made = locked_archives(&f);
    for (engine, seven) in [(&f.engine, true), (&less, false)] {
        for original in &made {
            let name = original.file_name().unwrap().to_str().unwrap();
            let archive = f.path(&format!("{seven}-{name}"));
            fs::copy(original, &archive).unwrap();
            let run = |change| engine.start(change_in(&archive, change), false).wait();
            let add = || adding(std::slice::from_ref(&late), "", false);
            let bytes = fs::read(&archive).unwrap();
            if !seven && (name.ends_with("7z") || ONLY_STREAMS) {
                engine.archives().set_password(&archive, secret("hunter2"));
                let refused = run(add());
                assert!(
                    refused.problems[0].text.ends_with("needs 7z"),
                    "{:?}",
                    refused.problems
                );
                continue;
            }
            for (password, wrong) in [(None, false), (Some("no"), true)] {
                if let Some(password) = password {
                    engine.archives().set_password(&archive, secret(password));
                }
                let refused = run(add());
                let locked = refused
                    .locked
                    .unwrap_or_else(|| panic!("{name}: {:?}", refused.problems));
                assert_eq!(locked.wrong, wrong, "{name}");
                assert!(fs::read(&archive).unwrap() == bytes, "{name}: untouched");
            }
            engine.archives().set_password(&archive, secret("hunter2"));
            went_well(&run(add()), name);
            let rename = Change::Rename(vec![("Trip photos".into(), "Holiday".into())]);
            went_well(&run(rename), name);
            went_well(&run(Change::Delete(vec!["notes.txt".into()])), name);
            let expected = [
                "Holiday/",
                "Holiday/beach.txt: sand",
                "late.txt: added later",
            ];
            assert_eq!(contents(&archive, Some("hunter2")), expected, "{name}");
            let path = archive.to_str().unwrap();
            let how = said_by_seven(f.root(), &["-phunter2", path]);
            let method = match name {
                "crypto.zip" => "ZipCrypto",
                "aes.zip" => "AES-256",
                _ => "7zAES",
            };
            for file in ["late.txt", "Holiday/beach.txt"] {
                let has = |block: &&str| block.contains(&format!("Path = {file}\n"));
                let block = how.split("\n\n").find(has).unwrap();
                let locked = block.contains("Encrypted = +") && block.contains(method);
                assert!(locked, "{name}: {block}");
            }
            let fresh = Archives::new(Tools::system()).list(&archive, &Cancel::new());
            assert_eq!(fresh.is_err(), name.starts_with("hidden"), "{name}");
        }
    }
}

#[test]
fn deleting_a_file_from_a_tar_keeps_what_shares_its_bytes_and_all_else_about_the_rest() {
    if !needs(&["bsdtar"]) {
        return;
    }
    for f in both("stream") {
        f.write("in/one.txt", "shared");
        fs::hard_link(f.path("in/one.txt"), f.path("in/two.txt")).unwrap();
        f.write("in/other.txt", "other");
        let archive = f.path("x.tar");
        let path = archive.to_str().unwrap();
        let args = [
            "-cf",
            path,
            "--uid",
            "4321",
            "--uname",
            "someone",
            "one.txt",
            "two.txt",
            "other.txt",
        ];
        tool("bsdtar", &f.path("in"), &args);
        // Renamed inside, the others keep an owner that is not on this machine.
        went_well(
            &f.run(change_in(
                &archive,
                Change::Delete(vec!["other.txt".into()]),
            )),
            "other",
        );
        let list = String::from_utf8(tool("bsdtar", f.root(), &["-tvf", path])).unwrap();
        assert_eq!(list.matches("someone").count(), 2, "{list}");
        went_well(
            &f.run(change_in(&archive, Change::Delete(vec!["one.txt".into()]))),
            "one",
        );
        assert_eq!(contents(&archive, None), ["two.txt: shared"]);
    }
}

#[test]
fn a_link_in_an_archive_does_not_lead_a_move_out_of_it() {
    if !needs(&["bsdtar"]) {
        return;
    }
    for f in both("escape") {
        f.write("private/diary.txt", "mine");
        f.write("up.txt", "up");
        let archive = f.path("x.tar");
        // The name is a link to a real folder first, and a folder with a file later.
        let target = crate::sys::archives::stored(&f.path("private")).into_encoded_bytes();
        let mut bytes = Vec::new();
        for (path, kind, text) in [
            ("docs", tar::Kind::Link(target), ""),
            ("docs/diary.txt", tar::Kind::File, "bait"),
            ("../up.txt", tar::Kind::File, "out"),
        ] {
            bytes.extend(tar::header(&tar::Entry {
                path: path.into(),
                kind,
                size: text.len() as u64,
                modified: None,
                is_fixed: false,
            }));
            bytes.extend(text.as_bytes());
            bytes.extend(tar::fill(text.len() as u64));
        }
        bytes.extend(tar::END);
        fs::write(&archive, bytes).unwrap();
        let listing = f.engine.archives().list(&archive, &Cancel::new()).unwrap();
        assert!(listing.get(Path::new("docs/diary.txt")).is_some());
        let shown = |item: &Item| item.path.to_string_lossy().contains("up.txt");
        assert!(!listing.all().iter().any(shown), "{listing:?}");
        let private = tree(&f.path("private"));
        for paths in [&["docs/diary.txt"][..], &["docs"], &[]] {
            f.run(extract_from(&archive, paths, &f.folder("out")));
            assert_eq!(tree(&f.path("private")), private, "{paths:?}");
            assert_eq!(f.read("up.txt"), "up");
        }
    }
}

#[test]
fn one_compressed_file_is_an_archive_of_it() {
    if !needs(&["bsdtar", "7z"]) {
        return;
    }
    let f = Fixture::new("single");
    let text = "a line – é\n".repeat(5000);
    f.write("in/server.log", &text);
    let gzip = Archives::new(only(&f, &["gzip"]));
    let seven = Archives::new(only(&f, &["7z"]));
    for (ending, flag) in [("gz", "-z"), ("bz2", "-j"), ("xz", "-J"), ("zst", "--zstd")] {
        let archive = f.path(&format!("server.log.{ending}"));
        let path = archive.to_str().unwrap();
        tool(
            "bsdtar",
            &f.path("in"),
            &["-cf", path, "--format=raw", flag, "server.log"],
        );
        let mut readers = vec![f.engine.archives()];
        // Only later versions of 7z know the last.
        if ending != "zst" {
            readers.push(&seven);
        } else if !["bsdcat", "zstd"].iter().any(|it| Tools::system().have(it)) {
            continue;
        }
        if ending == "gz" && Tools::system().have("gzip") {
            readers.push(&gzip);
        } else {
            let refused = gzip.list(&archive, &Cancel::new()).unwrap_err().to_string();
            assert!(
                refused.starts_with("Opening this archive needs "),
                "{refused}"
            );
        }
        for archives in readers {
            let listing = archives.list(&archive, &Cancel::new()).unwrap();
            let [only] = listing.all() else {
                panic!("{listing:?}")
            };
            assert_eq!(
                (only.path.to_str(), only.size),
                (Some("server.log"), Some(text.len() as u64))
            );
            let bytes = archives
                .read(&archive, &only.path, 1 << 20, &Cancel::new())
                .unwrap();
            assert!(bytes == text.as_bytes(), "{ending}");
        }
        let out = f.folder("out");
        let job = f.engine.start(extract_from(&archive, &[], &out), false);
        went_well(&job.wait(), ending);
        let size = fs::metadata(&archive).unwrap().len();
        assert_eq!(
            job.progress().bytes,
            crate::job::Count {
                done: size,
                total: size
            }
        );
        assert_eq!(f.read("out/server.log"), text);
        fs::remove_dir_all(out).unwrap();
        let bytes = fs::read(&archive).unwrap();
        fs::write(&archive, &bytes[..bytes.len() / 2]).unwrap();
        assert_eq!(
            f.run(extract_from(&archive, &[], f.root())).problems.len(),
            1
        );
    }
    let refused = can_change(Path::new("/x/notes.txt.gz"), f.engine.tools()).unwrap_err();
    assert!(refused.contains("is one compressed file"));
    for (name, why) in [
        ("x.rar", "RAR archives can only be read"),
        ("x.tar.lz", "LZ archives"),
    ] {
        assert!(
            can_change(Path::new(name), f.engine.tools())
                .unwrap_err()
                .contains(why)
        );
    }
    assert_eq!(can_change(Path::new("X.TAR.ZST"), f.engine.tools()), Ok(()));
}

/// Until the job has read `bytes`.
fn reads(job: &Job, bytes: u64) {
    until("some progress", || job.progress().bytes.done > bytes);
    assert!(!job.is_finished());
}

#[test]
fn a_long_one_can_be_paused_and_cancelled() {
    if !needs(&["bsdtar"]) {
        return;
    }
    for f in both("cancel") {
        fs::write(f.path("noise"), noise(48)).unwrap();
        let task = Task::Compress {
            sources: vec![f.path("noise")],
            to: f.path("noise.tar.xz"),
            level: Level::Smallest,
            password: None,
        };
        let before = f.tree().len();
        let job = f.engine.start(task, false);
        reads(&job, 4 << 20);
        assert_eq!(job.progress().bytes.total, 48 << 20);
        job.pause();
        until("the pause", || job.progress().phase == crate::Phase::Paused);
        let held = job.progress().bytes.done;
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(job.progress().bytes.done, held);
        job.resume();
        reads(&job, held);
        job.cancel();
        let outcome = over(&job);
        assert!(outcome.cancelled && outcome.problems.is_empty() && outcome.made.is_empty());
        assert_eq!(f.tree().len(), before);
    }
}

#[test]
fn a_change_that_is_cancelled_or_overtaken_leaves_the_archive_alone() {
    if !needs(&["bsdtar"]) {
        return;
    }
    for f in both("overtaken") {
        fs::write(f.path("noise"), noise(10)).unwrap();
        f.write("small.txt", "small");
        let archive = f.path("big.tar.xz");
        let path = archive.to_str().unwrap();
        let args = [
            "-cJf",
            path,
            "--options=xz:compression-level=0",
            "noise",
            "small.txt",
        ];
        tool("bsdtar", f.root(), &args);
        let bytes = fs::read(&archive).unwrap();
        let delete = || change_in(&archive, Change::Delete(vec!["small.txt".into()]));
        let names = |f: &Fixture| f.tree().len();
        let before = names(&f);
        let job = f.engine.start(delete(), false);
        reads(&job, 1 << 20);
        job.cancel();
        let outcome = over(&job);
        assert!(outcome.cancelled && outcome.problems.is_empty() && outcome.record.is_none());
        assert!(fs::read(&archive).unwrap() == bytes);
        let job = f.engine.start(delete(), false);
        reads(&job, 1 << 20);
        // Someone else changes it while ours is made: theirs is not lost.
        fs::write(f.path("theirs"), "theirs").unwrap();
        fs::rename(f.path("theirs"), &archive).unwrap();
        let outcome = over(&job);
        assert!(
            outcome.problems[0].text.contains("changed in the meantime"),
            "{outcome:?}"
        );
        assert_eq!(read(&archive), "theirs");
        assert_eq!((names(&f), f.trash.list().len()), (before, 0));
    }
}

#[test]
fn what_is_opened_is_unpacked_once_and_not_kept_for_ever() {
    if !needs(&["bsdtar"]) {
        return;
    }
    let f = Fixture::new("opened");
    f.write("in/a.txt", "one");
    let archive = f.path("x.tar");
    let cache = f.path("cache");
    let archives = f.engine.archives();
    let mut opened = Vec::new();
    for n in 0..MOST_OPENED + 3 {
        f.write("in/a.txt", &format!("version {n}"));
        tool(
            "bsdtar",
            &f.path("in"),
            &["-cf", archive.to_str().unwrap(), "a.txt"],
        );
        let open = || {
            let path = Path::new("a.txt");
            archives
                .copy_to_open(&archive, path, &cache, &Cancel::new())
                .unwrap()
        };
        let path = open();
        assert_eq!(read(&path), format!("version {n}"));
        let id = || About::at(&path).unwrap().id;
        let made = id();
        assert_eq!((open(), id()), (path.clone(), made));
        opened.push(path);
    }
    assert_eq!(fs::read_dir(&cache).unwrap().count(), MOST_OPENED);
    assert!(opened.last().unwrap().exists() && !opened[0].exists());
    assert!(has_mode(&cache, 0o700));
    for n in 0..MOST_PASSWORDS + 3 {
        archives.set_password(Path::new(&format!("/x/{n}.zip")), secret("p"));
    }
    assert_eq!(lock(&archives.memory).passwords.len(), MOST_PASSWORDS);
    assert!(lock(&archives.memory).listings.len() <= MOST_LISTINGS);
}

#[test]
fn names_a_locale_cannot_say_go_in_and_out() {
    if !needs(&["bsdtar"]) {
        return;
    }
    let f = Fixture::new("bytes");
    f.folder("in");
    let line = OsString::from("new\nline");
    let odd = [
        no_text("bad", ""),
        line.clone(),
        "back\\slash".into(),
        "^x$".into(),
    ];
    // Each system refuses some of them.
    let odd: Vec<OsString> = odd.into_iter().filter(|name| f.takes(name)).collect();
    for name in &odd {
        fs::write(f.path("in").join(name), "x").unwrap();
    }
    let sources: Vec<PathBuf> = odd.iter().map(|name| f.path("in").join(name)).collect();
    for kind in ["tar.gz", "tar"] {
        let archive = f.path(&format!("x.{kind}"));
        went_well(&f.run(compress_as(&sources, archive.clone(), None)), kind);
        let task = Task::Extract {
            archive: archive.clone(),
            paths: odd.iter().map(PathBuf::from).collect(),
            into: f.folder("out"),
        };
        went_well(&f.run(task), kind);
        for name in &odd {
            assert!(
                f.path("out").join(name).exists(),
                "{kind}: {}",
                name.display()
            );
        }
        // One that no line can hold is still deleted, and only it.
        let gone = Change::Delete(vec![PathBuf::from(&line)]);
        if odd.contains(&line) {
            went_well(&f.run(change_in(&archive, gone)), kind);
            let listing = f.engine.archives().list(&archive, &Cancel::new()).unwrap();
            assert_eq!(listing.all().len(), odd.len() - 1, "{kind}");
        }
        fs::remove_dir_all(f.path("out")).unwrap();
    }
}

#[test]
fn names_in_every_script_go_in_and_out() {
    if !needs(&["bsdtar"]) {
        return;
    }
    for f in both("scripts") {
        let names = ["Zoë.txt", "Привет.txt", "日本.txt", "🎉.txt"];
        let sources = names.map(|name| f.write(&format!("in/{name}"), name));
        let said = |listed: io::Result<Arc<Listing>>| {
            let mut said: Vec<String> = match &listed {
                Ok(listing) => listing.all().iter().map(stored).collect(),
                Err(error) => vec![error.to_string()],
            };
            said.sort_unstable();
            said
        };
        let mut wrong = Vec::new();
        for kind in ["zip", "tar.gz", "7z"] {
            let archive = f.path(&format!("x.{kind}"));
            let made = f.run(compress_as(&sources, archive.clone(), None));
            let listed = f.engine.archives().list(&archive, &Cancel::new());
            let listed = said(listed);
            let all = f.run(extract_from(&archive, &[], &f.folder("all")));
            let some = f.run(extract_from(&archive, &names[1..], &f.folder("some")));
            let mut expected = names.map(str::to_owned).to_vec();
            expected.sort_unstable();
            let out = [tree(&f.path("all")).len(), tree(&f.path("some")).len()];
            // Put together anew without one of them, the others keep their names.
            let changed = f.run(change_in(&archive, Change::Delete(vec![names[1].into()])));
            let left = said(f.engine.archives().list(&archive, &Cancel::new()));
            let mut fewer = expected.clone();
            fewer.retain(|name| name != names[1]);
            let is_well = made.is_ok() && all.is_ok() && some.is_ok();
            if !is_well || listed != expected || left != fewer || out != [5, 3] {
                let problems = [made.problems, all.problems, some.problems, changed.problems];
                wrong.push(format!("{kind}: {listed:?} {left:?} {out:?} {problems:?}"));
            }
            fs::remove_dir_all(f.path("all")).unwrap();
            fs::remove_dir_all(f.path("some")).unwrap();
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

#[test]
fn what_is_unpacked_is_not_looked_for_through_a_link_nor_runs_as_its_owner() {
    let f = Fixture::new("unpacked");
    f.write("outside/x", "not from the archive");
    f.folder("inside");
    let inside = f.place("inside").enter().unwrap();
    if link(f.path("outside"), &f.path("inside/link")) {
        assert!(unpack::found(&inside, Path::new("link/x")).is_err());
    }
    assert!(unpack::found(&inside, Path::new("../outside/x")).is_err());
    if !needs(&["bsdtar"]) {
        return;
    }
    let program = f.write("program", "x");
    set_mode(&program, 0o4755);
    tool("bsdtar", f.root(), &["-cf", "x.tar", "program"]);
    let outcome = f.run(extract_from(&f.path("x.tar"), &[], &f.folder("out")));
    went_well(&outcome, "tar");
    assert!(has_mode(&f.path("out/program"), 0o755));
}

#[cfg(target_os = "linux")]
#[test]
fn programs_that_open_an_archive_are_confined() {
    let f = Fixture::new("confined");
    let folder = f.root().parent().unwrap().join("bin");
    for name in ["bsdtar", "bsdcat"] {
        let said = r#"grep NoNewPrivs /proc/self/status >> "${0%/*/*}/said"; exit 1"#;
        maia_testkit::stand_in(&folder, name, said);
    }
    let tools = Tools::stand_ins(&folder);
    for name in ["a.tar", "a.xz"] {
        let archive = f.root().join(name);
        write(&archive, "from a stranger");
        let archives = Archives::new(tools.clone());
        assert!(archives.list(&archive, &Cancel::new()).is_err());
        let engine = Engine::new(f.trash.clone(), tools.clone(), Wake::none());
        let job = engine.start(extract_from(&archive, &[], f.root()), false);
        assert!(!over(&job).is_ok());
    }
    let said = fs::read_to_string(folder.parent().unwrap().join("said")).unwrap();
    assert!(said.lines().count() >= 4, "{said}");
    assert!(said.lines().all(|line| line.ends_with('1')), "{said}");
}

#[cfg(unix)]
#[test]
fn what_an_archive_cannot_hold_is_told() {
    if !needs(&["bsdtar", "7z"]) {
        return;
    }
    let f = Fixture::new("left-out");
    f.write("box/a.txt", "a");
    f.write("other/b.txt", "b");
    f.folder("box/deep");
    let odd = f.path("box/deep/pipe");
    assert!(maia_testkit::pipe(&odd));
    // Its path must be short.
    let _socket = std::os::unix::net::UnixListener::bind(f.path("box/s")).unwrap();
    let socket = f.path("box/s");
    let (one, both) = ([f.path("box")], [f.path("box"), f.path("other/b.txt")]);
    let left_out = |outcome: &Outcome| {
        assert!(outcome.is_ok());
        let left = outcome.remarks.iter();
        let left = left.filter(|remark| remark.what == Note::LeftOut);
        let mut paths: Vec<_> = left.map(|remark| remark.path.clone()).collect();
        paths.sort();
        paths
    };
    let all = [odd.clone(), socket.clone()];
    for (sources, name, password) in [
        (&one[..], "a.zip", None),
        (&one, "a.7z", None),
        (&one, "locked.7z", Some("secret")),
        (&both, "both.zip", None),
        (&both, "both.tar.gz", None),
    ] {
        let outcome = f.run(compress_as(sources, f.path(name), password));
        assert_eq!(left_out(&outcome), all, "{name}");
    }
    // A tar has the pipe.
    let outcome = f.run(compress_as(&one, f.path("a.tar.gz"), None));
    assert_eq!(left_out(&outcome), [socket]);
    let listed = tool("bsdtar", f.root(), &["-tf", "a.tar.gz"]);
    assert!(String::from_utf8(listed).unwrap().contains("box/deep/pipe"));
    let change = Change::Add {
        sources: vec![odd.clone()],
        into: PathBuf::new(),
        replace: false,
    };
    let outcome = f.run(change_in(&f.path("a.zip"), change));
    assert_eq!(left_out(&outcome), [odd]);
}

/// What is in all files below `at`, sorted.
fn contents_below(at: &Path) -> Vec<String> {
    let files = tree(at).into_iter();
    let texts = files.filter_map(|line| Some(line.split_once(": ")?.1.to_owned()));
    let mut texts: Vec<_> = texts.collect();
    texts.sort();
    texts
}

#[test]
fn an_archive_with_names_alike_loses_none_on_a_disk_without_case() {
    if !needs(&["bsdtar", "7z"]) {
        return;
    }
    let Some((f, disk)) = Fixture::caseless("alike-unpacked") else {
        return;
    };
    let names = ["a", "A", "b/x", "B/X", "d/one", "D/two"];
    // A file and a folder alike, which 7z does not unpack beside each other.
    let mixed = ["c", "C/in", "C/IN"];
    for name in names {
        f.write(&format!("few/box/{name}"), name);
    }
    for name in names.iter().chain(&mixed) {
        f.write(&format!("all/box/{name}"), name);
    }
    let sorted = |names: &[&str]| {
        let mut names: Vec<_> = names.iter().map(|&name| name.to_owned()).collect();
        names.sort();
        names
    };
    let (few, all) = (sorted(&names), sorted(&[&names[..], &mixed].concat()));
    let into = disk.join("out");
    let locked = Some("secret");
    for (name, from, password, whole, renamed) in [
        ("x.tar.gz", "all/box", None, &all, 4),
        ("x.zip", "all/box", None, &all, 4),
        ("y.7z", "few/box", locked, &few, 2),
    ] {
        let archive = f.path(name);
        went_well(
            &f.run(compress_as(&[f.path(from)], archive.clone(), password)),
            name,
        );
        // Everything, a folder of it and its like, and just two files.
        for (paths, expected, renamed) in [
            (&[][..], &whole[..], renamed),
            (
                &["box/b", "box/B"],
                &["B/X".to_owned(), "b/x".to_owned()],
                1,
            ),
            (&["box/a", "box/A"], &["A".to_owned(), "a".to_owned()], 1),
        ] {
            fs::create_dir(&into).unwrap();
            let outcome = f.run(extract_from(&archive, paths, &into));
            let case = format!("{name} {paths:?} {:?}", tree(&into));
            went_well(&outcome, &case);
            assert_eq!(contents_below(&into), expected, "{case}");
            assert_eq!(
                outcome.remarks.len(),
                renamed,
                "{case} {:?}",
                outcome.remarks
            );
            assert!(outcome.remarks.iter().all(|it| it.what == Note::Renamed));
            fs::remove_dir_all(&into).unwrap();
        }
    }
    let archive = f.path("z.7z");
    went_well(
        &f.run(compress_as(&[f.path("all/box")], archive.clone(), locked)),
        "z",
    );
    let outcome = f.run(extract_from(&archive, &[], &disk));
    assert_eq!(outcome.problems.len(), 1, "told, and nothing half done");
    let left: Vec<_> = fs::read_dir(&disk).unwrap().collect();
    assert_eq!(left.len(), 0);
}

#[test]
fn an_archive_with_names_alike_is_made_and_changed_on_a_disk_without_case_or_not_at_all() {
    if !needs(&["bsdtar", "7z"]) {
        return;
    }
    let Some((f, disk)) = Fixture::caseless("alike-packed") else {
        return;
    };
    for (path, text) in [
        ("one/x", "first"),
        ("two/X", "second"),
        ("box/a", "a"),
        ("box/A", "A"),
    ] {
        f.write(path, text);
    }
    // From two folders: gathered on that disk.
    let archive = disk.join("two.zip");
    let both = [f.path("one/x"), f.path("two/X")];
    went_well(&f.run(compress_as(&both, archive.clone(), None)), "two");
    let cancel = Cancel::new();
    let names = |archive: &Path| -> Vec<PathBuf> {
        let listing = f.engine.archives().list(archive, &cancel).unwrap();
        listing.all().iter().map(|item| item.path.clone()).collect()
    };
    assert_eq!(names(&archive), [Path::new("X (1)"), Path::new("x")]);
    let archive = disk.join("deep.zip");
    let outcome = f.run(compress_as(
        &[f.path("box"), f.path("one/x")],
        archive.clone(),
        None,
    ));
    assert!(
        outcome.problems[0]
            .text
            .contains("another name in the archive for the same")
    );
    assert!(!archive.exists());
    // A change that has to unpack all of it.
    let archive = disk.join("box.tar");
    tool(
        "bsdtar",
        f.root(),
        &["-cf", archive.to_str().unwrap(), "box"],
    );
    let before = fs::read(&archive).unwrap();
    let rename = Change::Rename(vec![("box/a".into(), "new".into())]);
    let outcome = f.run(change_in(&archive, rename));
    assert!(
        outcome.problems[0]
            .text
            .contains("another name in the archive for the same")
    );
    assert!(fs::read(&archive).unwrap() == before);
}
