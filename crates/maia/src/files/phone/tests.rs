use std::fs;

use maia_config::Command;

use super::*;
use crate::tests::Stage;

const ADDRESS: &str = "http://192.0.2.7:40123/k3y/";

#[test]
fn a_code_leads_the_phone_to_what_is_chosen() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    stage.select(&["a.txt", "b.txt"]);
    stage.run(Command::SendToPhone);
    assert!(stage.shows("2 items") && stage.shows("a.txt"));
    let status = Status {
        address: Some(Ok(ADDRESS.to_owned())),
        taken: vec![("192.0.2.9".parse().unwrap(), 1)],
        ..Status::default()
    };
    stage
        .app()
        .phone_says(status.clone(), Duration::from_secs(64));
    stage.rest();
    assert!(stage.shows("1:04 left"));
    assert!(stage.shows("192.0.2.9 has 1 of 2"));
    stage.click("phone/address");
    assert_eq!(stage.copied(), ADDRESS);
    let blocked = Status {
        blocked: Some("sudo ufw allow 40123/tcp".to_owned()),
        ..status
    };
    stage.app().phone_says(blocked, Duration::from_secs(60));
    stage.rest();
    stage.click("phone/firewall");
    assert_eq!(stage.copied(), "sudo ufw allow 40123/tcp");
    stage.click("phone/stop");
    assert!(stage.app().dialog.is_none());
}

#[test]
fn the_code_has_an_empty_margin_and_dark_corners() {
    let pixels = code(ADDRESS).unwrap();
    let side = pixels.size().0 as usize;
    let ink = |x: usize, y: usize| pixels.rgba()[(y * side + x) * 4];
    assert!((0..side).all(|at| ink(at, 0) == 255 && ink(0, at) == 255));
    assert_eq!(ink(MARGIN, MARGIN), 16);
}

#[test]
fn folders_need_a_program_and_are_left_out_without_it() {
    let mut stage = Stage::new(&["a.txt", "folder/x"]);
    stage.select(&["folder"]);
    stage.run(Command::SendToPhone);
    assert!(stage.shows("Sending folders needs bsdtar"));
    stage.select(&["a.txt", "folder"]);
    stage.run(Command::SendToPhone);
    assert!(stage.shows("1 folder is left out"));
}

#[test]
fn the_place_is_left_out_of_photos_when_that_is_wanted() {
    let mut stage = Stage::new(&["photo.heic"]);
    stage.select(&["photo.heic"]);
    stage.run(Command::SendToPhone);
    assert!(!stage.shows("is not sent"));
    stage.click("phone/clean");
    assert!(stage.app().settings.share_without_place);
    assert!(stage.shows("1 photo is not sent"));
    let file = stage.path("photo.png");
    fs::write(&file, "no picture").unwrap();
    let tools = stage.app().engines.around.tools.clone();
    let scrubber = Scrubber(tools);
    assert!(scrubber.applies(&file) && !scrubber.applies(&stage.path("a.txt")));
    // What cannot be read as a picture is not sent as it is.
    assert!(scrubber.clean(&file).is_err());
}

#[test]
fn why_nothing_can_be_sent_stays_to_be_read() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.select(&["a.txt"]);
    stage.run(Command::SendToPhone);
    let mut hears = |address| {
        let phone = stage.app().dialog_as::<Phone>().unwrap();
        let status = Status {
            address: Some(address),
            over: true,
            ..Status::default()
        };
        phone.heard(status, Duration::from_secs(9))
    };
    assert!(matches!(hears(Err("no network".into())), News::Some));
    assert!(matches!(hears(Ok(ADDRESS.into())), News::Close));
}
