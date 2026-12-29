use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{TryRecvError, channel};

use super::*;
use crate::sys::downloads::SUMS;
use crate::testing::{calls, folder, put, stand_in, until};
use crate::update::fetch::{arguments, with};
use crate::update::{REPOSITORY, Updater};
use maia_base::Wake;

const VERSION: &str = "v9.9.9";

/// A release and the files in it. A test changes what it serves.
#[derive(Clone)]
struct Server(Vec<(String, Vec<u8>)>);

fn sum(bytes: &[u8]) -> String {
    let tool = Tools::system().tool("sha256sum").unwrap().input(bytes);
    let said = tool.run().unwrap().text();
    said.split_whitespace().next().unwrap().to_owned()
}

fn name(kind: Kind) -> String {
    kind.file("9.9.9")
}

impl Server {
    fn new() -> Self {
        let mut files: Vec<(String, Vec<u8>)> = vec![
            (name(Kind::Program), b"\x7fELF new".to_vec()),
            (name(Kind::Image), b"\x7fELF new image".to_vec()),
            (name(Kind::Deb), b"!<arch>\nnew".to_vec()),
            (name(Kind::Rpm), b"\xed\xab\xee\xdbnew".to_vec()),
            (name(Kind::Pacman), b"\x28\xb5\x2f\xfdnew".to_vec()),
        ];
        let line = |(name, bytes): &(String, Vec<u8>)| format!("{}  {name}\n", sum(bytes));
        let program = line(&files[0]);
        let list: Vec<String> = files.iter().map(line).collect();
        files.push((format!("{}.sha256", name(Kind::Program)), program.into()));
        files.push((SUMS.into(), list.concat().into()));
        Self(files)
    }

    fn set(&mut self, name: &str, bytes: &[u8]) {
        let file = self.0.iter_mut().find(|(one, _)| one == name);
        file.unwrap().1 = bytes.to_vec();
    }

    fn answer(&self) -> Vec<u8> {
        let files = self.0.iter().map(|(name, bytes)| {
            let below = format!("https://github.com/{REPOSITORY}/releases/download/{VERSION}");
            let size = bytes.len();
            format!(r#"{{"name":"{name}","browser_download_url":"{below}/{name}","size":{size}}}"#)
        });
        let files: Vec<String> = files.collect();
        format!(
            r#"{{"tag_name":"{VERSION}","assets":[{}]}}"#,
            files.join(",")
        )
        .into()
    }

    fn fetch(&self) -> Arc<Fetch> {
        let (server, answer) = (self.clone(), self.answer());
        Arc::new(move |address, to| {
            let name = address.rsplit('/').next().unwrap();
            let file = server.0.iter().find(|(one, _)| one == name);
            let bytes = match file {
                _ if address.contains("api.github.com") => answer.clone(),
                Some((_, bytes)) => bytes.clone(),
                None => return Err("404".into()),
            };
            match to {
                Some(path) => {
                    fs::write(path, bytes).unwrap();
                    Ok(vec![])
                }
                None => Ok(bytes),
            }
        })
    }
}

/// Says of each program that it runs or does not, once it may be started at all.
fn trial(runs: bool) -> Trial {
    Trial(Arc::new(move |file, version| {
        let mode = fs::metadata(file).unwrap().permissions().mode();
        runs && mode & 0o100 != 0 && version == "9.9.9"
    }))
}

/// An updater for a program in `at/bin`, with stand-ins in `at/tools`.
fn updater(at: &Path, server: &Server) -> Updater {
    let tools = at.join("tools");
    let real = Tools::system().find("sha256sum").unwrap();
    let real = real.to_str().unwrap();
    stand_in(&tools, "sha256sum", &format!("exec {real} \"$@\""));
    let file = at.join("bin/maia");
    put(&file, "\x7fELF old");
    let program = Program {
        file,
        image: None,
        search: vec![],
    };
    let tools = Tools::stand_ins(&tools);
    let (home, cache) = (at.join("home"), at.join("cache"));
    let mut updater = Updater::new(program, "0.8.0", &home, &cache, tools, Wake::none());
    updater.fetch = server.fetch();
    updater.means.trial = trial(true);
    updater
}

fn wait(updater: &Updater) -> State {
    let busy = |state| {
        matches!(
            state,
            State::Checking | State::Downloading(_) | State::Installing(_)
        )
    };
    until("it is done", || !busy(updater.state()));
    updater.state()
}

fn available(updater: &Updater) -> Release {
    updater.check();
    match wait(updater) {
        State::Available(release) => release,
        state => panic!("{state:?}"),
    }
}

fn install(updater: &Updater) -> State {
    let (held, is_over) = channel::<()>();
    updater.install(available(updater), held);
    let state = wait(updater);
    assert_eq!(is_over.try_recv(), Err(TryRecvError::Disconnected));
    state
}

fn failed(state: State) -> String {
    match state {
        State::Failed(words) => words,
        state => panic!("{state:?}"),
    }
}

fn read(path: PathBuf) -> Vec<u8> {
    fs::read(path).unwrap()
}

#[test]
fn a_checked_build_takes_the_place_of_the_old_one() {
    let at = folder("update");
    let server = Server::new();
    let mut updater = updater(&at, &server);
    let woken = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&woken);
    updater.wake = Wake::new(move || flag.store(true, Ordering::Relaxed));
    assert_eq!(install(&updater), State::Ready(VERSION.into()));
    assert!(woken.load(Ordering::Relaxed));
    let maia = at.join("bin/maia");
    assert_eq!(read(maia.clone()), b"\x7fELF new");
    let mode = fs::metadata(&maia).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
    assert_eq!(
        fs::read_dir(at.join("bin")).unwrap().count(),
        1,
        "nothing is left"
    );
    let said = updater.update_now().unwrap();
    assert_eq!(
        said,
        "Updated Maia 0.8.0 to 9.9.9; start it again to use it"
    );
    updater.version = "9.9.9".into();
    updater.check();
    assert_eq!(wait(&updater), State::Latest);
    assert_eq!(updater.update_now().unwrap(), "Maia 9.9.9 is the latest");
}

#[test]
fn a_wrong_download_changes_nothing() {
    let at = folder("update-wrong");
    let server = Server::new();
    let program = name(Kind::Program);
    let other = format!("{}  {program}\n", "0".repeat(64));
    let changed = |file: &str, bytes: &[u8]| {
        let mut server = server.clone();
        server.set(file, bytes);
        failed(install(&updater(&at, &server)))
    };
    assert!(changed(&program, b"\x7fELF bad").contains("checksum"));
    assert!(changed(&program, b"<html>").contains("isn't what"));
    assert!(changed(SUMS, other.as_bytes()).contains("contradict"));
    assert!(changed(SUMS, b"").contains("couldn't be read"));
    let named = format!("{program}.sha256");
    assert!(changed(&named, b"nonsense").contains("couldn't be read"));
    let good = updater(&at, &server);
    let mut release = available(&good);
    let file = release.files.0.iter_mut().find(|file| file.name == program);
    file.unwrap().sum = Some("1".repeat(64));
    good.install(release.clone(), ());
    assert!(
        failed(wait(&good)).contains("contradict"),
        "what the server knows"
    );
    let file = release.files.0.iter_mut().find(|file| file.name == program);
    let file = file.unwrap();
    (file.sum, file.size) = (None, Some(1));
    good.install(release, ());
    assert!(failed(wait(&good)).contains("checksum"), "its size");
    let mut broken = updater(&at, &server);
    broken.fetch = server.fetch();
    broken.means.trial = trial(false);
    assert!(failed(install(&broken)).contains("doesn't run"));
    assert_eq!(read(at.join("bin/maia")), b"\x7fELF old");
    assert_eq!(
        fs::read_dir(at.join("bin")).unwrap().count(),
        1,
        "nothing is left"
    );
}

#[test]
fn a_package_goes_to_its_manager() {
    let at = folder("update-package");
    let tools = at.join("tools");
    let server = Server::new();
    let keep = format!("for last; do :; done; cp \"$last\" '{}/got'", at.display());
    for (query, owner, manager, kind, options) in [
        ("dpkg-query", "echo \"maia: $2\"", "dpkg", Kind::Deb, "-i"),
        ("rpm", "printf maia", "rpm", Kind::Rpm, "-U"),
        (
            "pacman",
            "printf maia",
            "pacman",
            Kind::Pacman,
            "-U --noconfirm",
        ),
    ] {
        let _ = fs::remove_dir_all(&tools);
        let updater = updater(&at, &server);
        stand_in(
            &tools,
            "pkexec",
            "[ -e \"$D/deny\" ] && exit 126\nexec \"$@\"",
        );
        if query == manager {
            let both = format!("case $1 in -q*|-Q*) {owner};; *) {keep};; esac");
            stand_in(&tools, manager, &both);
        } else {
            stand_in(&tools, query, owner);
            stand_in(&tools, manager, &keep);
        }
        assert_eq!(install(&updater), State::Ready(VERSION.into()));
        let package = at.join("cache/updates").join(name(kind));
        let program = tools.join(manager);
        let expected = format!(
            "pkexec {} {options} {}",
            program.display(),
            package.display()
        );
        assert!(calls(&tools).contains(&expected), "{expected}");
        assert_eq!(
            read(at.join("got")),
            server.0.iter().find(|(n, _)| *n == name(kind)).unwrap().1
        );
        assert_eq!(fs::read_dir(at.join("cache/updates")).unwrap().count(), 0);
        assert_eq!(
            read(at.join("bin/maia")),
            b"\x7fELF old",
            "that is the manager's"
        );

        // The password was not given.
        put(&tools.join("deny"), "");
        assert!(failed(install(&updater)).contains("not given"));
        fs::remove_file(tools.join("deny")).unwrap();
        calls(&tools);
        // Neither a wrong package nor a program that does not run gets that far.
        let mut bad = server.clone();
        let mut bytes = server
            .0
            .iter()
            .find(|(n, _)| *n == name(kind))
            .unwrap()
            .1
            .clone();
        bytes.push(b'!');
        bad.set(&name(kind), &bytes);
        let mut updater = updater;
        updater.fetch = bad.fetch();
        assert!(failed(install(&updater)).contains("checksum"));
        updater.fetch = server.fetch();
        updater.means.trial = trial(false);
        assert!(failed(install(&updater)).contains("doesn't run"));
        assert!(!calls(&tools).iter().any(|call| call.starts_with("pkexec")));
    }
}

#[test]
fn an_image_is_replaced_as_a_whole() {
    let at = folder("update-image");
    let mut updater = updater(&at, &Server::new());
    let image = at.join("home/Maia.AppImage");
    put(&image, "\x7fELF old image");
    updater.means.program.image = Some(image.clone());
    assert_eq!(install(&updater), State::Ready(VERSION.into()));
    assert_eq!(read(image), b"\x7fELF new image");
    assert_eq!(read(at.join("bin/maia")), b"\x7fELF old");
}

#[test]
fn what_cannot_be_replaced_is_said() {
    let at = folder("update-elsewhere");
    let mut updater = updater(&at, &Server::new());
    updater.means.program.file = "/nowhere/maia".into();
    assert_eq!(install(&updater), State::NoWrite("/nowhere".into()));
    assert!(
        updater
            .update_now()
            .unwrap_err()
            .contains("the way it was installed")
    );
}

#[test]
fn requests_are_careful() {
    let api = arguments("https://api.github.com/x", None);
    assert_eq!(api[0], "-q", "no ~/.curlrc");
    let has = |a: &str, b: &str| api.windows(2).any(|pair| pair[0] == a && pair[1] == b);
    assert!(has("--proto", "=https") && has("--proto-redir", "=https"));
    assert!(has("--header", "Accept: application/vnd.github+json"));
    let at = folder("update-fetch");
    let tools = Tools::stand_ins(&at);
    let get = |address| with(&tools)(address, None);
    assert_eq!(
        get("https://x").unwrap_err(),
        "Checking for updates needs curl"
    );
    stand_in(&at, "curl", "echo body");
    assert_eq!(get("https://x").unwrap(), b"body\n");
    assert!(get("http://x").is_err() && get("file:///etc/passwd").is_err());
    stand_in(&at, "curl", "echo 'curl: (6) no such host' >&2; exit 6");
    assert!(get("https://x").unwrap_err().contains("no such host"));
}

#[test]
fn the_new_one_starts_when_this_one_has_ended() {
    let at = folder("update-again");
    let mut updater = updater(&at, &Server::new());
    fs::create_dir_all(at.join("home")).unwrap();
    // The script would wait for this process, so a stand-in tells what it was given.
    stand_in(
        &at.join("tools"),
        "sh",
        "/bin/echo \"$4\" > \"$D/pid\"; exec \"$5\"",
    );
    stand_in(&at.join("bin"), "maia", "");
    updater.means.program.file = at.join("bin/maia");
    updater.start_again().unwrap();
    until("it starts", || !calls(&at.join("bin")).is_empty());
    assert_eq!(
        read(at.join("tools/pid")),
        format!("{}\n", std::process::id()).as_bytes()
    );
}

#[test]
fn a_build_that_does_not_reach_the_disk_replaces_nothing() {
    let at = folder("update-disk");
    let mut updater = updater(&at, &Server::new());
    // Stands in for a disk that fails when it is to write the build down.
    updater.means.trial = Trial(Arc::new(|file, _| {
        fs::remove_file(file).unwrap();
        let pipe = rustix::fs::FileType::Fifo;
        rustix::fs::mknodat(rustix::fs::CWD, file, pipe, 0o700.into(), 0).is_ok()
    }));
    failed(install(&updater));
    assert_eq!(fs::read(at.join("bin/maia")).unwrap(), b"\x7fELF old");
}
