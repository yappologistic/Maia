use std::fs;

use maia_base::Wake;
use maia_fs::tags;
use maia_testkit::{found, has};

use super::*;
use crate::fixture::{Fixture, has_mode, set_mode, until};
use crate::job::Task;
use crate::undo::{Keeper, Stack};

fn magick(folder: &Path, args: &[&str]) -> Option<String> {
    let tools = Tools::system();
    let tool = tools
        .tool(found("ImageMagick", magick::command(&tools))?)
        .unwrap();
    let answer = tool.args(args).within(folder).run().unwrap();
    Some(String::from_utf8(answer.or_complaint().unwrap()).unwrap())
}

/// "width height orientation" as the file has them.
fn stored(path: &Path) -> String {
    let format = ["-format", "%w %h %[orientation]\n", "info:"];
    let mut args = vec![path.to_str().unwrap()];
    args.extend(format);
    let said = magick(Path::new("/"), &args).unwrap();
    said.lines().next().unwrap().to_owned()
}

/// A picture 40 by 20 as stored, which its camera noted is to be shown turned to the right.
fn photo(f: &Fixture) -> Option<PathBuf> {
    magick(
        f.root(),
        &["-size", "40x20", "gradient:red-blue", "photo.jpg"],
    )?;
    let path = f.path("photo.jpg");
    let bytes = fs::read(&path).unwrap();
    let mut noted = b"\xff\xd8\xff\xe1\0\x22Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
    noted.extend(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0");
    noted.extend(&bytes[2..]);
    fs::write(&path, noted).unwrap();
    assert_eq!(stored(&path), "40 20 RightTop");
    Some(path)
}

fn turn(pictures: &[PathBuf], way: Turn, again: Made) -> Task {
    Task::Picture(Edit::Turn {
        pictures: pictures.to_vec(),
        way,
        again,
    })
}

#[test]
fn a_picture_is_turned_and_one_undo_goes_back_over_all_turns() {
    let f = Fixture::new("turn");
    let Some(photo) = photo(&f) else { return };
    let original = fs::read(&photo).unwrap();
    // Not every disk can keep them.
    let sea = ["sea".to_owned()];
    let tagged = tags::write(&photo, &sea).is_ok();
    set_mode(&photo, 0o640);
    let pictures = [photo.clone()];
    let mut stack = Stack::default();
    assert_eq!(stack.just_replaced(&pictures), Made::new());
    let first = turn(&pictures, Turn::Right, Made::new());
    assert_eq!(first.label().change(), "Rotate photo.jpg");
    f.done(first, &mut stack);
    assert_eq!(
        stored(&photo),
        "40 20 TopLeft",
        "turned from upright, and not to be again"
    );
    assert!(!tagged || tags::read(&photo) == sea);
    assert!(has_mode(&photo, 0o640));
    for turns in 2..5 {
        let again = stack.just_replaced(&pictures);
        assert_eq!(again.len(), 1);
        f.done(turn(&pictures, Turn::Right, again), &mut stack);
        assert_eq!(
            f.trash.list().len(),
            1,
            "only the original, after {turns} turns"
        );
    }
    f.undo(&mut stack);
    assert!(fs::read(&photo).unwrap() == original);
    assert!(stack.next_undo().is_none());
    // Someone else changed it since: that is not thrown away.
    f.done(turn(&pictures, Turn::Left, Made::new()), &mut stack);
    let again = stack.just_replaced(&pictures);
    let trashed = f.trash.list().len();
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&photo, &original).unwrap();
    f.done(turn(&pictures, Turn::Left, again), &mut stack);
    assert_eq!(f.trash.list().len(), trashed + 1);
    f.undo(&mut stack);
    assert!(fs::read(&photo).unwrap() == original);
}

#[test]
fn copies_of_another_size_are_made_beside_pictures() {
    let f = Fixture::new("resize");
    let Some(photo) = photo(&f) else { return };
    magick(f.root(), &["-size", "400x300", "gradient:", "big.png"]);
    magick(f.root(), &["-size", "300x600", "gradient:", "shot.jpg"]);
    let odd = f.odd("shot [1]: x%d", "shot [1] x%d");
    let shot = format!("{odd}.jpg");
    fs::rename(f.path("shot.jpg"), f.path(&shot)).unwrap();
    let mut stack = Stack::default();
    let resize = |names: &[&str], size| {
        let pictures = names.iter().map(|name| f.path(name)).collect();
        Task::Picture(Edit::Resize { pictures, size })
    };
    let both = ["big.png", &shot];
    let task = resize(&both, Size::Percent(50.0));
    assert_eq!(task.label().change(), "Resize 2 pictures");
    let outcome = f.done(task.clone(), &mut stack);
    let made = [
        f.path("big (200 px).png"),
        f.path(&format!("{odd} (300 px).jpg")),
    ];
    assert_eq!(outcome.made, made);
    assert_eq!(task.said(&outcome).unwrap(), "Saved 2 resized copies");
    assert!(stored(&made[0]).starts_with("200 150 ") && stored(&made[1]).starts_with("150 300 "));
    let task = resize(&["big.png"], Size::AtMost(1920));
    let outcome = f.done(task.clone(), &mut stack);
    assert_eq!(task.said(&outcome).unwrap(), "It's already within 1920 px");
    let outcome = f.done(resize(&["big.png"], Size::Percent(50.0)), &mut stack);
    assert_eq!(
        outcome.made,
        [f.path("big (200 px) (1).png")],
        "never over the first"
    );
    let task = resize(&["photo.jpg"], Size::Longer(80));
    let outcome = f.done(task.clone(), &mut stack);
    assert_eq!(task.said(&outcome).unwrap(), "Saved photo (80 px).jpg");
    assert_eq!(stored(&outcome.made[0]), "40 80 TopLeft", "upright");
    f.undo(&mut stack);
    assert!(!f.path("photo (80 px).jpg").exists() && photo.exists());
}

#[test]
fn a_part_is_cut_out_of_a_picture() {
    let f = Fixture::new("crop");
    if magick(f.root(), &["-size", "40x20", "xc:red", "a.gif"]).is_none() {
        return;
    }
    let area = Area {
        left: 0.25,
        top: 0.0,
        right: 0.75,
        bottom: 0.5,
    };
    let picture = f.path("a.gif");
    let outcome = f.run(Task::Picture(Edit::Crop { picture, area }));
    assert_eq!(
        outcome.made,
        [f.path("a (cropped).gif")],
        "{:?}",
        outcome.problems
    );
    assert!(stored(&outcome.made[0]).starts_with("20 10 "));
    // The area is one of the picture as it is seen: 20 by 40.
    let picture = photo(&f).unwrap();
    let outcome = f.run(Task::Picture(Edit::Crop { picture, area }));
    assert_eq!(stored(&outcome.made[0]), "10 20 TopLeft");
}

#[test]
fn what_is_no_picture_stays_as_it_is() {
    let f = Fixture::new("broken");
    if !has("ImageMagick", available(&Tools::system()).is_ok()) {
        return;
    }
    f.write("broken.png", "\u{89}PNG not really");
    fs::write(f.path("half.png"), b"\x89PNG\r\n\x1a\nnot really").unwrap();
    // ImageMagick would run this one if it were left to find out what it is.
    f.write(
        "script.png",
        "push graphic-context\nimage over 0,0 0,0 'big.txt'\npop graphic-context",
    );
    f.write("notes.txt", "x");
    let before = f.tree();
    let names = [
        "broken.png",
        "half.png",
        "script.png",
        "notes.txt",
        "gone.png",
    ];
    let pictures = names.map(|name| f.path(name));
    let outcome = f.run(turn(&pictures, Turn::Right, Made::new()));
    assert_eq!(
        (outcome.problems.len(), &outcome.record),
        (5, &None),
        "{:?}",
        outcome.problems
    );
    let size = Size::Percent(50.0);
    let pictures = pictures.to_vec();
    assert_eq!(
        f.run(Task::Picture(Edit::Resize { pictures, size }))
            .problems
            .len(),
        5
    );
    assert_eq!((f.tree(), f.trash.list().len()), (before, 0));
    assert!(can_change(Path::new("a.JPEG")) && !can_change(Path::new("a.heic")));
}

#[test]
fn another_picture_moved_there_since_the_last_turn_goes_to_the_trash() {
    let f = Fixture::new("moved-there");
    let Some(photo) = photo(&f) else { return };
    // Older than the turn, as a file that is moved keeps its date.
    let other = f.path("other.jpg");
    fs::copy(&photo, &other).unwrap();
    let theirs = fs::read(&other).unwrap();
    let pictures = [photo.clone()];
    let mut stack = Stack::default();
    f.done(turn(&pictures, Turn::Right, Made::new()), &mut stack);
    let again = stack.just_replaced(&pictures);
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::rename(&other, &photo).unwrap();
    f.done(turn(&pictures, Turn::Right, again), &mut stack);
    let trashed = f.trash.list();
    assert_eq!(trashed.len(), 2);
    f.undo(&mut stack);
    assert!(
        fs::read(&photo).unwrap() == theirs,
        "one Undo brings it back"
    );
}

#[test]
fn every_page_of_a_picture_is_turned_or_none() {
    let f = Fixture::new("pages");
    for name in ["scan.tiff", "moving.webp", "moving.gif"] {
        let pages = ["-delay", "10", "-size", "40x20", "xc:red", "xc:lime", name];
        if magick(f.root(), &pages).is_none() {
            return;
        }
        let picture = f.path(name);
        let one = |path: &Path| {
            let format = ["-format", "%w %h\n", "info:"];
            let args: Vec<_> = [path.to_str().unwrap()].into_iter().chain(format).collect();
            magick(f.root(), &args).unwrap().replace('\r', "")
        };
        assert_eq!(one(&picture), "40 20\n40 20\n", "{name}");
        // By its name it could hold only one.
        let misnamed = f.path("misnamed.jpg");
        fs::copy(&picture, &misnamed).unwrap();
        let outcome = f.run(turn(
            &[picture.clone(), misnamed.clone()],
            Turn::Left,
            Made::new(),
        ));
        assert_eq!(one(&picture), "20 40\n20 40\n", "{name}");
        assert_eq!(outcome.problems.len(), 1);
        assert_eq!(outcome.problems[0].path, misnamed);
        assert!(outcome.problems[0].text.contains("several pictures"));
        assert_eq!(f.trash.list().len(), 1, "{name}");
        f.trash.purge(&f.trash.list()[0]).unwrap();
        assert!(fs::read(&misnamed).unwrap().starts_with(match name {
            "scan.tiff" => b"II*\0",
            "moving.webp" => b"RIFF",
            _ => b"GIF8",
        }));
    }
}

#[test]
fn a_png_that_moves_is_left_as_it_is() {
    let f = Fixture::new("apng");
    let Some(photo) = photo(&f) else { return };
    let still = f.path("still.png");
    magick(f.root(), &["-size", "300x200", "gradient:", "still.png"]);
    // The part that says so goes right after the first, which is of a fixed length.
    let mut moving = fs::read(&still).unwrap();
    let part = b"\0\0\0\x08acTL\0\0\0\x02\0\0\0\0\xf3\x8d\x93\x70";
    moving.splice(33..33, part.iter().copied());
    let path = f.path("moving.png");
    fs::write(&path, &moving).unwrap();
    let pictures = vec![path.clone()];
    let resize = Edit::Resize {
        pictures: pictures.clone(),
        size: Size::Percent(50.0),
    };
    let crop = Edit::Crop {
        picture: path.clone(),
        area: Area {
            left: 0.0,
            top: 0.0,
            right: 0.5,
            bottom: 0.5,
        },
    };
    let before = f.tree().len();
    for task in [
        turn(&pictures, Turn::Left, Made::new()),
        Task::Picture(resize),
        Task::Picture(crop),
    ] {
        let outcome = f.run(task);
        assert!(outcome.problems[0].text.contains("a PNG that moves"));
        assert!(fs::read(&path).unwrap() == moving);
        assert_eq!(f.tree().len(), before);
    }
    // Not every version of its reader has the same word for no direction.
    let size = |path: &Path| stored(path).rsplit_once(' ').unwrap().0.to_owned();
    assert_eq!(size(&still), "300 200");
    let fine = f.run(turn(&[still.clone(), photo], Turn::Left, Made::new()));
    assert!(fine.is_ok(), "{:?}", fine.problems);
    assert_eq!(size(&still), "200 300");
}

/// What they write may have a time that is before ours, or come between the end of the job and
/// the moment it is written down.
#[test]
fn a_change_before_the_turn_was_written_down_is_not_lost() {
    let f = Fixture::new("turn-late");
    let Some(photo) = photo(&f) else { return };
    let theirs = fs::read(&photo).unwrap();
    let pictures = [photo.clone()];
    let mut stack = Stack::default();
    let outcome = f.run(turn(&pictures, Turn::Right, Made::new()));
    fs::write(&photo, &theirs).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    stack.record(outcome.record.unwrap());
    let again = stack.just_replaced(&pictures);
    f.done(turn(&pictures, Turn::Right, again), &mut stack);
    assert_eq!(f.trash.list().len(), 2);
    f.undo(&mut stack);
    assert!(fs::read(&photo).unwrap() == theirs);
}

#[test]
fn a_picture_turned_again_after_a_restart_is_still_ours() {
    let f = Fixture::new("turn-restart");
    let Some(photo) = photo(&f) else { return };
    let original = fs::read(&photo).unwrap();
    let pictures = [photo.clone()];
    let path = f.root().parent().unwrap().join("undo.json");
    let read = |stack: &mut Stack| {
        let mut keeper = Keeper::new(path.clone(), &f.trash, &Wake::none());
        until("the lists to be read", || {
            keeper.pump(stack);
            !keeper.is_loading()
        });
        keeper
    };
    let mut stack = Stack::default();
    f.done(turn(&pictures, Turn::Right, Made::new()), &mut stack);
    read(&mut stack).finish(&mut stack);
    let mut stack = Stack::default();
    read(&mut stack);
    let again = stack.just_replaced(&pictures);
    f.done(turn(&pictures, Turn::Right, again), &mut stack);
    assert_eq!(f.trash.list().len(), 1, "only the original");
    f.undo(&mut stack);
    assert!(fs::read(&photo).unwrap() == original);
}

/// Two pictures turned together, and what they had in them before.
fn two_turned(f: &Fixture) -> Option<(Stack, [PathBuf; 2], Vec<u8>)> {
    let photo = photo(f)?;
    let (original, other) = (fs::read(&photo).unwrap(), f.path("other.jpg"));
    fs::copy(&photo, &other).unwrap();
    let pictures = [photo, other];
    let mut stack = Stack::default();
    f.done(turn(&pictures, Turn::Right, Made::new()), &mut stack);
    Some((stack, pictures, original))
}

#[test]
fn a_picture_turned_beside_one_that_somebody_changed_goes_back_to_the_first() {
    let f = Fixture::new("turn-two");
    let Some((mut stack, pictures, original)) = two_turned(&f) else {
        return;
    };
    std::thread::sleep(std::time::Duration::from_millis(20));
    let theirs = b"\xff\xd8 theirs".repeat(3);
    let shown = fs::read(&pictures[0]).unwrap();
    fs::write(&pictures[1], [&*shown, &*theirs].concat()).unwrap();
    let theirs = fs::read(&pictures[1]).unwrap();
    let again = stack.just_replaced(&pictures);
    f.done(turn(&pictures, Turn::Right, again), &mut stack);

    assert!(f.undo(&mut stack).is_ok());
    assert!(fs::read(&pictures[1]).unwrap() == theirs);
    let outcome = f.undo(&mut stack);
    assert!(fs::read(&pictures[0]).unwrap() == original);
    let left: Vec<&PathBuf> = outcome.problems.iter().map(|it| &it.path).collect();
    assert_eq!(left, [&pictures[1]], "somebody made that, and it stays");
    assert!(fs::read(&pictures[1]).unwrap() == theirs);
}

#[test]
fn a_picture_that_could_not_be_turned_once_is_still_known_the_next_time() {
    let f = Fixture::new("turn-fails");
    let Some((mut stack, pictures, original)) = two_turned(&f) else {
        return;
    };
    // What comes of it when the other one can't be turned this time.
    let again = stack.just_replaced(&pictures);
    f.done(turn(&pictures[..1], Turn::Right, again), &mut stack);
    let again = stack.just_replaced(&pictures);
    f.done(turn(&pictures, Turn::Right, again), &mut stack);
    assert_eq!(f.trash.list().len(), 2, "only the originals");
    let outcome = f.undo(&mut stack);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    for picture in &pictures {
        assert!(fs::read(picture).unwrap() == original);
    }
    assert!(stack.next_undo().is_none());
}
