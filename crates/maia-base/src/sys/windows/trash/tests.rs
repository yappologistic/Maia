//! With the bin of this very computer and the person's settings for it, so mostly where both are
//! thrown away afterwards: see [`is_thrown_away`].

use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::MutexGuard;
use std::time::{Duration, Instant};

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
        let there = there.unwrap();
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
    if !maia_testkit::has("a computer that shares with itself", there.exists()) {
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
const WAY: &str = "MAIA_TEST_THROW_WAY";

/// What stands between a thing and its end.
#[derive(Clone, Copy)]
enum Way {
    /// All there is.
    Whole,
    /// It is not looked whether there is room.
    NoRoom,
    /// Nothing but the guard.
    Guard,
    /// All there is, for each thing in the folder at the same time.
    Each,
}

/// Does nothing but in a program of its own, that [`thrown_elsewhere`] starts: the system reads
/// the settings of the bin once for each program.
#[test]
fn throws_as_told() {
    let Some(path) = std::env::var_os(PATH).map(PathBuf::from) else {
        return;
    };
    let way = std::env::var(WAY).unwrap();
    let said = match way.as_str() {
        "whole" => throw(&[path]).pop().unwrap(),
        "no room" => {
            let mut done = vec![None];
            on_own_thread(|| run(&[path], &[0], &mut done)).unwrap();
            done.pop().unwrap().unwrap()
        }
        "guard" => {
            let is_refused = on_own_thread(|| guarded(&path)).unwrap();
            return println!("\nsaid: guarded: {is_refused}\n");
        }
        _ => {
            let entries = fs::read_dir(path).unwrap();
            let mut paths: Vec<PathBuf> = entries.map(|entry| entry.unwrap().path()).collect();
            paths.sort_unstable();
            let done = throw(&paths).into_iter().map(Result::unwrap_or_default);
            let done: Vec<_> = done.map(|there| there.display().to_string()).collect();
            return println!("\nsaid: thrown to {}\n", done.join("|"));
        }
    };
    match said {
        Ok(there) => println!("\nsaid: thrown to {}\n", there.display()),
        Err(error) => println!("\nsaid: refused, {:?}: {error}\n", error.kind()),
    }
}

/// Asks the system itself to throw `path` away. True when the guard ended that.
fn guarded(path: &Path) -> bool {
    let seen = Arc::new(Mutex::new(Seen::default()));
    lock(&seen).asked = vec![path.to_owned()];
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
}

/// What a new program says of throwing `path` away.
fn thrown_elsewhere(path: &Path, way: Way) -> String {
    let ours = std::env::current_exe().unwrap();
    let name = ours.file_stem().unwrap().to_str().unwrap();
    let tool = Tools::stand_ins(ours.parent().unwrap()).tool(name).unwrap();
    let test = concat!(module_path!(), "::throws_as_told");
    let test = test.split_once("::").unwrap().1;
    let way = match way {
        Way::Whole => "whole",
        Way::NoRoom => "no room",
        Way::Guard => "guard",
        Way::Each => "each",
    };
    let tool = tool.args(["--exact", test, "--nocapture"]);
    let tool = tool.env(PATH, path).env(WAY, way);
    let answer = match tool.timeout(Duration::from_secs(20)).run() {
        Ok(answer) => answer,
        Err(error) => return format!("no answer: {error}"),
    };
    let text = answer.text();
    let said = text.lines().find_map(|line| line.strip_prefix("said: "));
    said.map_or_else(
        || format!("no answer: {text} {}", answer.complaint),
        str::to_owned,
    )
}

/// Bytes that are nobody else's.
fn many(megabytes: usize) -> Vec<u8> {
    (0..megabytes << 20)
        .map(|at| (at * 31 % 251) as u8)
        .collect()
}

/// A folder with a small file and a large one of `bytes`.
fn heavy(folder: &Path, bytes: &[u8]) -> PathBuf {
    let within = folder.join("box");
    fs::create_dir(&within).unwrap();
    fs::write(within.join("large.bin"), bytes).unwrap();
    fs::write(within.join("small.txt"), "small").unwrap();
    within
}

/// The system deletes what the bin has no room for, and says nothing before.
#[test]
fn what_is_too_large_for_the_bin_stays_byte_for_byte() {
    if !is_thrown_away() {
        return;
    }
    let _turn = turn();
    let folder = folder("large");
    let _setting = Setting::new(&folder, "MaxCapacity", 2);
    let bytes = many(12);
    let alone = folder.join("large.bin");
    fs::write(&alone, &bytes).unwrap();
    let within = heavy(&folder, &bytes);
    let is_whole = || {
        fs::read(&alone).unwrap() == bytes
            && fs::read(within.join("large.bin")).unwrap() == bytes
            && fs::read(within.join("small.txt")).unwrap() == b"small"
    };
    for path in [&alone, &within] {
        let said = thrown_elsewhere(path, Way::Whole);
        assert!(
            said.starts_with("refused, Other"),
            "{}: {said}",
            path.display()
        );
        assert!(is_whole(), "{}: {said}", path.display());
    }
    // Should that ever not be seen, a file is held by its net, and the guard keeps a folder.
    for path in [&alone, &within] {
        let said = thrown_elsewhere(path, Way::NoRoom);
        assert!(
            said.starts_with("refused, Other"),
            "{}: {said}",
            path.display()
        );
        assert!(is_whole(), "{}: {said}", path.display());
    }
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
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
    let ways = [
        (Way::Whole, "refused, Unsupported"),
        (Way::Guard, "guarded: true"),
    ];
    for (way, expected) in ways {
        for thing in [&path, &within] {
            let said = thrown_elsewhere(thing, way);
            assert!(said.starts_with(expected), "{}: {said}", thing.display());
            assert_eq!(fs::read(&path).unwrap(), b"precious");
        }
    }
    fs::remove_dir_all(folder).unwrap();
}

/// What fits by itself, but not with the others.
#[test]
fn of_many_that_are_too_much_together_none_is_lost() {
    if !is_thrown_away() {
        return;
    }
    let _turn = turn();
    let folder = folder("many");
    let _setting = Setting::new(&folder, "MaxCapacity", 2);
    let bytes = many(1);
    let within = folder.join("box");
    fs::create_dir(&within).unwrap();
    let paths: Vec<PathBuf> = (0..5).map(|n| within.join(format!("{n}.bin"))).collect();
    for path in &paths {
        fs::write(path, &bytes).unwrap();
    }
    let said = thrown_elsewhere(&within, Way::Each);
    let there = said
        .strip_prefix("thrown to ")
        .unwrap_or_else(|| panic!("{said}"));
    let there: Vec<&str> = there.split('|').collect();
    assert_eq!(there.len(), 5);
    for (path, there) in paths.iter().zip(there) {
        let at = if there.is_empty() {
            path
        } else {
            Path::new(there)
        };
        assert!(fs::read(at).unwrap() == bytes, "{}: {said}", path.display());
    }
    fs::remove_dir_all(folder).unwrap();
}

/// The paths in it are too long for most programs.
#[test]
fn a_deep_folder_goes_whole() {
    if !is_thrown_away() {
        return;
    }
    let _turn = turn();
    let folder = folder("deep");
    let within = folder.join("box");
    let below = Path::new(&"a".repeat(120)).join("b".repeat(120));
    fs::create_dir_all(wide::whole(&within.join(&below)).unwrap()).unwrap();
    fs::write(wide::whole(&within.join(&below).join("x")).unwrap(), "x").unwrap();
    let there = throw(&[within]).pop().unwrap().unwrap();
    let there = wide::whole(&there.join(below).join("x")).unwrap();
    assert_eq!(fs::read(there).unwrap(), b"x");
    fs::remove_dir_all(folder).unwrap();
}

/// Each has an answer of its own, however many go together.
#[test]
fn of_many_files_those_in_use_stay_and_all_others_go() {
    use std::io::Write;
    if !is_thrown_away() {
        return;
    }
    let _turn = turn();
    let folder = folder("some");
    let paths: Vec<PathBuf> = (0..256).map(|n| folder.join(format!("{n}.txt"))).collect();
    for path in &paths {
        fs::write(path, path.as_os_str().as_encoded_bytes()).unwrap();
    }
    let missing = folder.join("77.txt");
    fs::remove_file(&missing).unwrap();
    // For nobody else to read, write or delete.
    let hold = |n: usize| {
        let mut options = fs::OpenOptions::new();
        options.read(true).share_mode(0).open(&paths[n]).unwrap()
    };
    let held = [0, 100, 255].map(hold);
    let start = Instant::now();
    let done = throw(&paths);
    let _ = writeln!(io::stderr(), "bin: 252 of 256 in {:?}", start.elapsed());
    drop(held);
    assert_eq!(done.len(), 256);
    for (n, (path, there)) in paths.iter().zip(done).enumerate() {
        let content = path.as_os_str().as_encoded_bytes();
        if [0, 100, 255].contains(&n) {
            assert_eq!(there.unwrap_err().kind(), io::ErrorKind::ResourceBusy);
            assert_eq!(fs::read(path).unwrap(), content);
        } else if n == 77 {
            assert_eq!(there.unwrap_err().kind(), io::ErrorKind::NotFound);
        } else {
            assert_eq!(fs::read(there.unwrap()).unwrap(), content);
            assert!(!path.exists());
        }
    }
    // The three, and no second name of any.
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
    fs::remove_dir_all(folder).unwrap();
}

/// Says, past the tests, which show only what went wrong, what the nets cost.
#[test]
fn many_small_files_go_at_once() {
    use std::io::Write;
    if !is_thrown_away() {
        return;
    }
    let _turn = turn();
    let folder = folder("small");
    let paths: Vec<PathBuf> = (0..500).map(|n| folder.join(format!("{n}.txt"))).collect();
    for path in &paths {
        fs::write(path, "small").unwrap();
    }
    let start = Instant::now();
    let nets: Vec<_> = paths.iter().filter_map(|path| Net::below(path)).collect();
    for net in nets {
        net.settle(None).unwrap();
    }
    let nets = start.elapsed();
    let start = Instant::now();
    let done = paths.chunks(256).flat_map(throw).flatten().count();
    let all = start.elapsed();
    let _ = writeln!(
        io::stderr(),
        "bin: 500 files in {all:?}, of which the nets take {nets:?}"
    );
    assert_eq!(done, 500);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    fs::remove_dir_all(folder).unwrap();
}
