//! What must hold in the style of macOS for every accent, light and dark, and with more contrast.

use maia_theme::{OF_MAC, contrast, seen};
use rune::Color;

use super::*;
use crate::shape::Style;

/// The looks there are with the accents that macOS has, greys, and 120 that were made up.
fn looks() -> Vec<(String, Look)> {
    let known = [
        0x00_7aff, 0x95_3d96, 0xf7_4f9e, 0xff_383c, 0xf7_821b, 0xff_cc00, 0x62_ba46, 0x98_9898, 0,
        0xff_ffff, 0x76_7676,
    ];
    let mut state = 0x9e37_79b9_u32;
    let made_up = std::iter::repeat_with(move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state & 0xff_ffff
    });
    let mut all = Vec::new();
    for accent in known.into_iter().chain(made_up.take(120)) {
        let [_, parts @ ..] = accent.to_be_bytes();
        let parts = parts.map(|part| f32::from(part) / 255.0);
        for id in [OF_MAC.0, OF_MAC.1] {
            let theme = maia_theme::by_id(id).with_accent(Some(parts));
            for (theme, how) in [(theme.stronger(), "strong"), (theme, "usual")] {
                let look = Look {
                    style: Style::Mac,
                    ..Look::new(theme.colors())
                };
                all.push((format!("{id} {how} {accent:06x}"), look));
            }
        }
    }
    all
}

/// Fails where `ink` on `ground` over `below` is under `least`.
fn read(who: &str, what: &str, ink: Color, ground: Color, below: Color, least: f32) {
    let ground = seen(ground, below);
    let is = contrast(seen(ink, ground), ground);
    assert!(is >= least, "{who}: {what} {is:.2}");
}

#[test]
fn what_stands_on_a_control_can_be_read_in_every_state() {
    for (who, look) in looks() {
        let c = &look.colors;
        for below in [c.sheet, c.raised] {
            let (words, chosen) = (look.colors.on_tint, look.mac_chosen());
            read(
                &who,
                "the choice that is made",
                words,
                chosen,
                look.colors.sheet,
                4.5,
            );
            for (what, ground) in [
                ("a button", look.mac_control()),
                ("the main button", look.mac_main()),
                ("a button that destroys", look.mac_harm()),
            ] {
                read(&who, what, ground.ink, ground.rest, below, 4.5);
                let least = if c.strong { 4.0 } else { 4.5 };
                read(&who, "pressed", ground.ink, ground.pressed, below, least);
            }
            let card = look.answer_ground();
            read(&who, "a card", c.ink, card, below, 4.5);
            read(
                &who,
                "said on a card",
                look.quiet_on(card),
                card,
                below,
                4.5,
            );
            read(
                &who,
                "the name of a window",
                look.title_ink(),
                below,
                below,
                4.5,
            );
        }
    }
}

#[test]
fn a_badge_can_be_read_where_it_stands_also_in_a_row_that_is_chosen() {
    for (who, look) in looks() {
        for (is_at, has_keys) in [(false, false), (true, false), (true, true)] {
            let row = look.in_mac_row(is_at, has_keys);
            let found = look.in_found_row(is_at).colors;
            let inks = found.inks(is_at);
            for ink in [inks.name, inks.found, inks.more] {
                let ground = if is_at { found.selected } else { found.raised };
                read(&who, "what is found", ink, ground, look.colors.raised, 4.5);
            }
            let c = &row.colors;
            for own in [c.quiet, c.accent_text, c.danger, c.warn, c.good, c.faint] {
                for share in [0.13, 0.16, 0.28] {
                    let (ground, ink) = row.own_tint(own, share);
                    let what = format!("a badge {is_at} {has_keys} {share}");
                    read(&who, &what, ink, ground, c.sheet, 4.5);
                }
            }
            read(&who, "quiet in a row", c.quiet, c.sheet, c.sheet, 4.5);
        }
    }
}

#[test]
fn corners_have_one_middle_with_what_they_are_in() {
    let look = Look {
        style: Style::Mac,
        ..Look::new(maia_theme::by_id(OF_MAC.0).colors())
    };
    for outer in 0..40_u8 {
        let outer = f32::from(outer);
        let mut before = f32::INFINITY;
        for apart in 0..40_u8 {
            let apart = f32::from(apart);
            let inner = look.within(outer, apart);
            assert!((inner - (outer - apart).max(0.0)).abs() < f32::EPSILON);
            assert!(inner <= outer && inner <= before, "{outer} {apart}");
            before = inner;
        }
    }
    let square = Look {
        round: false,
        ..look
    };
    assert!(square.within(26.0, 8.0) == 0.0, "no corner is round then");
}

#[test]
fn every_control_is_as_high_as_it_was_measured_and_higher_than_its_text() {
    let look = Look {
        style: Style::Mac,
        ..Look::new(maia_theme::by_id(OF_MAC.0).colors())
    };
    assert_eq!([look.high(), BIG, LINE, SIDE], [24.0, 28.0, 24.0, 32.0]);
    for room in [0.5_f32, 0.8, 1.0, 1.4] {
        let look = Look {
            room,
            ..look.clone()
        };
        for high in [look.high(), look.row(), BIG, LINE, SIDE] {
            assert!(high >= 16.0, "{room} {high}");
        }
    }
}

#[test]
fn a_row_that_a_list_is_at_changes_only_in_this_style() {
    for id in [
        "Day",
        "Night",
        "HighContrastLight",
        maia_theme::OF_WINDOWS.0,
    ] {
        for style in [Style::Own, Style::Windows] {
            let look = Look {
                style,
                ..Look::new(maia_theme::by_id(id).colors())
            };
            let c = &look.colors;
            for (is_at, has_keys) in [(true, true), (true, false), (false, true)] {
                let same = look.in_mac_row(is_at, has_keys).colors;
                assert_eq!(same, look.colors, "{id}");
                let before = look.in_row(is_at && has_keys).colors;
                assert_eq!(look.at_row(is_at, has_keys).colors, before, "{id}");
            }
            assert_eq!(look.quiet_on(c.press), c.quiet, "{id}");
            assert_eq!(look.answer_ground(), c.field, "{id}");
            assert_eq!(look.title_ink(), c.ink, "{id}");
            let badge = (c.warn.alpha(0.13), c.on_own_tint(c.warn, 0.13));
            assert_eq!(look.own_tint(c.warn, 0.13), badge, "{id}");
        }
    }
}

/// Every look with glass as macOS has it, and as it is where less transparency is wanted.
fn with_glass() -> impl Iterator<Item = (String, Look)> {
    looks().into_iter().flat_map(|(who, look)| {
        [1.0, 0.0].map(|glass| {
            let look = look.clone();
            (format!("{who}, glass {glass}"), Look { glass, ..look })
        })
    })
}

#[test]
fn words_on_glass_can_be_read_whatever_is_behind_it() {
    for (who, plain) in with_glass() {
        let look = plain.on_glass();
        let c = &look.colors;
        let grounds = if look.has_glass() {
            plain.ends_of_glass()
        } else {
            [c.raised; 2]
        };
        for ground in grounds {
            for (what, ink) in [
                ("words", c.ink),
                ("quiet words", c.quiet),
                ("a link", c.accent_text),
                ("what is wrong", c.danger),
                ("a warning", c.warn),
                ("what is well", c.good),
            ] {
                let got = contrast(seen(ink, ground), ground);
                assert!(got >= 4.5, "{who}: {what} on glass {got:.2}");
            }
            for (what, on) in [
                ("a button", look.mac_control()),
                ("the main button", look.mac_main()),
                ("a red button", look.mac_harm()),
            ] {
                read(&who, what, on.ink, on.rest, ground, 4.5);
            }
        }
    }
}

#[test]
fn a_red_button_can_be_read_on_glass_whatever_is_behind_it() {
    for (who, look) in with_glass() {
        let harm = look.mac_harm();
        // Where no glass is drawn it lies on a solid ground, for which there is another test.
        for below in look
            .ends_of_glass()
            .into_iter()
            .filter(|_| look.has_glass())
        {
            let what = "a red button on glass";
            read(&who, what, harm.ink, harm.rest, below, 4.5);
            read(&who, "the same pressed", harm.ink, harm.pressed, below, 4.5);
        }
    }
}

#[test]
fn glass_knows_who_wants_less_transparency_or_more_contrast() {
    for (who, look) in with_glass() {
        let around = look.around();
        assert_eq!(around.reduce_transparency, look.glass <= 0.0, "{who}");
        assert_eq!(around.increase_contrast, look.colors.strong, "{who}");
        // It has the glass of macOS for that, in menus and dialogs as in the toolbar.
        assert_eq!(look.has_glass(), maia_glass::DRAWN, "{who}");
    }
}

#[test]
fn the_knob_of_a_slider_is_as_bright_as_that_of_macos() {
    for (who, look) in looks() {
        let [red, ..] = look.mac_pulled().premul_srgb(1.0);
        let usual = if look.colors.dark { 221.0 } else { 255.0 };
        assert!((red * 255.0 - usual).abs() < 1.0, "{who} {}", red * 255.0);
    }
}

#[test]
fn the_main_button_is_pressed_as_in_macos_in_a_light_window() {
    // Usually it is a little darker than that of macOS already at rest, for white to be read on it.
    for (strong, real) in [(false, [0.0, 102.0, 214.0]), (true, [0.0, 42.0, 144.0])] {
        let theme = maia_theme::by_id(OF_MAC.0).clone();
        let theme = if strong { theme.stronger() } else { theme };
        let look = Look {
            style: Style::Mac,
            ..Look::new(theme.colors())
        };
        let [red, green, blue, _] = look.mac_main().pressed.premul_srgb(1.0);
        for (part, real) in [red, green, blue].into_iter().zip(real) {
            assert!((part * 255.0 - real).abs() < 2.0, "{strong} {part} {real}");
        }
    }
}

#[test]
fn the_lines_of_more_contrast_are_as_far_from_the_ground_as_in_macos() {
    // The ground and the line around it, measured on macOS 26, and the same with the words where a
    // button is off. Those of the main one can hardly be read there: Maia's can.
    let light = [
        (0xd3d3d3, 0x2d2d2d),
        (0x0040dd, 0x000037),
        (0xa6a6a6, 0x000000),
    ];
    let dark = [
        (0x434343, 0xe9e9e9),
        (0x1774da, 0xbdffff),
        (0x5f5f5f, 0xffffff),
    ];
    for (id, rows, off) in [
        (
            OF_MAC.0,
            light,
            [
                (0xe8e8e8, 0x959595, Some(0x676767)),
                (0x92adf1, 0x6883c6, None),
            ],
        ),
        (
            OF_MAC.1,
            dark,
            [
                (0x2f2f2f, 0x828282, Some(0x979797)),
                (0x1a406d, 0x446a97, None),
            ],
        ),
    ] {
        let look = Look {
            style: Style::Mac,
            ..Look::new(maia_theme::by_id(id).stronger().colors())
        };
        let parts = |color: Color| color.premul_srgb(1.0).map(|part| part * 255.0);
        let is = |made, real| {
            for (made, real) in parts(made).into_iter().zip(parts(Color::srgb(real))) {
                assert!((made - real).abs() < 2.0, "{id} {made} {real}");
            }
        };
        for (ground, line) in rows {
            is(look.mac_outline(Color::srgb(ground), 1.0), line);
        }
        for (kind, (ground, line, words)) in
            [look.mac_control(), look.mac_main()].into_iter().zip(off)
        {
            let [ink, share] = kind.faded;
            is(look.mac_outline(Color::srgb(ground), share), line);
            if let Some(words) = words {
                let made = seen(kind.ink.alpha(ink), Color::srgb(ground));
                is(made, words);
            }
        }
    }
}

#[test]
fn a_tooltip_is_as_grey_as_that_of_macos() {
    // The ground, what is written on it and its inner edge, measured on macOS 26.
    for (id, [ground, ink, edge]) in [
        (OF_MAC.0, [0xdfdfdf, 0x434343, 0xe2e2e2]),
        (OF_MAC.1, [0x272727, 0xe9e9e9, 0x454545]),
    ] {
        let look = Look {
            style: Style::Mac,
            ..Look::new(maia_theme::by_id(id).colors())
        };
        let help = look.help_look().expect("macOS has its own");
        let drawn = [help.fill, help.ink, help.ring.expect("an edge").1];
        for (made, real) in drawn.into_iter().zip([ground, ink, edge]) {
            let parts = |color: Color| color.premul_srgb(1.0)[0] * 255.0;
            let (made, real) = (parts(made), parts(Color::srgb(real)));
            assert!((made - real).abs() <= 3.0, "{id} {made} {real}");
        }
    }
}

#[test]
fn what_is_on_has_the_blue_that_macos_draws() {
    // Boxes, switches and sliders, measured on macOS 26.
    for (id, [usual, more]) in [
        (OF_MAC.0, [0x0077f9, 0x003bca]),
        (OF_MAC.1, [0x067dff, 0x297edc]),
    ] {
        let theme = maia_theme::by_id(id);
        for (theme, real) in [(theme.clone(), usual), (theme.stronger(), more)] {
            let look = Look {
                style: Style::Mac,
                ..Look::new(theme.colors())
            };
            let parts = |color: Color| color.premul_srgb(1.0).map(|part| part * 255.0);
            for (made, real) in parts(look.mac_box())
                .into_iter()
                .zip(parts(Color::srgb(real)))
            {
                assert!((made - real).abs() <= 2.0, "{id} {made} {real}");
            }
        }
    }
}

#[test]
fn a_bar_of_progress_goes_along_the_way_of_macos() {
    // What is still to go, on the ground that it was measured on. More contrast changes nothing.
    for (id, below, real) in [
        (OF_MAC.0, 0xffffff, 0xf0f0f0),
        (OF_MAC.1, 0x1b1b1b, 0x2d2d2d),
    ] {
        let theme = maia_theme::by_id(id);
        for theme in [theme.clone(), theme.stronger()] {
            let look = Look {
                style: Style::Mac,
                ..Look::new(theme.colors())
            };
            let red = |color: Color| color.premul_srgb(1.0)[0] * 255.0;
            let made = red(seen(look.mac_way(), Color::srgb(below)));
            assert!((made - red(Color::srgb(real))).abs() <= 1.0, "{id} {made}");
        }
    }
}
