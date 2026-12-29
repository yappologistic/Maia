use super::*;
use crate::testing::{folder, put};
use crate::update::Updater;
use crate::update::release::{Found, parse};
use maia_base::Wake;
use maia_base::work::Cancel;

const NUMBER: &str = "9.9.9";

fn sum(bytes: &[u8]) -> String {
    let mut digest = Digest::new(Way::Sha256).unwrap();
    digest.add(bytes).unwrap();
    hex(&digest.end().unwrap())
}

fn name() -> String {
    format!("Maia-{NUMBER}-windows-{}-setup.exe", std::env::consts::ARCH)
}

/// A release with a setup, the sums of it in a list, and what the server says of its sum.
fn release(says: &str) -> Release {
    let file = |name: &str, more: &str| {
        let below = "https://github.com/yappologistic/Maia/releases/download/v9.9.9";
        format!(r#"{{"name":"{name}","browser_download_url":"{below}/{name}"{more}}}"#)
    };
    let digest = format!(r#","digest":"sha256:{says}""#);
    let files = [file(&name(), &digest), file(SUMS, "")].join(",");
    let answer = format!(r#"{{"tag_name":"v{NUMBER}","assets":[{files}]}}"#);
    match parse(answer.as_bytes()) {
        Some(Found::Release(release)) => release,
        other => panic!("{other:?}"),
    }
}

/// Serves `setup`, with `listed` for its sum.
fn serves(setup: &'static [u8], listed: String) -> Arc<Fetch> {
    Arc::new(move |address, to| {
        let bytes = match address.rsplit('/').next() {
            Some(SUMS) => format!("{listed}  {}\n", name()).into_bytes(),
            Some(one) if one == name() => setup.to_vec(),
            _ => return Err("404".into()),
        };
        match to {
            Some(file) => fs::write(file, bytes).map(|()| Vec::new()),
            None => Ok(bytes),
        }
        .map_err(|why| why.to_string())
    })
}

fn updater(at: &Path, fetch: Arc<Fetch>) -> Updater {
    let file = at.join("Maia/maia.exe");
    put(&file, "MZ old");
    let program = Program {
        file,
        image: None,
        search: vec![],
    };
    let tools = Tools::stand_ins(&at.join("tools"));
    let mut updater = Updater::new(program, "0.8.0", at, &at.join("cache"), tools, Wake::none());
    updater.fetch = fetch;
    updater.means.is_installed = true;
    updater.means.is_raised = false;
    updater
}

fn apply(updater: &Updater, release: Release) -> State {
    updater.means.apply(release, &*updater.fetch, &|_| ())
}

#[test]
fn a_sum_is_written_as_everybody_writes_it() {
    let known = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(sum(b"abc"), known);
}

#[test]
fn a_setup_waits_only_when_every_sum_fits() {
    const SETUP_OF_IT: &[u8] = b"MZ new";
    let at = folder("windows-gets-ready");
    let right = sum(SETUP_OF_IT);
    let good = updater(&at, serves(SETUP_OF_IT, right.clone()));
    assert_eq!(apply(&good, release(&right)), State::Ready("v9.9.9".into()));
    let waiting = at.join("cache/updates");
    assert_eq!(fs::read(waiting.join(SETUP)).unwrap(), SETUP_OF_IT);
    assert_eq!(fs::read(waiting.join(COPY)).unwrap(), b"MZ old");
    assert_eq!(fs::read(at.join("Maia/maia.exe")).unwrap(), b"MZ old");
    // The next Maia says why nothing came of it.
    fs::remove_file(waiting.join(COPY)).unwrap();
    assert!(good.start_again().is_err());
    assert!(matches!(outcome(&waiting, "0.8.0"), Some(Went::Badly(_))));

    let other = "0".repeat(64);
    let script: &[u8] = b"echo";
    for (what, setup, listed, says, why) in [
        (
            "another file",
            b"MZ bad".as_slice(),
            &right,
            &right,
            "match",
        ),
        ("another list", SETUP_OF_IT, &other, &right, "contradict"),
        ("another answer", SETUP_OF_IT, &right, &other, "contradict"),
        (
            "no program",
            script,
            &sum(script),
            &sum(script),
            "should be",
        ),
    ] {
        let bad = updater(&at, serves(setup, listed.clone()));
        let State::Failed(words) = apply(&bad, release(says)) else {
            panic!("{what}");
        };
        assert!(words.contains(why), "{what}: {words}");
        assert!(!waiting.join(SETUP).exists(), "{what} stayed");
        assert!(bad.start_again().is_err(), "{what} is started");
    }
}

#[test]
fn with_other_rights_or_from_a_folder_nothing_is_fetched() {
    let at = folder("windows-stays");
    let fetch: Arc<Fetch> = Arc::new(|address, _| panic!("{address}"));
    let sum = "0".repeat(64);
    let mut updater = updater(&at, fetch);
    updater.means.is_raised = true;
    let State::Failed(why) = apply(&updater, release(&sum)) else {
        panic!("it goes on");
    };
    assert!(why.contains("administrator"), "{why}");
    updater.means.is_raised = false;
    updater.means.is_installed = false;
    assert!(!updater.replaces_itself());
    // The page would open, but not of a test.
    let State::Failed(why) = apply(&updater, release(&sum)) else {
        panic!("a page opened");
    };
    assert!(why.contains("stand-ins"), "{why}");
}

/// A program of Windows in the place of the setup, which knows nothing of Maia.
fn system(name: &str) -> Vec<u8> {
    let root = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    fs::read(root.join("System32").join(name)).unwrap()
}

#[test]
fn whatever_fails_the_old_one_is_there_after_it() {
    let at = folder("windows-fails");
    let (waiting, program, own) = (at.join("w"), at.join("Maia/maia.exe"), at.join("own.exe"));
    let old = b"MZ old";
    put(&own, old);
    let keys = Registry::in_file(&at.join("keys")).unwrap();
    let list = |number: &str| keys.set_text(ENTRY, "DisplayVersion", number).unwrap();
    let listed = || keys.text(ENTRY, "DisplayVersion").unwrap();
    let tried = |setup: &[u8], sum: &str| {
        put(&program, old);
        put(&waiting.join(SETUP), setup);
        let why = replace(&own, &waiting, &program, NUMBER, sum, &keys).unwrap_err();
        assert_eq!(fs::read(&program).unwrap(), old, "{why}");
        why
    };
    let why = tried(b"MZ changed since", &sum(b"MZ new"));
    assert!(why.contains("checksum"), "{why}");
    // It ends well with "/S", and what is there is not the new version.
    let fine = system("cmd.exe");
    let why = tried(&fine, &sum(&fine));
    assert!(why.contains("doesn't start"), "{why}");
    assert_eq!(listed(), None, "what the setup did not list is not listed");
    list("5.5.5");
    tried(&fine, &sum(&fine));
    assert_eq!(
        listed().as_deref(),
        Some("5.5.5"),
        "it is not from this setup"
    );
    list(NUMBER);
    tried(&fine, &sum(&fine));
    assert_eq!(listed().as_deref(), Some(VERSION));
    // It does not know "/S".
    let refuses = system("whoami.exe");
    let why = tried(&refuses, &sum(&refuses));
    assert!(why.contains("ended before"), "{why}");
    // Windows cannot start it, and shows no box that somebody would have to close.
    tried(b"MZ no program", &sum(b"MZ no program"));
    // Cut off while the old one was aside.
    put(&waiting.join(SETUP), &refuses);
    fs::remove_file(&program).unwrap();
    let cut = replace(&own, &waiting, &program, NUMBER, &sum(&refuses), &keys);
    assert!(cut.is_err());
}

#[test]
fn the_old_one_goes_back_over_a_program_that_still_runs() {
    let at = folder("windows-back");
    let (own, program) = (at.join("own.exe"), at.join("Maia/maia.exe"));
    put(&own, "MZ old");
    put(&program, system("ping.exe"));
    let cancel = Cancel::new();
    let hangs = Tool::program(&program).unwrap();
    let hangs = hangs.args(["-n", "30", "127.0.0.1"]).cancel(&cancel);
    let (done, begun) = std::thread::scope(|scope| {
        let runs = scope.spawn(|| hangs.run());
        while is_free(&program).is_ok() {
            std::thread::sleep(LOOK);
        }
        let is_held = put_over(&own, &program).is_err();
        let begun = Instant::now();
        let done = put_back(&own, &program);
        cancel.cancel();
        assert!(runs.join().unwrap().is_err(), "it did not run");
        assert!(is_held);
        (done, begun)
    });
    done.unwrap();
    assert!(begun.elapsed() < PUTS_BACK);
    assert_eq!(fs::read(&program).unwrap(), b"MZ old");
    assert_eq!(fs::read(&own).unwrap(), b"MZ old");
    // Nothing is in the way of the next one.
    put_back(&own, &program).unwrap();
    assert_eq!(fs::read_dir(at.join("Maia")).unwrap().count(), 1);
}

#[test]
fn how_it_went_is_told_once() {
    let at = folder("windows-tells");
    let went = |version: &str, failed: Option<&str>| {
        tell(&at, version.to_owned(), failed.map(str::to_owned));
        put(&at.join(SETUP), "MZ");
        put(&at.join("other.txt"), "somebody's");
    };
    assert_eq!(outcome(&at, NUMBER), None);
    went(NUMBER, None);
    assert_eq!(outcome(&at, NUMBER), Some(Went::Well(NUMBER.into())));
    assert_eq!(outcome(&at, NUMBER), None);
    assert!(!at.join(SETUP).exists() && at.join("other.txt").exists());
    went(NUMBER, Some("The disk is full"));
    let Some(Went::Badly(why)) = outcome(&at, "0.8.0") else {
        panic!("it is not told");
    };
    assert!(why.contains(NUMBER) && why.contains("The disk is full"));
    // What is said is true of the Maia that runs, or it is not said.
    went(NUMBER, None);
    assert_eq!(outcome(&at, "0.8.0"), None);
}

/// Somebody who opens Maia again meanwhile is told what it waits for, and then how it went.
#[test]
fn a_maia_that_is_in_the_way_says_so() {
    let at = folder("windows-waits");
    put(&at.join(COPY), "MZ");
    assert_eq!(outcome(&at, "0.8.0"), None, "it was only got ready");
    let runs = hold(&at.join(COPY)).unwrap();
    assert_eq!(outcome(&at, "0.8.0"), Some(Went::Waits));
    tell(&at, NUMBER.into(), Some("Another window".into()));
    drop(runs);
    assert!(matches!(outcome(&at, "0.8.0"), Some(Went::Badly(_))));
}

#[test]
fn a_program_that_runs_is_waited_for() {
    // This one runs.
    let own = std::env::current_exe().unwrap();
    assert!(is_in_use(&is_free(&own).unwrap_err()));
    let copy = folder("windows-free").join("copy.exe");
    fs::copy(&own, &copy).unwrap();
    is_free(&copy).unwrap();
}
