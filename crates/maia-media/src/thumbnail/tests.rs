use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use maia_base::Wake;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use super::*;
use crate::picture::encode_png;
use crate::testing::{Folder, plain, shell, wait};

const GREEN: [u8; 4] = [20, 180, 40, 255];

fn maker(folder: &Folder) -> Maker {
    Maker::new(Sources {
        tools: Tools::stand_ins(&folder.join("bin")),
        shared: folder.join("shared"),
        scratch: folder.join("scratch"),
        data: vec![folder.join("data")],
        type_of: Arc::new(
            |name| match Path::new(name).extension().and_then(OsStr::to_str) {
                Some("mp4" | "film") => "video/mp4".to_owned(),
                Some("heic") => "image/heif".to_owned(),
                _ => "application/octet-stream".to_owned(),
            },
        ),
    })
}

fn picture(folder: &Folder, name: &str, width: u32, height: u32) -> Arc<Path> {
    let png = encode_png(&plain(width, height, GREEN), &[]).unwrap();
    folder.file(name, png).into()
}

fn wanted(path: &Arc<Path>, side: u32) -> Wanted {
    Wanted {
        path: Arc::clone(path),
        modified: modified(path),
        side,
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

fn thumbnails(folder: &Folder, budget: usize) -> Thumbnails {
    Thumbnails::new(Arc::new(maker(folder)), Wake::none(), budget)
}

/// A thumbnailer for films, which notes each run and does what `script` says.
fn film_thumbnailer(folder: &Folder, script: &str) {
    folder.file(
        "data/thumbnailers/film.thumbnailer",
        "[Thumbnailer Entry]\nExec=film %i %o %s\nMimeType=video/mp4;image/heif;\n",
    );
    let log = folder.join("runs");
    folder.program(
        "film",
        &format!("echo \"$1 $3\" >> {}\n{script}", shell(&log)),
    );
}

fn runs(folder: &Folder) -> usize {
    fs::read_to_string(folder.join("runs")).map_or(0, |log| log.lines().count())
}

#[test]
fn a_thumbnail_is_kept_for_the_other_programs_when_it_is_worth_it() {
    let folder = Folder::new();
    let maker = maker(&folder);
    let large = picture(&folder, "large.png", 400, 200);
    let small = picture(&folder, "small.png", 100, 50);
    for path in [&large, &small] {
        let made = maker
            .make(path, modified(path), 64, &Cancel::new())
            .unwrap();
        assert_eq!(made.pixels.size(), [64, 32]);
        assert_eq!(made.pixels.at(3, 3), GREEN);
    }
    // Kept in the size that is shared, not in the one asked for.
    let kept: Vec<_> = fs::read_dir(folder.join("shared/normal"))
        .unwrap()
        .collect();
    assert_eq!(kept.len(), 1);
    let kept = fs::read(kept[0].as_ref().unwrap().path()).unwrap();
    assert_eq!(crate::picture::size(&kept), Some([128, 64]));
    // It is what is shown from then on, with the size of the original.
    let modified = modified(&large);
    fs::write(&large, "no picture any more").unwrap();
    let again = maker.make(&large, modified, 64, &Cancel::new()).unwrap();
    assert_eq!((again.size, again.pixels.size()), ([400, 200], [64, 32]));
}

#[test]
fn a_thumbnailer_that_fails_is_not_asked_again_until_the_file_changes() {
    let folder = Folder::new();
    film_thumbnailer(&folder, "exit 1");
    let maker = maker(&folder);
    let film = folder.file("film.mp4", "film");
    let at = |seconds| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
    for _ in 0..3 {
        assert_eq!(maker.make(&film, at(1000), 128, &Cancel::new()), None);
    }
    assert_eq!(runs(&folder), 1);
    maker.make(&film, at(2000), 128, &Cancel::new());
    assert_eq!(runs(&folder), 2);
    // One that was stopped has not failed.
    let cancel = Cancel::new();
    cancel.cancel();
    maker.make(&film, at(3000), 128, &cancel);
    maker.make(&film, at(3000), 128, &Cancel::new());
    assert!(runs(&folder) >= 3);
}

/// As with a stick that is pulled out meanwhile and is there again later.
#[test]
fn a_file_that_was_gone_for_a_moment_has_not_failed() {
    let folder = Folder::new();
    let made = encode_png(&plain(300, 300, GREEN), &[]).unwrap();
    let made = folder.file("made.png", made);
    let away = folder.join("away");
    let script = format!(
        "[ -e {0} ] || {{ mv \"$1\" {0}; exit 1; }}; cp {1} \"$2\"",
        shell(&away),
        shell(&made)
    );
    film_thumbnailer(&folder, &script);
    let film = folder.file("film.mp4", "film");
    let changed = modified(&film);
    let make = || maker(&folder).make(&film, changed, 128, &Cancel::new());
    assert_eq!(make(), None);
    assert!(away.exists());
    fs::copy(&away, &film).unwrap();
    assert!(make().is_some());
}

/// As when the system had too much to do, or had no codec for it yet.
#[test]
fn what_failed_is_made_when_it_is_asked_for_again() {
    let folder = Folder::new();
    let made = encode_png(&plain(300, 300, GREEN), &[]).unwrap();
    let made = folder.file("made.png", made);
    let ready = folder.join("ready");
    let script = format!("[ -e {} ] && cp {} \"$2\"", shell(&ready), shell(&made));
    film_thumbnailer(&folder, &script);
    let film = wanted(&folder.file("film.mp4", "film").into(), 128);
    let thumbnails = thumbnails(&folder, USUAL_BUDGET);
    let failed = || thumbnails.failed(&film.path, film.modified).then_some(());
    thumbnails.show(1, vec![film.clone()]);
    wait(failed);
    fs::write(&ready, "").unwrap();
    // By itself it is not tried all the time.
    thumbnails.show(1, vec![]);
    thumbnails.show(1, vec![film.clone()]);
    wait(|| thumbnails.is_idle().then_some(()));
    assert_eq!((failed(), runs(&folder)), (Some(()), 1));
    // A picture that is still open says so, and does not seem to be on its way.
    thumbnails.let_failures_age();
    assert!(failed().is_some());
    thumbnails.try_again();
    wait(|| thumbnails.get(&film.path, film.modified, 128));
    assert!(failed().is_none());
}

#[test]
fn a_photo_goes_to_the_quicker_program_for_its_size() {
    let folder = Folder::new();
    folder.file(
        "made.png",
        encode_png(&plain(300, 300, GREEN), &[]).unwrap(),
    );
    let copy = format!("cp {}/made.png \"$2\"", shell(&folder));
    film_thumbnailer(&folder, &copy);
    folder.program(
        "heif-dec",
        &format!("touch {}/developed; {copy}", shell(&folder)),
    );
    let maker = maker(&folder);
    let photo = folder.file("photo.heic", "photo");
    let make = |side| maker.make(&photo, modified(&photo), side, &Cancel::new());
    assert_eq!(make(200).unwrap().pixels.size(), [200, 200]);
    assert!(!folder.join("developed").exists());
    assert_eq!(make(1000).unwrap().pixels.size(), [300, 300]);
    assert!(folder.join("developed").exists());
}

#[test]
fn music_shows_the_cover_of_its_album() {
    let folder = Folder::new();
    folder.file("made.png", encode_png(&plain(30, 30, GREEN), &[]).unwrap());
    let script = format!(
        "case \"$*\" in *\"a song.mp3\"*) cat {0}/made.png;; *) exit 1;; esac",
        shell(&folder)
    );
    folder.program("ffmpeg", &script);
    let maker = maker(&folder);
    let song = folder.file("a song.mp3", "song");
    let cover = maker
        .make(&song, modified(&song), 64, &Cancel::new())
        .unwrap();
    assert_eq!(cover.pixels.at(3, 3), GREEN);
}

#[test]
fn what_can_have_a_thumbnail_is_known_by_its_name() {
    let folder = Folder::new();
    film_thumbnailer(&folder, "exit 1");
    let maker = maker(&folder);
    for name in ["a.PNG", "a.jpeg", "a.svg", "a.woff2"] {
        assert!(maker.can(name), "{name}");
    }
    assert!(!maker.can("a.film"), "the thumbnailers have not been read");
    maker.thumbnailers();
    assert!(maker.can("a.film") && !maker.can("a.txt") && !maker.can("png"));
}

#[test]
fn a_view_gets_what_it_shows() {
    let folder = Folder::new();
    let thumbnails = thumbnails(&folder, USUAL_BUDGET);
    let one = wanted(&picture(&folder, "one.png", 300, 200), 128);
    let broken = wanted(&folder.file("broken.png", "no picture").into(), 128);
    thumbnails.show(1, vec![one.clone(), broken.clone()]);
    let thumbnail = wait(|| thumbnails.get(&one.path, one.modified, 128));
    assert_eq!(
        (thumbnail.size, thumbnail.pixels.width()),
        ([300, 200], 128)
    );
    assert_eq!(thumbnail.colours.palette[0].0, [20, 180, 40]);
    assert_eq!(thumbnails.size(&one.path), Some([300, 200]));
    wait(|| {
        thumbnails
            .failed(&broken.path, broken.modified)
            .then_some(())
    });
    // Another size is served by the one there is until its own is ready.
    let larger = thumbnails.get(&one.path, one.modified, 1024).unwrap();
    assert_eq!(larger.id, thumbnail.id);
    thumbnails.show(
        1,
        vec![Wanted {
            side: 1024,
            ..one.clone()
        }],
    );
    let whole = wait(|| {
        let found = thumbnails.get(&one.path, one.modified, 1024)?;
        (found.id != thumbnail.id).then_some(found)
    });
    assert_eq!(whole.pixels.size(), [300, 200]);
    // There is nothing larger to be made of it.
    thumbnails.show(
        1,
        vec![Wanted {
            side: 4096,
            ..one.clone()
        }],
    );
    assert!(thumbnails.is_idle());
    // Of another time there is none.
    assert!(thumbnails.get(&one.path, None, 128).is_none());
}

#[test]
fn a_file_that_is_forgotten_is_made_again() {
    let folder = Folder::new();
    let thumbnails = thumbnails(&folder, USUAL_BUDGET);
    let one = wanted(&picture(&folder, "one.png", 30, 20), 128);
    thumbnails.show(1, vec![one.clone()]);
    let before = wait(|| thumbnails.get(&one.path, one.modified, 128));
    let blue = [0, 0, 200, 255];
    fs::write(&one.path, encode_png(&plain(30, 20, blue), &[]).unwrap()).unwrap();
    thumbnails.forget(&one.path);
    let after = wait(|| thumbnails.get(&one.path, one.modified, 128));
    assert!(after.id != before.id && after.pixels.at(1, 1) == blue);
    assert_eq!(thumbnails.bytes(), after.pixels.bytes());
    // One that changed is made again as well, and what it was before is not kept.
    fs::write(&one.path, encode_png(&plain(40, 40, GREEN), &[]).unwrap()).unwrap();
    let file = fs::File::options().write(true).open(&one.path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(9))
        .unwrap();
    let changed = wanted(&one.path, 128);
    thumbnails.show(1, vec![changed.clone()]);
    let newest = wait(|| thumbnails.get(&one.path, changed.modified, 128));
    assert_eq!(newest.size, [40, 40]);
    assert!(thumbnails.get(&one.path, one.modified, 128).is_none());
    assert_eq!(thumbnails.bytes(), newest.pixels.bytes());
}

#[test]
fn what_scrolled_away_is_stopped_or_never_begun() {
    let folder = Folder::new();
    film_thumbnailer(&folder, "sleep 30");
    let thumbnails = thumbnails(&folder, USUAL_BUDGET);
    let films: Vec<Wanted> = (0..40)
        .map(|number| wanted(&folder.file(&format!("{number}.mp4"), "film").into(), 128))
        .collect();
    thumbnails.show(1, films.clone());
    wait(|| (runs(&folder) > 0).then_some(()));
    let begun = Instant::now();
    let shown = wanted(&picture(&folder, "one.png", 300, 200), 128);
    thumbnails.show(1, vec![shown.clone()]);
    wait(|| thumbnails.get(&shown.path, shown.modified, 128));
    wait(|| thumbnails.is_idle().then_some(()));
    assert!(
        begun.elapsed() < Duration::from_secs(5),
        "the films were waited for"
    );
    assert!(runs(&folder) <= 4, "only those that had begun");
    // Stopped is not failed: they are there again when they are scrolled back to.
    assert!(!thumbnails.failed(&films[0].path, films[0].modified));
    assert!(!folder.join("shared/fail").exists());
}

#[test]
fn the_view_that_changed_last_goes_first_and_its_own_order_holds() {
    let folder = Folder::new();
    // One at a time is needed to see an order: all workers but one are kept busy.
    film_thumbnailer(
        &folder,
        &format!(
            "while [ ! -e {}/go ]; do sleep 0.01; done; exit 1",
            shell(&folder)
        ),
    );
    let thumbnails = thumbnails(&folder, USUAL_BUDGET);
    let films = |names: &[&str]| -> Vec<Wanted> {
        let film = |name: &&str| wanted(&folder.file(&format!("{name}.mp4"), "film").into(), 128);
        names.iter().map(film).collect()
    };
    let busy = maia_base::work::threads(4);
    let blockers: Vec<String> = (0..busy).map(|number| format!("busy{number}")).collect();
    let blockers: Vec<&str> = blockers.iter().map(String::as_str).collect();
    thumbnails.show(9, films(&blockers));
    wait(|| (runs(&folder) == busy).then_some(()));
    let mut list = films(&["list1", "list2"]);
    thumbnails.show(1, list.clone());
    thumbnails.show(2, films(&["preview"]));
    thumbnails.show(1, list.clone());
    let order = |thumbnails: &Thumbnails| thumbnails.waiting_names();
    assert_eq!(
        order(&thumbnails),
        ["preview.mp4", "list1.mp4", "list2.mp4"]
    );
    list.reverse();
    thumbnails.show(1, list);
    assert_eq!(
        order(&thumbnails),
        ["list2.mp4", "list1.mp4", "preview.mp4"]
    );
    thumbnails.show(2, vec![]);
    assert_eq!(order(&thumbnails), ["list2.mp4", "list1.mp4"]);
    folder.file("go", "");
    wait(|| thumbnails.is_idle().then_some(()));
}

#[test]
fn memory_stays_within_its_budget_and_what_is_shown_stays() {
    let folder = Folder::new();
    // Room for ten of them.
    let budget = 10 * 64 * 64 * 4;
    let thumbnails = thumbnails(&folder, budget);
    let all: Vec<Wanted> = (0..40)
        .map(|number| wanted(&picture(&folder, &format!("{number}.png"), 90, 90), 64))
        .collect();
    let kept = all[0].clone();
    for few in all.chunks(5) {
        thumbnails.show(1, few.to_vec());
        thumbnails.show(2, vec![kept.clone()]);
        wait(|| thumbnails.is_idle().then_some(()));
        for one in few {
            assert!(thumbnails.get(&one.path, one.modified, 64).is_some());
        }
        assert!(thumbnails.bytes() <= budget);
    }
    assert!(thumbnails.get(&kept.path, kept.modified, 64).is_some());
    assert!(thumbnails.get(&all[5].path, all[5].modified, 64).is_none());
    // More on show than twice the budget: some keep their icons, and it comes to rest.
    thumbnails.show(1, all.clone());
    wait(|| thumbnails.is_idle().then_some(()));
    assert!(thumbnails.bytes() > 2 * budget);
    assert!(thumbnails.bytes() <= 2 * budget + 5 * 64 * 64 * 4);
    // There is room again once fewer are shown.
    let last = all[29].clone();
    assert!(thumbnails.get(&last.path, last.modified, 64).is_none());
    thumbnails.show(1, vec![last.clone()]);
    wait(|| thumbnails.get(&last.path, last.modified, 64));
}

#[test]
fn a_smaller_budget_holds_from_then_on() {
    let folder = Folder::new();
    let one = 64 * 64 * 4;
    let thumbnails = thumbnails(&folder, 20 * one);
    let all: Vec<Wanted> = (0..10)
        .map(|number| wanted(&picture(&folder, &format!("{number}.png"), 90, 90), 64))
        .collect();
    thumbnails.show(1, all);
    wait(|| thumbnails.is_idle().then_some(()));
    thumbnails.show(1, vec![]);
    assert_eq!(thumbnails.bytes(), 10 * one);
    thumbnails.set_budget(4 * one);
    assert!(thumbnails.bytes() <= 4 * one);
}

#[test]
fn sides_are_the_next_larger_ones() {
    assert_eq!(
        [1.0, 64.0, 64.5, 600.0, 9000.0].map(side_for),
        [64, 64, 128, 1024, 4096]
    );
}
