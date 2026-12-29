use std::sync::Arc;

use maia_base::Wake;
use maia_base::tool::Tools;

use super::palette::sort_number;
use super::*;
use crate::picture::encode_png;
use crate::pixels::Pixels;
use crate::testing::{Folder, plain, wait};
use crate::thumbnail::{Maker, Sources};

fn picture(width: u32, height: u32, colour: impl Fn(u32, u32) -> Rgb) -> Pixels {
    let rgba: Vec<u8> = (0..width * height)
        .flat_map(|index| {
            let [red, green, blue] = colour(index % width, index / width);
            [red, green, blue, 255]
        })
        .collect();
    Pixels::new(width, height, rgba).unwrap()
}

#[test]
fn a_picture_has_the_colours_it_is_made_of() {
    let (red, blue) = ([210, 40, 40], [30, 70, 200]);
    let two = picture(80, 60, |x, _| if x < 60 { red } else { blue });
    let colours = Colours::of(&two);
    let [first, second] = colours.palette.as_slice() else {
        panic!("{:?}", colours.palette);
    };
    assert_eq!(hex(first.0), "#D22828");
    assert!((first.1 - 0.75).abs() < 0.05 && (second.1 - 0.25).abs() < 0.05);
    let glow = colours.glow.map(|colour| colour.unwrap());
    assert!(
        glow[0][0] > glow[0][2] && glow[3][2] > glow[3][0],
        "{glow:?}"
    );
    let clear = Colours::of(&plain(4, 4, [0; 4]));
    assert_eq!(clear, Colours::default());
}

#[test]
fn a_flower_on_grey_has_the_tone_of_the_flower() {
    let flower = picture(48, 48, |x, y| {
        let inside = (16..32).contains(&x) && (16..32).contains(&y);
        if inside {
            [200, 30, 40]
        } else {
            [120, 120, 120]
        }
    });
    let [red, green, blue] = tone(&flower).unwrap();
    assert!(red > 2 * green && red > 2 * blue, "{red} {green} {blue}");
}

#[test]
fn a_dark_window_glows_more_than_a_light_one() {
    assert!(glow_strength([20, 20, 24]) > glow_strength([250, 250, 250]));
}

#[test]
fn a_gradient_is_shared_evenly() {
    let shares = palette(&picture(40, 40, |x, _| [(x * 6) as u8, 0, 0]));
    let shares: Vec<f32> = shares.into_iter().map(|(_, share)| share).collect();
    assert_eq!(shares.len(), 5);
    assert!(
        shares.iter().all(|share| (0.16..0.24).contains(share)),
        "{shares:?}"
    );
}

#[test]
fn pictures_sort_from_red_to_violet_and_then_grey() {
    let number = |colour: Rgb| sort_number(&palette(&picture(16, 16, |_, _| colour)));
    let order = [
        [220, 30, 40],
        [230, 140, 30],
        [220, 210, 40],
        [40, 180, 60],
        [40, 170, 200],
        [40, 60, 210],
        [140, 50, 200],
        [235, 235, 235],
        [120, 120, 120],
        [15, 15, 15],
    ];
    assert!(order.map(number).is_sorted_by(|a, b| a < b));
    // A deep red just short of the full turn belongs to the reds, not behind violet.
    assert!(number([210, 30, 60]) < number([230, 140, 30]));
    // A speck of colour does not make a grey picture red.
    let speck = picture(40, 40, |x, y| {
        if x < 2 && y < 2 {
            [230, 30, 30]
        } else {
            [128; 3]
        }
    });
    assert!(sort_number(&palette(&speck)) >= 1 << 32);
}

#[test]
fn hues_are_degrees() {
    for (colour, degrees) in [
        ([255, 0, 0], 0.0),
        ([255, 255, 0], 60.0),
        ([0, 255, 0], 120.0),
        ([0, 0, 255], 240.0),
        ([255, 0, 255], 300.0),
    ] {
        assert_eq!(hue(colour), (degrees, 1.0, 0.5), "{colour:?}");
    }
}

#[test]
fn a_folder_sorts_by_colour_and_remembers() {
    let folder = Folder::new();
    let data = |name: &str| folder.join(name);
    let tools = Tools::stand_ins(&data("bin"));
    let maker = Arc::new(Maker::new(Sources {
        tools: tools.clone(),
        shared: data("shared"),
        scratch: data("scratch"),
        data: vec![],
        type_of: Arc::new(|_| String::new()),
    }));
    let order = || ColourOrder::new(Arc::clone(&maker), &tools, data("kept"), Wake::none());
    let write = |name: &str, [red, green, blue]: Rgb| {
        folder.file(
            name,
            encode_png(&plain(24, 24, [red, green, blue, 255]), &[]).unwrap(),
        )
    };
    let mut paths = vec![
        write("blue.png", [40, 60, 210]),
        write("grey.png", [128, 128, 128]),
        write("red.png", [220, 30, 40]),
        write("green.png", [40, 180, 60]),
        folder.file("broken.png", "no picture"),
    ];
    let first = order();
    let settled = |order: &ColourOrder| {
        wait(|| {
            for path in &paths {
                order.number(path);
            }
            (order.generation() == 5).then_some(())
        });
    };
    settled(&first);
    assert_eq!(first.number(&paths[4]), None);
    assert_eq!(first.number(&data("notes.txt")), None);
    // Kept, they are known even when the pictures cannot be read any more.
    for path in &paths {
        let about = std::fs::metadata(path).unwrap();
        std::fs::write(path, vec![0; about.len() as usize]).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(about.modified().unwrap()).unwrap();
    }
    std::fs::remove_dir_all(data("shared")).ok();
    let second = order();
    settled(&second);
    paths.pop();
    for path in &paths {
        assert!(second.number(path).is_some() && second.number(path) == first.number(path));
    }
    paths.sort_by_key(|path| second.number(path));
    let names: Vec<_> = paths.iter().map(|path| path.file_stem().unwrap()).collect();
    assert_eq!(names, ["red", "green", "blue", "grey"]);
}

/// The test runs itself once more, as the Maia that is closed while a photo is read.
#[cfg(unix)]
#[test]
fn a_photo_that_was_being_read_as_maia_ended_is_read_the_next_time() {
    use std::path::Path;

    use maia_base::tool::Tool;

    use crate::testing::shell;

    const FOLDER: &str = "MAIA_TEST_CLOSED_IN";
    let number = |folder: &Path| {
        let data = |name: &str| folder.join(name);
        let tools = Tools::stand_ins(&data("bin"));
        let maker = Arc::new(Maker::new(Sources {
            tools: tools.clone(),
            shared: data("shared"),
            scratch: data("scratch"),
            data: vec![],
            type_of: Arc::new(|_| String::new()),
        }));
        let order = ColourOrder::new(maker, &tools, data("kept"), Wake::none());
        order.number(&data("a.heic"));
        if data("closes").exists() {
            wait(|| data("begun").exists().then_some(()));
            maia_base::tool::leave();
        }
        wait(|| (order.generation() > 0).then_some(()));
        order.number(&data("a.heic"))
    };
    if let Some(folder) = std::env::var_os(FOLDER) {
        assert_eq!(number(Path::new(&folder)), None);
        std::process::exit(0);
    }
    let folder = Folder::new();
    let red = encode_png(&plain(24, 24, [220, 30, 40, 255]), &[]).unwrap();
    let red = folder.file("red.png", red);
    folder.file("a.heic", "photo");
    let closes = folder.file("closes", "");
    let script = format!(
        "[ -e {} ] && {{ touch {}; exec sleep 20; }}; cp {} \"$2\"",
        shell(&closes),
        shell(&folder.join("begun")),
        shell(&red)
    );
    folder.program("heif-dec", &script);
    let ended = Tool::program(&std::env::current_exe().unwrap())
        .unwrap()
        .args([
            "--exact",
            "colours::tests::a_photo_that_was_being_read_as_maia_ended_is_read_the_next_time",
        ])
        .env(FOLDER, folder.join(""))
        .run()
        .unwrap();
    assert!(ended.ok() && folder.join("begun").exists(), "{ended:?}");
    std::fs::remove_file(closes).unwrap();
    assert!(number(&folder.join("")).is_some());
}
