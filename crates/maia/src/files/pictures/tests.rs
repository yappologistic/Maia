use std::fs;

use maia_config::Command;

use crate::tests::Stage;

/// A picture of 40 by 20 pixels, red on the left and blue on the right.
fn picture() -> Vec<u8> {
    let row = (0..40).flat_map(|x| {
        if x < 20 {
            [255, 0, 0, 255]
        } else {
            [0, 0, 255, 255]
        }
    });
    let row: Vec<u8> = row.collect();
    let pixels = maia_media::Pixels::new(40, 20, row.repeat(20)).unwrap();
    maia_media::picture::encode_png(&pixels, &[]).unwrap()
}

/// A window with `photo.png` chosen, or nothing when this computer cannot change pictures.
fn stage() -> Option<Stage> {
    let mut stage = Stage::new(&["note.txt"]);
    if !stage.lend_magick() {
        return None;
    }
    fs::write(stage.path("photo.png"), picture()).unwrap();
    stage.run(Command::Refresh);
    stage.select(&["photo.png"]);
    Some(stage)
}

fn size(stage: &Stage, name: &str) -> [u32; 2] {
    let picture = maia_media::picture::load(&stage.path(name), 1000);
    picture.unwrap_or_else(|| panic!("no {name}")).size
}

#[test]
fn only_pictures_can_be_changed_and_only_with_the_program_for_it() {
    let mut stage = Stage::new(&["note.txt", "photo.png"]);
    for command in [
        Command::RotateLeft,
        Command::RotateRight,
        Command::ResizeHalf,
        Command::ResizeQuarter,
        Command::ResizeFit,
        Command::ResizeCustom,
        Command::CropPicture,
    ] {
        stage.app().notices = crate::notice::Notices::default();
        stage.select(&["note.txt"]);
        stage.run(command);
        assert!(stage.shows("Choose pictures first"), "{command:?}");
        stage.app().notices = crate::notice::Notices::default();
        stage.select(&["photo.png"]);
        stage.run(command);
        assert!(stage.shows("ImageMagick"), "{command:?}");
    }
}

#[test]
fn turning_twice_is_undone_at_once() {
    let Some(mut stage) = stage() else { return };
    stage.run(Command::RotateRight);
    assert_eq!(size(&stage, "photo.png"), [20, 40]);
    stage.run(Command::RotateLeft);
    stage.run(Command::RotateLeft);
    assert_eq!(size(&stage, "photo.png"), [20, 40]);
    stage.run(Command::Undo);
    assert_eq!(fs::read(stage.path("photo.png")).unwrap(), picture());
}

/// Windows takes two steps to put the new one in its place, and a list read between them has none.
#[test]
fn a_picture_that_was_turned_stays_chosen() {
    let Some(mut stage) = stage() else { return };
    stage.run(Command::RotateRight);
    let (photo, aside) = (stage.path("photo.png"), stage.path(".aside"));
    for (from, to) in [(&photo, &aside), (&aside, &photo)] {
        fs::rename(from, to).unwrap();
        stage.run(Command::Refresh);
    }
    assert_eq!(stage.chosen(), ["photo.png"]);
}

#[test]
fn copies_are_made_in_other_sizes() {
    let Some(mut stage) = stage() else { return };
    stage.run(Command::ResizeHalf);
    stage.select(&["photo.png"]);
    stage.run(Command::ResizeQuarter);
    let mut made: Vec<[u32; 2]> = stage
        .names()
        .iter()
        .filter(|name| name.starts_with("photo") && *name != "photo.png")
        .map(|name| size(&stage, name))
        .collect();
    made.sort_unstable();
    assert_eq!(made, [[10, 5], [20, 10]]);
    assert_eq!(size(&stage, "photo.png"), [40, 20]);
    stage.select(&["photo.png"]);
    stage.run(Command::ResizeFit);
    assert!(
        stage.shows("already within 1920 px"),
        "{:?}",
        stage.app().notices.all()
    );
}

#[test]
fn a_size_is_typed_and_begins_with_the_one_there_is() {
    let Some(mut stage) = stage() else { return };
    stage.run(Command::ResizeCustom);
    assert!(stage.shows("40 × 20"));
    stage.write("huge");
    stage.press("enter");
    assert!(stage.shows("Type a size such as"));
    stage.press("ctrl a");
    stage.write("80");
    stage.press("enter");
    let names = stage.names();
    let copy = names
        .iter()
        .find(|name| name.contains("80"))
        .expect("a copy");
    assert_eq!(size(&stage, copy), [80, 40]);
}

#[test]
fn a_part_is_cut_out_with_the_pointer() {
    let Some(mut stage) = stage() else { return };
    stage.run(Command::CropPicture);
    assert!(stage.shows("Drag over the part to keep"));
    // The right half.
    let elements = stage.window.elements();
    let picture = elements
        .iter()
        .find(|el| el.key.as_deref() == Some("crop/picture"));
    let [x, y, wide, high] = picture.unwrap().rect;
    stage.carry((x + wide / 2.0, y + 1.0), (x + wide - 1.0, y + high - 1.0));
    stage.click("crop/yes");
    let names = stage.names();
    let copy = names
        .iter()
        .find(|name| name.contains("crop"))
        .expect("a copy");
    let cut = maia_media::picture::load(&stage.path(copy), 100).unwrap();
    assert!((19..=20).contains(&cut.size[0]), "{:?}", cut.size);
    assert_eq!(&cut.pixels.at(10, 10)[..3], [0, 0, 255]);
    assert_eq!(size(&stage, "photo.png"), [40, 20]);
}

#[test]
fn a_part_is_cut_out_with_the_keyboard() {
    let Some(mut stage) = stage() else { return };
    stage.run(Command::CropPicture);
    // Return does nothing before there is a part.
    stage.press("enter");
    stage.press("right");
    assert!(stage.shows("32 × 16 pixels"));
    for _ in 0..10 {
        stage.press("shift left");
    }
    assert!(stage.shows("28 × 16 pixels"));
    stage.press("enter");
    let names = stage.names();
    let copy = names
        .iter()
        .find(|name| name.contains("crop"))
        .expect("a copy");
    assert_eq!(size(&stage, copy), [28, 16]);
}
