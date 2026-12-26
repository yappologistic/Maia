//! Office documents, made into PDF files by LibreOffice, whose pages are shown then.
//!
//! Each version of a document is converted once and kept in the person's cache.

use std::cmp::Reverse;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use maia_base::Sockets;
use maia_base::tool::Tools;
use maia_base::work::Cancel;
use maia_base::{files, uri};

use crate::thumbnail::md5_hex;

/// A large spreadsheet can take a while. After this it is given up.
const PATIENCE: Duration = Duration::from_secs(90);
/// How often one that waits for its turn looks whether it has come.
const LOOK: Duration = Duration::from_millis(30);
/// Converted documents kept, and what they may take on the disk.
const MOST_KEPT: usize = 200;
const MOST_BYTES: u64 = 512 << 20;

const REFUSED: &str = "Can't preview this document";
const TOO_SLOW: &str = "LibreOffice took too long to read this document";

/// Whether the extension is one of a document that LibreOffice is asked to convert.
pub fn is_office(extension: &str) -> bool {
    const KNOWN: [&str; 10] = [
        "docx", "doc", "odt", "rtf", "xlsx", "xls", "ods", "pptx", "ppt", "odp",
    ];
    KNOWN
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
}

/// The command of LibreOffice, by the name that this system has it under. None without it.
fn program(tools: &Tools) -> Option<&'static str> {
    ["soffice", "libreoffice"]
        .into_iter()
        .find(|name| tools.have(name))
}

/// Whether documents can be converted here.
pub fn can_convert(tools: &Tools) -> bool {
    program(tools).is_some()
}

/// The PDF of the document at `path`: from `cache`, a folder for these alone, or made now.
/// Blocks, for as long as LibreOffice takes; `cancel` ends that too. An error is a sentence for
/// the person, and means nothing once it was cancelled.
pub fn to_pdf(
    path: &Path,
    cache: &Path,
    tools: &Tools,
    cancel: &Cancel,
) -> Result<PathBuf, String> {
    convert(path, cache, tools, cancel, PATIENCE)
}

fn convert(
    path: &Path,
    cache: &Path,
    tools: &Tools,
    cancel: &Cancel,
    patience: Duration,
) -> Result<PathBuf, String> {
    let said = |error: io::Error| error.to_string();
    let path = std::path::absolute(path).map_err(said)?;
    let key = key(&path).map_err(said)?;
    let done = cache.join(format!("{key}.pdf"));
    if done.is_file() {
        return Ok(done);
    }
    let program = program(tools).ok_or(REFUSED)?;
    // What a private document says is private too.
    files::private_folder(cache).map_err(said)?;
    let _turn = wait_for_turn(cache, cancel).map_err(said)?;
    // Another one may have made it meanwhile.
    if done.is_file() {
        return Ok(done);
    }
    let stage = cache.join(format!(".part-{key}"));
    let _ = fs::remove_dir_all(&stage);
    files::private_folder(&stage).map_err(said)?;
    let made = run(program, &path, cache, &stage, tools, cancel, patience);
    let kept = made.and_then(|()| {
        let pdf = only_pdf(&stage).ok_or(REFUSED)?;
        fs::rename(pdf, &done).map_err(said)
    });
    let _ = fs::remove_dir_all(&stage);
    kept?;
    let _ = keep_newest(cache);
    Ok(done)
}

/// Names this version of the file.
fn key(path: &Path) -> io::Result<String> {
    let facts = fs::metadata(path)?;
    // A pipe would keep LibreOffice waiting.
    if !facts.is_file() {
        return Err(io::Error::other(REFUSED));
    }
    let since = facts.modified()?.duration_since(SystemTime::UNIX_EPOCH);
    let time = since.map_or(0, |time| time.as_nanos());
    let mut said = path.as_os_str().as_encoded_bytes().to_vec();
    said.extend(format!("\0{}\0{time}", facts.len()).into_bytes());
    Ok(md5_hex(&said))
}

/// One at a time, of all the programs with this cache: a second LibreOffice with the same
/// settings hands its work to the first and ends before there is a file.
fn wait_for_turn(cache: &Path, cancel: &Cancel) -> io::Result<File> {
    let mut options = OpenOptions::new();
    let options = options.create(true).truncate(false).write(true);
    let file = files::private(options).open(cache.join("lock"))?;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(TryLockError::Error(error)) => return Err(error),
        }
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        std::thread::sleep(LOOK);
    }
}

fn run(
    program: &str,
    path: &Path,
    cache: &Path,
    stage: &Path,
    tools: &Tools,
    cancel: &Cancel,
    patience: Duration,
) -> Result<(), String> {
    // Settings of its own: a LibreOffice that the person works with is neither asked to do this
    // nor locked out. One that was killed leaves its lock behind.
    let settings = cache.join("profile");
    let _ = fs::remove_file(settings.join(".lock"));
    let settings = uri::from_path(&settings);
    // Nor does it find the desktop, which starts programs for those that ask.
    let runtime = stage.join("run");
    files::private_folder(&runtime).map_err(|error| error.to_string())?;
    let answer = tools
        .tool(program)
        .map_err(|_| REFUSED)?
        .arg(format!("-env:UserInstallation={settings}"))
        .args(["--headless", "--norestore", "--nolockcheck"])
        .args(["--convert-to", "pdf", "--outdir"])
        .arg(stage)
        .arg(path)
        .env("XDG_RUNTIME_DIR", &runtime)
        .env("DBUS_SESSION_BUS_ADDRESS", "disabled:")
        .without_env("DISPLAY")
        .without_env("WAYLAND_DISPLAY")
        // It listens for a second LibreOffice, and will not start without. A document's own links
        // to the network lead nowhere.
        .confined([cache, &std::env::temp_dir()], Sockets::Own)
        .timeout(patience)
        .most_output(1 << 20)
        .cancel(cancel)
        .run();
    match answer {
        Ok(answer) if answer.ok() => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::TimedOut => Err(TOO_SLOW.to_owned()),
        _ => Err(REFUSED.to_owned()),
    }
}

/// What was made. Its name is not always that of the document with another ending.
fn only_pdf(stage: &Path) -> Option<PathBuf> {
    let files = fs::read_dir(stage)
        .ok()?
        .flatten()
        .map(|entry| entry.path());
    files
        .filter(|path| path.is_file())
        .find(|path| path.extension().is_some_and(|end| end == "pdf"))
}

/// Removes the oldest of those kept.
fn keep_newest(cache: &Path) -> io::Result<()> {
    let mut kept = vec![];
    for entry in fs::read_dir(cache)?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|end| end == "pdf")
            && let Ok(facts) = entry.metadata()
        {
            kept.push((facts.modified()?, facts.len(), path));
        }
    }
    kept.sort_by_key(|(modified, ..)| Reverse(*modified));
    let mut bytes = 0;
    for (place, (_, length, path)) in kept.iter().enumerate() {
        bytes += length;
        // The newest stays, however large: it is about to be shown.
        if place > 0 && (place >= MOST_KEPT || bytes > MOST_BYTES) {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::testing::{Folder, is_running};

    /// A LibreOffice that notes what it was asked for, and fails or takes its time for some.
    const PRETEND: &str = r#"here=$(dirname "$0"); echo "$*" >> "$here/log"
for last; do :; done; out=$8
case "$last" in *broken*) exit 1;; *slow*) sleep 60 & echo $! > "$here/child"; wait;; *nothing*) exit 0;; esac
echo "%PDF of $(cat "$last")" > "$out/$(basename "${last%.*}").pdf""#;

    fn calls(folder: &Folder) -> usize {
        let log = fs::read_to_string(folder.join("bin/log")).unwrap_or_default();
        log.lines().count()
    }

    #[test]
    fn a_document_is_converted_once_for_every_version() {
        let folder = Folder::new();
        folder.program("soffice", PRETEND);
        let tools = Tools::stand_ins(&folder.join("bin"));
        assert!(can_convert(&tools) && !can_convert(&Tools::stand_ins(&folder.join("none"))));
        let cache = folder.join("cache");
        let path = folder.file("Report 3.v2.docx", "one");
        let pdf = |path: &Path| to_pdf(path, &cache, &tools, &Cancel::new());
        let first = pdf(&path).unwrap();
        assert_eq!(fs::read_to_string(&first).unwrap(), "%PDF of one\n");
        assert_eq!(pdf(&path).unwrap(), first);
        assert_eq!(calls(&folder), 1, "the second time it is there");
        let log = fs::read_to_string(folder.join("bin/log")).unwrap();
        let settings = uri::from_path(&cache.join("profile"));
        let wanted = format!(
            "-env:UserInstallation={settings} --headless --norestore --nolockcheck \
             --convert-to pdf --outdir "
        );
        assert!(log.starts_with(&wanted), "{log}");
        assert!(log.trim_end().ends_with(path.to_str().unwrap()), "{log}");
        fs::write(&path, "another").unwrap();
        let second = pdf(&path).unwrap();
        assert_ne!(first, second);
        assert_eq!(fs::read_to_string(second).unwrap(), "%PDF of another\n");
        for name in ["broken.xls", "nothing.xls"] {
            assert_eq!(pdf(&folder.file(name, "")).unwrap_err(), REFUSED);
        }
        let left = fs::read_dir(&cache).unwrap().flatten();
        let parts = left.filter(|entry| entry.file_name().as_encoded_bytes().starts_with(b".part"));
        assert_eq!(parts.count(), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_document_does_not_get_at_the_desktop() {
        let folder = Folder::new();
        // Stands in for the bus, which would start a program for whoever asks.
        let bus = folder.join("bus");
        let _bus = std::os::unix::net::UnixListener::bind(&bus).unwrap();
        let note = format!(
            r#"echo "$DBUS_SESSION_BUS_ADDRESS|$XDG_RUNTIME_DIR|$DISPLAY$WAYLAND_DISPLAY|$(
stat -c %a "$XDG_RUNTIME_DIR")" > "$here/found"
perl -MSocket -e 'socket(my $s, AF_UNIX, SOCK_STREAM, 0) or exit;
connect($s, pack_sockaddr_un("{}")) and print "it answers"' >> "$here/found""#,
            bus.display()
        );
        folder.program("soffice", &format!("{PRETEND}\n{note}"));
        let tools = Tools::stand_ins(&folder.join("bin"));
        let cache = folder.join("cache");
        to_pdf(&folder.file("a.odt", "x"), &cache, &tools, &Cancel::new()).unwrap();
        let found = fs::read_to_string(folder.join("bin/found")).unwrap();
        let parts: Vec<&str> = found.trim_end().split('|').collect();
        assert_eq!(parts[0], "disabled:");
        assert!(Path::new(parts[1]).starts_with(&cache), "{found}");
        assert_eq!(parts[2..], ["", "700"], "{found}");
    }

    /// Runs only where there is a LibreOffice.
    #[test]
    fn libreoffice_can_work_like_that() {
        let folder = Folder::new();
        let tools = Tools::system();
        if !can_convert(&tools) {
            return;
        }
        let path = folder.file("a.rtf", r"{\rtf1\ansi Some text.\par}");
        let made = to_pdf(&path, &folder.join("cache"), &tools, &Cancel::new()).unwrap();
        assert!(fs::read(made).unwrap().starts_with(b"%PDF-"));
    }

    #[test]
    fn a_slow_one_is_ended_with_all_it_started() {
        let folder = Folder::new();
        folder.program("libreoffice", PRETEND);
        let tools = Tools::stand_ins(&folder.join("bin"));
        let path = folder.file("slow.odt", "");
        let gone = || {
            let child = fs::read_to_string(folder.join("bin/child")).unwrap();
            let begun = Instant::now();
            while is_running(&child) {
                let list = Tools::system().tool("ps").unwrap().args(["-axj"]).run();
                let list = list.unwrap().text();
                let ours: Vec<&str> = list
                    .lines()
                    .filter(|it| it.contains(child.trim()))
                    .collect();
                assert!(
                    begun.elapsed() < Duration::from_secs(5),
                    "{child} {ours:#?}"
                );
            }
        };
        let begun = Instant::now();
        let short = Duration::from_millis(300);
        let slow = convert(&path, &folder.join("c"), &tools, &Cancel::new(), short);
        assert_eq!(slow.unwrap_err(), TOO_SLOW);
        gone();
        let cancel = Cancel::new();
        std::thread::scope(|scope| {
            let work = scope.spawn(|| to_pdf(&path, &folder.join("c"), &tools, &cancel));
            std::thread::sleep(short);
            cancel.cancel();
            assert!(work.join().unwrap().is_err());
        });
        gone();
        assert!(begun.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn two_at_once_take_turns() {
        let folder = Folder::new();
        folder.program("soffice", &format!("sleep 0.1\n{PRETEND}"));
        let tools = Tools::stand_ins(&folder.join("bin"));
        let path = folder.file("a.odt", "text");
        let one = || to_pdf(&path, &folder.join("c"), &tools, &Cancel::new()).unwrap();
        std::thread::scope(|scope| {
            let both = [scope.spawn(one), scope.spawn(one)];
            let [first, second] = both.map(|work| work.join().unwrap());
            assert_eq!(first, second);
        });
        assert_eq!(calls(&folder), 1);
    }

    #[test]
    fn the_oldest_go() {
        let folder = Folder::new();
        for number in 0..=MOST_KEPT {
            let path = folder.file(&format!("{number}.pdf"), "x");
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(number as u64);
            let file = File::options().write(true).open(path).unwrap();
            file.set_modified(time).unwrap();
        }
        keep_newest(&folder).unwrap();
        assert!(!folder.join("0.pdf").exists() && folder.join("1.pdf").exists());
        let large = File::create(folder.join("5.pdf")).unwrap();
        large.set_len(MOST_BYTES).unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(5);
        large.set_modified(time).unwrap();
        drop(large);
        keep_newest(&folder).unwrap();
        assert!(!folder.join("5.pdf").exists() && !folder.join("4.pdf").exists());
        assert!(folder.join("6.pdf").exists());
    }
}
