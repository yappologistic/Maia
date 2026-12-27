use super::*;

/// A screen that begins at `x` and has this much room above the taskbar.
fn screen(x: f64, room: (f64, f64), scale: f64) -> Screen {
    let side = |from, long| Side { from, long };
    Screen {
        wide: side(x, room.0),
        high: side(0.0, room.1),
        scale,
        first: x == 0.0,
    }
}

/// A window that was `size` large at `position`, in points.
fn was(size: [f32; 2], position: [f32; 2], scale: f32) -> Placed {
    Placed {
        size: Some(size),
        position: Some(position),
        scale: Some(scale),
        maximized: false,
    }
}

/// Where it opens on `screens`, and how large, in pixels.
fn opens(placed: Placed, screens: &[Screen]) -> ((i32, i32), (u32, u32)) {
    let at = placed.opening(screens).unwrap();
    (at.position, at.content_size)
}

#[test]
fn the_first_window_is_in_the_middle_of_the_screen() {
    let large = screen(0.0, (1920.0, 1040.0), 1.0);
    assert_eq!(
        opens(Placed::default(), &[large]),
        ((370, 140), (1180, 760))
    );
    let beside = screen(-2560.0, (2560.0, 1440.0), 1.0);
    assert_eq!(
        opens(Placed::default(), &[beside, large]),
        ((370, 140), (1180, 760)),
        "it is not on the one that windows open on"
    );
    let none_is_first = screen(1920.0, (1920.0, 1040.0), 1.0);
    assert_eq!(opens(Placed::default(), &[none_is_first]).0, (2290, 140));
}

#[test]
fn the_first_window_fits_into_the_free_part_of_a_small_screen() {
    // An old screen, and a laptop of 1920 by 1080 at 150 %, both with a taskbar.
    let old = screen(0.0, (1024.0, 720.0), 1.0);
    assert_eq!(opens(Placed::default(), &[old]), ((24, 24), (976, 672)));
    let laptop = screen(0.0, (1920.0, 1008.0), 1.5);
    assert_eq!(
        opens(Placed::default(), &[laptop]),
        ((75, 36), (1770, 936)),
        "wide enough, but not high enough"
    );
}

#[test]
fn a_window_opens_where_it_was() {
    let screens = [
        screen(0.0, (2880.0, 1800.0), 2.0),
        screen(-1920.0, (1920.0, 1080.0), 1.0),
    ];
    let mut placed = was([900.0, 100.0], [40.0, 20.0], 2.0);
    placed.maximized = true;
    assert!(placed.opening(&screens).unwrap().maximized);
    assert_eq!(
        opens(placed, &screens),
        ((80, 40), (1800, 640)),
        "it is smaller than one can be"
    );
    let beside = was([900.0, 700.0], [-1000.0, 50.0], 1.0);
    assert_eq!(opens(beside, &screens), ((-1000, 50), (900, 700)));
    assert!((beside.opening(&screens).unwrap().scale - 1.0).abs() < 1e-9);
}

#[test]
fn a_window_that_filled_half_a_screen_does_so_again() {
    // Windows counts the border that it does not draw.
    let half = was([974.0, 1047.0], [-7.0, 0.0], 1.0);
    let screens = [screen(0.0, (1920.0, 1040.0), 1.0)];
    assert_eq!(opens(half, &screens), ((-7, 0), (974, 1047)));
}

#[test]
fn a_window_that_hung_over_the_edge_is_moved_in() {
    let screens = [screen(0.0, (1920.0, 1040.0), 1.0)];
    let right = was([900.0, 700.0], [1500.0, 600.0], 1.0);
    assert_eq!(opens(right, &screens), ((1020, 340), (900, 700)));
    let above = was([900.0, 700.0], [100.0, -200.0], 1.0);
    assert_eq!(opens(above, &screens), ((100, 0), (900, 700)));
}

#[test]
fn a_window_whose_screen_is_gone_comes_to_the_one_there_is() {
    let beside = was([1600.0, 1200.0], [-2000.0, 100.0], 1.0);
    let screens = [screen(0.0, (1920.0, 1040.0), 1.5)];
    let (at, size) = opens(beside, &screens);
    assert_eq!(size, (1848, 968), "it is as large as it can be");
    assert_eq!(at, (36, 36));
}

#[test]
fn a_window_stays_as_large_as_it_was_at_another_scale() {
    // The same screen, first at 100 % and now at 150 %.
    let screens = [screen(0.0, (1920.0, 1008.0), 1.5)];
    let small = was([800.0, 500.0], [300.0, 100.0], 1.0);
    assert_eq!(opens(small, &screens), ((300, 100), (1200, 750)));
    let large = was([1000.0, 900.0], [300.0, 100.0], 1.0);
    assert_eq!(opens(large, &screens), ((300, 36), (1500, 936)));
}

#[test]
fn numbers_that_make_no_sense_are_left_alone() {
    let screens = [screen(0.0, (1920.0, 1040.0), 1.0)];
    for (size, x) in [(f32::NAN, 0.0), (1e9, 0.0), (0.0, 0.0)] {
        let placed = was([size, 700.0], [x, 0.0], 1.0);
        assert_eq!(opens(placed, &screens), ((370, 140), (1180, 760)));
    }
    let nowhere = was([900.0, 700.0], [f32::INFINITY, 0.0], f32::NAN);
    assert_eq!(opens(nowhere, &screens), ((510, 170), (900, 700)));
}

#[test]
fn a_desktop_that_places_windows_is_told_only_how_large_one_was() {
    assert_eq!(Placed::default().opening(&[]), None);
    let at = was([900.0, 700.0], [30.0, 40.0], 2.0).opening(&[]).unwrap();
    assert_eq!((at.content_size, at.scale), ((900, 700), 1.0));
}
