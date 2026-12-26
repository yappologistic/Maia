use maia_base::tool::Tools;

use super::*;
use crate::testing::{Folder, sample, wait};

/// Pictures on the first, third and tenth of May 2024 by when their files changed, and one that
/// says itself that it was taken on the first of June.
fn calendar(folder: &Folder) -> Calendar {
    let facts = Facts::new(
        &Tools::stand_ins(folder),
        folder.join("facts"),
        Wake::none(),
    );
    let shot = |name: &str, day| Shot {
        path: folder
            .file(
                name,
                sample(if day == 0 { "camera.jpg" } else { "grey.jpg" }),
            )
            .into(),
        modified: time::from_local(2024, 5, day, 12, 0, 0).map(time::from_seconds),
    };
    let shots = vec![
        shot("tenth.jpg", 10),
        shot("first.jpg", 1),
        shot("camera.jpg", 0),
        shot("third.jpg", 3),
        shot("another third.jpg", 3),
    ];
    let mut calendar = Calendar::new(shots, Arc::new(facts), Wake::none());
    wait(|| {
        calendar.poll();
        (!calendar.is_reading()).then_some(())
    });
    calendar
}

fn may(day: u32) -> Date {
    Date::new(2024, 5, day).unwrap()
}

#[test]
fn pictures_are_on_the_day_they_were_taken() {
    let folder = Folder::new();
    let mut calendar = calendar(&folder);
    assert_eq!(
        calendar.on(Date::new(2024, 6, 1).unwrap()),
        [2],
        "by what it says itself"
    );
    assert_eq!(calendar.on(may(3)), [3, 4]);
    assert_eq!(calendar.on(may(4)).len(), 0);
    assert_eq!(calendar.month(), Month::new(2024, 6), "the latest");
    assert_eq!(calendar.in_month(), 1);
    assert!(calendar.first().unwrap().path.ends_with("camera.jpg"));
    calendar.turn(-1);
    assert_eq!(
        (calendar.month(), calendar.in_month()),
        (Month::new(2024, 5), 4)
    );
}

#[test]
fn keys_pick_days_and_runs_of_days() {
    let folder = Folder::new();
    let mut calendar = calendar(&folder);
    calendar.pick(may(3), false);
    assert_eq!(calendar.picked(), [3, 4]);
    calendar.step(7, true);
    assert_eq!(
        (calendar.cursor(), calendar.picked()),
        (Some(may(10)), vec![3, 4, 0])
    );
    // The run goes the other way from where it began.
    calendar.pick(may(1), true);
    assert_eq!(calendar.picked(), [1, 3, 4]);
    assert!(calendar.is_picked(may(1)) && !calendar.is_picked(may(2)));
    calendar.step(-7, false);
    assert_eq!(calendar.cursor(), Some(may(1)), "not before the first");
    assert_eq!(calendar.picked(), [1]);
    assert!(calendar.first().unwrap().path.ends_with("first.jpg"));
}
