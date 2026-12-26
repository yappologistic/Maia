//! With the bin of this very computer and the person's settings for it, so mostly where both are
//! thrown away afterwards: see [`is_thrown_away`].

use std::fs;
use std::sync::MutexGuard;

use super::*;
use crate::tool::Tools;

/// Whether this computer is one that was made for this run alone.
fn is_thrown_away() -> bool {
    std::env::var_os("GITHUB_ACTIONS").is_some()
}

/// Keeps the tests that use the bin from each other: some of them change its settings.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    lock(&TURN)
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("maia-bin-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir(&folder).unwrap();
    crate::paths::real(&folder).unwrap()
}

#[test]
fn a_name_that_the_shell_reads_as_another_is_refused() {
    let folder = folder("odd");
    let other = folder.join("notes");
    fs::write(&other, "other").unwrap();
    for name in ["notes.", "notes ", "notes. ."] {
        let path = folder.join(name);
        fs::write(wide::whole(&path).unwrap(), "odd").unwrap();
        let refused = item(&path).unwrap_err().to_string();
        assert!(refused.contains("such a name"), "{refused}");
    }
    assert_eq!(fs::read(&other).unwrap(), b"other");
    fs::remove_dir_all(wide::whole(&folder).unwrap()).unwrap();
}

#[test]
fn the_real_bin_takes_things_and_says_where() {
    if !is_thrown_away() {
        return;
    }
    let _turn = turn();
    let folder = folder("real");
    let paths: Vec<PathBuf> = (0..5).map(|n| folder.join(format!("{n}.txt"))).collect();
    for path in &paths {
        fs::write(path, path.to_string_lossy().as_bytes()).unwrap();
    }
    let mut asked = paths.clone();
    asked.insert(2, folder.join("not there"));
    let mut done = throw(&asked);
    assert!(done.remove(2).is_err());
    let bins = folders();
    for (path, there) in paths.iter().zip(done) {
        let there = there.unwrap().unwrap();
        assert!(!path.exists(), "{}", path.display());
        assert_eq!(fs::read(&there).unwrap(), path.to_string_lossy().as_bytes());
        assert!(bins.iter().any(|bin| there.starts_with(bin)), "{bins:?}");
    }
    fs::remove_dir_all(folder).unwrap();
}

/// What is reached over the network has no bin, and this computer can be reached so too.
#[test]
fn what_no_bin_takes_stays() {
    if !is_thrown_away() {
        return;
    }
    let _turn = turn();
    let folder = folder("refused");
    let here = folder.join("precious.txt");
    fs::write(&here, "precious").unwrap();
    let (drive, rest) = here.to_str().unwrap().split_once(r":\").unwrap();
    let there = PathBuf::from(format!(r"\\localhost\{drive}$\{rest}"));
    if !there.exists() {
        eprintln!("this computer shares nothing with itself: skipped");
        return;
    }
    let refused = throw(&[there, folder.join("not there")]);
    let kinds: Vec<_> = refused
        .iter()
        .map(|one| one.as_ref().unwrap_err().kind())
        .collect();
    assert_eq!(kinds, [io::ErrorKind::Unsupported, io::ErrorKind::NotFound]);
    assert_eq!(fs::read(&here).unwrap(), b"precious");
    fs::remove_dir_all(folder).unwrap();
}

/// One of the person's settings for the bin of a disk, which is as it was when this goes.
struct Setting {
    key: String,
    name: &'static str,
    was: Option<u32>,
}

impl Setting {
    fn new(path: &Path, name: &'static str, value: u32) -> Self {
        let key = bins::settings(&bins::top(path).unwrap()).unwrap();
        let key = format!(r"HKCU\{key}");
        let known = reg(&["query", &key, "/v", name]);
        let was = known.as_deref().and_then(|text| text.split("0x").nth(1));
        let was = was.map(|number| u32::from_str_radix(number.trim(), 16).unwrap());
        let setting = Self { key, name, was };
        setting.set(value);
        setting
    }

    fn set(&self, value: u32) {
        let value = value.to_string();
        let words = [
            "add",
            &self.key,
            "/v",
            self.name,
            "/t",
            "REG_DWORD",
            "/f",
            "/d",
            &value,
        ];
        reg(&words).unwrap();
    }
}

impl Drop for Setting {
    fn drop(&mut self) {
        match self.was {
            Some(was) => self.set(was),
            None => drop(reg(&["delete", &self.key, "/v", self.name, "/f"])),
        }
    }
}

fn reg(words: &[&str]) -> Option<String> {
    let answer = Tools::system()
        .tool("reg")
        .unwrap()
        .args(words)
        .run()
        .unwrap();
    answer.ok().then(|| answer.text())
}

/// The variables that tell [`throws_as_told`] what to do.
const PATH: &str = "MAIA_TEST_THROW";
const BARE: &str = "MAIA_TEST_THROW_BARE";

/// Does nothing but in a program of its own, that [`thrown_elsewhere`] starts: the system reads
/// the settings of the bin once for each program.
#[test]
fn throws_as_told() {
    let Some(path) = std::env::var_os(PATH).map(PathBuf::from) else {
        return;
    };
    if std::env::var_os(BARE).is_none() {
        let done = throw(&[path]).pop().unwrap();
        return match done {
            Ok(there) => println!("\nthrown: {:?}\n", there.is_some()),
            Err(error) => println!("\nrefused: {:?}: {error}\n", error.kind()),
        };
    }
    // With nothing but the guard between it and the end.
    let is_refused = on_own_thread(|| {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let operation = start(&seen).unwrap();
        let text = wide::text(path.as_os_str()).unwrap();
        // SAFETY: the text lives through the call, and all is used on this thread alone.
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(wide::pointer(&text), None).unwrap();
            let none = None::<&IFileOperationProgressSink>;
            operation.DeleteItem(&item, none).unwrap();
            let _ = operation.PerformOperations();
        }
        lock(&seen).refused
    });
    println!("\nguarded: {}\n", is_refused.unwrap());
}

/// What a new program says of throwing `path` away, `bare` with the guard alone.
fn thrown_elsewhere(path: &Path, bare: bool) -> String {
    let ours = std::env::current_exe().unwrap();
    let name = ours.file_stem().unwrap().to_str().unwrap();
    let tool = Tools::stand_ins(ours.parent().unwrap()).tool(name).unwrap();
    let test = concat!(module_path!(), "::throws_as_told");
    let test = test.split_once("::").unwrap().1;
    let mut tool = tool.args(["--exact", test, "--nocapture"]).env(PATH, path);
    if bare {
        tool = tool.env(BARE, "1");
    }
    let answer = tool.run().unwrap();
    assert!(answer.ok(), "{} {}", answer.text(), answer.complaint);
    let text = answer.text();
    let mut lines = text.lines();
    let said = lines.find(|line| {
        ["thrown: ", "refused: ", "guarded: "]
            .iter()
            .any(|start| line.starts_with(start))
    });
    said.unwrap_or_else(|| panic!("{text}")).to_owned()
}

/// Bytes that are nobody else's.
fn many(megabytes: usize) -> Vec<u8> {
    (0..megabytes << 20)
        .map(|at| (at * 31 % 251) as u8)
        .collect()
}

/// All of it rests on this: the system tells before it deletes what the bin has no room for.
#[test]
fn what_is_too_large_for_the_bin_stays_byte_for_byte() {
    if !is_thrown_away() {
        return;
    }
    let _turn = turn();
    let folder = folder("large");
    let _setting = Setting::new(&folder, "MaxCapacity", 2);
    let bytes = many(12);
    let (alone, within) = (folder.join("large.bin"), folder.join("box"));
    fs::create_dir(&within).unwrap();
    fs::write(&alone, &bytes).unwrap();
    fs::write(within.join("large.bin"), &bytes).unwrap();
    fs::write(within.join("small.txt"), "small").unwrap();
    for bare in [false, true] {
        for path in [&alone, &within] {
            let said = thrown_elsewhere(path, bare);
            let expected = if bare {
                "guarded: true"
            } else {
                "refused: Other"
            };
            assert!(said.starts_with(expected), "{}: {said}", path.display());
            assert!(fs::read(&alone).unwrap() == bytes);
            assert!(fs::read(within.join("large.bin")).unwrap() == bytes);
            assert_eq!(fs::read(within.join("small.txt")).unwrap(), b"small");
        }
    }
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn nothing_goes_where_the_bin_is_turned_off() {
    if !is_thrown_away() {
        return;
    }
    let _turn = turn();
    let folder = folder("off");
    let _setting = Setting::new(&folder, "NukeOnDelete", 1);
    let within = folder.join("box");
    fs::create_dir(&within).unwrap();
    let path = within.join("precious.txt");
    fs::write(&path, "precious").unwrap();
    for bare in [false, true] {
        for thing in [&path, &within] {
            let said = thrown_elsewhere(thing, bare);
            let expected = if bare {
                "guarded: true"
            } else {
                "refused: Unsupported"
            };
            assert!(said.starts_with(expected), "{}: {said}", thing.display());
            assert_eq!(fs::read(&path).unwrap(), b"precious");
        }
    }
    fs::remove_dir_all(folder).unwrap();
}
