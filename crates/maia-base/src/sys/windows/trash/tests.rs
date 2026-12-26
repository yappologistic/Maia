//! With the bin of this very computer and the person's settings for it, so mostly where both are
//! thrown away afterwards: see [`is_thrown_away`].

use std::fs;
use std::sync::MutexGuard;
use std::time::Duration;

use windows::Win32::UI::Shell::{
    FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE,
};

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
const WAY: &str = "MAIA_TEST_THROW_WAY";

/// What stands between a thing and its end.
#[derive(Clone, Copy)]
enum Way {
    /// All there is.
    Whole,
    /// It is not looked whether there is room.
    NoRoom,
    /// Nothing but the guard, with these flags for the system.
    Guard(FILEOPERATION_FLAGS),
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
        flags => {
            let flags = FILEOPERATION_FLAGS(flags.parse().unwrap());
            let said = on_own_thread(|| guarded(&path, flags)).unwrap();
            return println!("\nsaid: {said}\n");
        }
    };
    match said {
        Ok(there) => println!("\nsaid: thrown to {}\n", there.display()),
        Err(error) => println!("\nsaid: refused, {:?}: {error}\n", error.kind()),
    }
}

/// Asks the system itself to throw `path` away, and tells all that the guard saw.
fn guarded(path: &Path, how: FILEOPERATION_FLAGS) -> String {
    let seen = Arc::new(Mutex::new(Seen::default()));
    lock(&seen).asked = vec![path.to_owned()];
    let operation = start(&seen, how).unwrap();
    let text = wide::text(path.as_os_str()).unwrap();
    // SAFETY: the text lives through the call, and all is used on this thread alone.
    let ended = unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(wide::pointer(&text), None).unwrap();
        let none = None::<&IFileOperationProgressSink>;
        operation.DeleteItem(&item, none).unwrap();
        operation.PerformOperations()
    };
    let seen = lock(&seen);
    let ended = ended.map_or_else(|error| error.code().0, |()| 0);
    let said = seen.said.join("; ");
    format!("guarded: {}, {ended:#x}, {said}", seen.refused)
}

/// What a new program says of throwing `path` away.
fn thrown_elsewhere(path: &Path, way: Way) -> String {
    let ours = std::env::current_exe().unwrap();
    let name = ours.file_stem().unwrap().to_str().unwrap();
    let tool = Tools::stand_ins(ours.parent().unwrap()).tool(name).unwrap();
    let test = concat!(module_path!(), "::throws_as_told");
    let test = test.split_once("::").unwrap().1;
    let way = match way {
        Way::Whole => "whole".to_owned(),
        Way::NoRoom => "no room".to_owned(),
        Way::Guard(flags) => flags.0.to_string(),
    };
    let tool = tool.args(["--exact", test, "--nocapture"]);
    let tool = tool.env(PATH, path).env(WAY, &way);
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
    // Should that ever not be seen, a file is still held by its net.
    let said = thrown_elsewhere(&alone, Way::NoRoom);
    assert!(said.starts_with("refused, Other"), "{said}");
    assert!(is_whole(), "{said}");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2, "{said}");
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
        (Way::Guard(HOW), "guarded: true"),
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

/// Writes past the tests, which show only what went wrong.
fn tell(line: &str) {
    use std::io::Write;
    let _ = writeln!(io::stderr(), "bin: {line}");
}

/// Shows what the system does with its bin, which is written nowhere: how much one holds that
/// nobody set, what is deleted for good, and what the guard hears of it. Nothing hangs on it.
#[test]
fn what_the_system_does_is_told() {
    if !is_thrown_away() {
        return;
    }
    let _turn = turn();
    let folder = folder("told");
    let top = bins::top(&folder).unwrap();
    let key = bins::settings(&top).unwrap();
    let set = || bins::number(bins::OWN, &key, "MaxCapacity");
    let before = set();
    let file = folder.join("first.txt");
    fs::write(&file, "first").unwrap();
    let said = thrown_elsewhere(&file, Way::Whole);
    let disk = crate::mounts::space(&folder).unwrap().0 >> 20;
    tell(&format!(
        "a disk of {disk} MB: {before:?}, then {:?} MB; {said}",
        set()
    ));

    let silent = FOF_NO_UI.0 | FOFX_RECYCLEONDELETE.0;
    let asking = FOF_NO_UI.0 & !FOF_NOCONFIRMATION.0;
    let ways = [
        ("ours", HOW.0),
        ("no undo", silent),
        ("warning", HOW.0 | FOF_WANTNUKEWARNING.0),
        ("early", HOW.0 | FOFX_EARLYFAILURE.0),
        ("both", HOW.0 | FOF_WANTNUKEWARNING.0 | FOFX_EARLYFAILURE.0),
        ("record", silent | FOFX_ADDUNDORECORD.0),
        (
            "asking",
            FOF_ALLOWUNDO.0 | FOFX_RECYCLEONDELETE.0 | asking | FOF_WANTNUKEWARNING.0,
        ),
    ];
    let small = Setting::new(&folder, "MaxCapacity", 2);
    let bytes = many(3);
    for (name, flags) in ways {
        for kind in ["file", "folder", "many", "deep"] {
            let path = laid(&folder, kind, &bytes);
            let said = thrown_elsewhere(&path, Way::Guard(FILEOPERATION_FLAGS(flags)));
            let is_there = if path.exists() { "there" } else { "gone" };
            tell(&format!("{name}, {kind}: {is_there}; {said}"));
            let path = wide::whole(&path).unwrap();
            let _ = fs::remove_file(&path).or_else(|_| fs::remove_dir_all(&path));
        }
    }
    // Whether what went last takes the room of what went before.
    let mut there = Vec::new();
    for name in ["one.bin", "two.bin", "three.bin"] {
        let path = folder.join(name);
        fs::write(&path, &bytes[..1 << 20]).unwrap();
        let said = thrown_elsewhere(&path, Way::NoRoom);
        there.extend(said.strip_prefix("thrown to ").map(PathBuf::from));
        let left: Vec<bool> = there.iter().map(|path| path.exists()).collect();
        tell(&format!("{name}: {left:?}; {said}"));
    }
    drop(small);
    fs::remove_dir_all(wide::whole(&folder).unwrap()).unwrap();
}

/// Something in `folder` that a bin with room for less than `bytes` cannot hold.
fn laid(folder: &Path, kind: &str, bytes: &[u8]) -> PathBuf {
    match kind {
        "file" => {
            let path = folder.join("large.bin");
            fs::write(&path, bytes).unwrap();
            path
        }
        "folder" => heavy(folder, bytes),
        "many" => {
            let within = heavy(folder, &bytes[..1 << 20]);
            fs::copy(within.join("large.bin"), within.join("other.bin")).unwrap();
            within
        }
        _ => {
            let within = folder.join("deep");
            let deep = within.join("a".repeat(120)).join("b".repeat(120));
            fs::create_dir_all(wide::whole(&deep).unwrap()).unwrap();
            fs::write(wide::whole(&deep.join("x")).unwrap(), "x").unwrap();
            within
        }
    }
}
