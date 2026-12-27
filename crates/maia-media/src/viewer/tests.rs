use std::sync::Arc;

use maia_base::tool::Tools;

use super::*;
use crate::picture::encode_png;
use crate::testing::{Folder, plain, sample, wait};
use crate::thumbnail::{Maker, Sources, USUAL_BUDGET};

const PLACE: Place = Place {
    size: [1000.0, 500.0],
    pixel_ratio: 1.0,
};

fn shots(count: usize) -> Vec<Shot> {
    let shot = |number| Shot {
        path: Path::new(&format!("/p/{number}.png")).into(),
        modified: None,
    };
    (0..count).map(shot).collect()
}

fn viewer(count: usize, at: usize, now: Instant) -> Viewer {
    Viewer::new(shots(count), at, now, 1 << 20, Wake::none()).unwrap()
}

fn thumbnails(folder: &Folder) -> Thumbnails {
    let maker = Maker::new(Sources {
        tools: Tools::stand_ins(&folder.join("bin")),
        shared: folder.join("shared"),
        scratch: folder.join("scratch"),
        data: vec![],
        type_of: Arc::new(|_| "x/y".to_owned()),
    });
    Thumbnails::new(Arc::new(maker), Wake::none(), USUAL_BUDGET)
}

fn names(wanted: &[Wanted]) -> String {
    let name = |wanted: &Wanted| {
        let stem = wanted
            .path
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        format!("{stem}:{}", wanted.side)
    };
    wanted.iter().map(name).collect::<Vec<_>>().join(" ")
}

#[test]
fn the_name_goes_once_the_pointer_rests() {
    let now = Instant::now();
    let mut viewer = viewer(1, 0, now);
    let at = |milliseconds| now + Duration::from_millis(milliseconds);
    assert!(viewer.is_stirred(at(1000)) && !viewer.is_stirred(at(2000)));
    assert_eq!(viewer.next_in(at(500)), Some(Duration::from_millis(1500)));
    assert_eq!(viewer.next_in(at(5000)), None, "nothing moves any more");
    viewer.stir(at(5000));
    assert!(viewer.is_stirred(at(5000)));
}

#[test]
fn going_on_stops_at_the_ends_and_fits_the_window() {
    let now = Instant::now();
    let mut viewer = viewer(3, 9, now);
    assert_eq!(viewer.at(), 2);
    viewer.camera.zoom = 3.0;
    viewer.step(1, now);
    assert_eq!(
        (viewer.at(), viewer.camera.zoom),
        (2, 3.0),
        "there is no next"
    );
    viewer.step(-1, now);
    assert_eq!((viewer.at(), viewer.camera), (1, Camera::default()));
    viewer.step(-5, now);
    assert_eq!(viewer.at(), 0);
    assert!(Viewer::new(vec![], 0, now, 0, Wake::none()).is_none());
}

#[test]
fn one_that_is_alone_can_know_its_neighbours() {
    let mut viewer = viewer(1, 0, Instant::now());
    let [before, after] = [shots(3).remove(1), shots(3).remove(2)];
    viewer.read_ahead(Some(before), Some(after));
    assert_eq!(names(&viewer.wanted(512, 512)), "0:512 2:512 1:512");
    assert_eq!(viewer.current(), shots(1).first());
}

#[test]
fn a_key_brings_the_next_one_without_a_fade() {
    let now = Instant::now();
    let mut viewer = viewer(3, 0, now);
    viewer.step(1, now);
    assert_eq!(viewer.next_in(now), Some(NAMED), "only the name waits");
}

#[test]
fn what_is_seen_is_read_first_and_the_neighbours_after() {
    let now = Instant::now();
    let mut viewer = viewer(5, 1, now);
    assert_eq!(names(&viewer.wanted(1024, 2048)), "1:2048 2:1024 0:1024");
    viewer.toggle_pin();
    viewer.go_to(3, now);
    assert_eq!(
        names(&viewer.wanted(1024, 1024)),
        "3:1024 1:1024 4:1024 2:1024"
    );
}

#[test]
fn slides_change_by_themselves_and_begin_again() {
    let folder = Folder::new();
    let thumbnails = thumbnails(&folder);
    let now = Instant::now();
    let mut viewer = viewer(2, 0, now);
    viewer.toggle_slides(now);
    viewer.scene(&PLACE, now + SLIDE / 2, false, &thumbnails, 1);
    assert_eq!(viewer.at(), 0);
    viewer.scene(&PLACE, now + SLIDE, false, &thumbnails, 1);
    assert_eq!(viewer.at(), 1);
    let later = now + SLIDE + Duration::from_secs(3);
    assert_eq!(viewer.next_in(later), Some(Duration::from_secs(1)));
    // One that is the last of all is followed by itself: the time begins anew all the same.
    let mut alone = self::viewer(1, 0, now);
    alone.toggle_slides(now);
    alone.scene(&PLACE, now + SLIDE, false, &thumbnails, 2);
    assert_eq!(alone.next_in(now + SLIDE), Some(SLIDE));
    viewer.scene(&PLACE, now + SLIDE * 2, false, &thumbnails, 1);
    assert_eq!(viewer.at(), 0);
    viewer.toggle_slides(later);
    assert_eq!(viewer.next_in(now + SLIDE * 2), None);
}

#[test]
fn zooming_shows_pixels_and_goes_back() {
    let mut viewer = viewer(1, 0, Instant::now());
    let of = Original {
        size: [4000, 1000],
        is_drawing: false,
    };
    viewer.toggle_zoom(&PLACE, of);
    assert_eq!(viewer.camera.zoom, 4.0, "one pixel for one");
    viewer.toggle_zoom(&PLACE, of);
    assert_eq!(viewer.camera.zoom, 1.0);
    viewer.zoom(1e9, [0.0; 2], &PLACE, of);
    assert_eq!(
        viewer.camera.zoom, 64.0,
        "sixteen pixels for one and no more"
    );
    viewer.zoom(1e-9, [0.0; 2], &PLACE, of);
    assert_eq!(viewer.camera.zoom, 0.1);
}

#[test]
fn two_pictures_are_compared_next_to_or_over_each_other() {
    let now = Instant::now();
    let mut viewer = viewer(3, 0, now);
    viewer.toggle_pin();
    viewer.step(1, now);
    assert_eq!(viewer.compare(), Some(&Compare::Beside(shots(1).remove(0))));
    viewer.toggle_wipe();
    viewer.move_line(7.0);
    assert_eq!(
        viewer.compare(),
        Some(&Compare::Over(shots(1).remove(0), 1.0))
    );
    viewer.toggle_wipe();
    assert!(matches!(viewer.compare(), Some(Compare::Beside(_))));
    // The pinned one goes to the trash.
    viewer.go_to(0, now);
    viewer.remove();
    assert_eq!(viewer.compare(), None);
}

#[test]
fn a_removed_picture_comes_back_where_it_was() {
    let now = Instant::now();
    let mut viewer = viewer(3, 1, now);
    let first = viewer.remove().unwrap();
    assert_eq!(
        (viewer.at(), &*viewer.current().unwrap().path),
        (1, Path::new("/p/2.png"))
    );
    let second = viewer.remove().unwrap();
    assert_eq!(viewer.at(), 0);
    let third = viewer.remove().unwrap();
    assert!(viewer.current().is_none() && viewer.remove().is_none());
    for shot in [third, second, first] {
        assert!(viewer.restore(&shot.path, now));
        assert_eq!(viewer.current(), Some(&shot));
        assert!(!viewer.restore(&shot.path, now), "only once");
    }
    assert_eq!(viewer.pictures(), shots(3));
}

#[test]
fn pictures_are_read_and_those_that_move_play() {
    let folder = Folder::new();
    let png = encode_png(&plain(40, 20, [255, 0, 0, 255]), &[]).unwrap();
    let files = [
        folder.file("a.png", png),
        folder.file("b.gif", sample("moving.gif")),
        folder.file("c.png", "no picture"),
    ];
    let pictures: Vec<Shot> = files
        .iter()
        .map(|path| Shot {
            path: path.as_path().into(),
            modified: std::fs::metadata(path).unwrap().modified().ok(),
        })
        .collect();
    let thumbnails = thumbnails(&folder);
    let now = Instant::now();
    let mut viewer = Viewer::new(pictures, 0, now, 1 << 20, Wake::none()).unwrap();
    let first = viewer.scene(&PLACE, now, true, &thumbnails, 1);
    // A small one can be read by now. What is not read yet has not failed.
    assert!(!matches!(first.current, Sight::Failed));
    let seen = wait(
        || match viewer.scene(&PLACE, now, true, &thumbnails, 1).current {
            Sight::Ready(seen) => Some(seen),
            _ => None,
        },
    );
    assert_eq!((seen.of.size, seen.colours.is_some()), ([40, 20], true));
    // Dragged away it is held: there is nothing more to see of it.
    viewer.camera.drag([500.0, 0.0]);
    viewer.scene(&PLACE, now, true, &thumbnails, 1);
    assert_eq!(viewer.camera.offset, [0.0; 2]);
    viewer.toggle_slides(now);
    let gone = now + SLIDE;
    viewer.scene(&PLACE, gone, true, &thumbnails, 1);
    let scene = viewer.scene(&PLACE, gone + FADE / 2, true, &thumbnails, 1);
    let (last, left) = scene.fading.unwrap();
    assert!(last.id == seen.id && (left - 0.5).abs() < 1e-3);
    viewer.toggle_slides(gone);
    let mut later = gone + FADE;
    assert!(
        viewer
            .scene(&PLACE, later, true, &thumbnails, 1)
            .fading
            .is_none()
    );
    let mut ids = std::collections::HashSet::new();
    wait(|| {
        later += Duration::from_millis(50);
        if let Sight::Ready(seen) = viewer.scene(&PLACE, later, true, &thumbnails, 1).current {
            ids.insert(seen.id);
        }
        (ids.len() >= 3).then_some(())
    });
    viewer.step(1, now);
    wait(|| {
        let scene = viewer.scene(&PLACE, later, true, &thumbnails, 1);
        matches!(scene.current, Sight::Failed).then_some(())
    });
}
