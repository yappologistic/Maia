use std::time::{Duration, Instant};

use maia_config::Command;

use super::*;
use crate::tests::Stage;

#[test]
fn the_end_of_the_walk_is_said_though_it_brings_no_name() {
    let mut stage = Stage::new(&["lamp.txt"]);
    stage.run(Command::SearchEverywhere);
    stage
        .app()
        .in_dialog(|finder: &mut Finder<Everywhere>, app| {
            let it = &mut finder.kind;
            let start = Instant::now();
            while it.names.walking() {
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::yield_now();
            }
            // All names were taken in, and then the walk came to its end.
            it.take(app);
            it.walking = true;
            assert!(it.take(app) && !it.walking);
            assert!(!it.take(app), "said once");
            News::Some
        });
}

#[test]
fn a_question_is_asked_again_when_much_more_is_read() {
    for (then, now, is_ready, again) in [
        (0, 0, true, false),
        (40, 40, true, false),
        (40, 41, false, false),
        (40, 80, false, true),
        (40, 41, true, true),
        // Files can go as well.
        (40, 12, true, true),
    ] {
        assert_eq!(is_outdated(then, now, is_ready), again, "{then} {now}");
    }
}
