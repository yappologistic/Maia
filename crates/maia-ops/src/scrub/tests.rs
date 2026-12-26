use std::os::unix::fs::{MetadataExt, PermissionsExt};

use super::*;
use crate::fixture::Fixture;

const SECRETS: [&str; 6] = [
    "Canon",
    "Jane Doe",
    "123456789",
    "EOS R6",
    "Berlin",
    "52,30.2N",
];

/// Exif with a place, a camera and a date, a list of a smaller version after it.
fn exif(little: bool) -> Vec<u8> {
    let u16 = |number: u16| {
        if little {
            number.to_le_bytes()
        } else {
            number.to_be_bytes()
        }
    };
    let u32 = |number: u32| {
        if little {
            number.to_le_bytes()
        } else {
            number.to_be_bytes()
        }
    };
    let mut out = if little {
        b"II*\0".to_vec()
    } else {
        b"MM\0*".to_vec()
    };
    out.extend(u32(8));
    // Three lists, then what is too long for them.
    let lists: [&[(u16, &str)]; 4] = [
        &[
            (0x010f, "Canon Inc"),
            (0x0110, "EOS R6"),
            (0x0132, "2026:10:18 14:22:05"),
            (0x013b, "Jane Doe"),
        ],
        &[
            (0x9003, "2026:10:18 14:22:05"),
            (0xa431, "123456789"),
            (0x927c, "note by Jane Doe"),
        ],
        &[(0x0002, "52,30.2N by Canon"), (0x001d, "2026:10:18 xx")],
        &[(0x010f, "Canon again")],
    ];
    let size = |fields: usize| 2 + 12 * fields + 4;
    let counts = [6, 3, 2, 1];
    let mut at = 8;
    let starts = counts.map(|count| {
        let start = at;
        at += size(count);
        start
    });
    let mut long: Vec<u8> = Vec::new();
    for (list, fields) in lists.iter().enumerate() {
        out.extend(u16(counts[list] as u16));
        for (number, text) in *fields {
            out.extend(u16(*number));
            out.extend(u16(2));
            out.extend(u32(text.len() as u32));
            out.extend(u32((at + long.len()) as u32));
            long.extend(text.as_bytes());
        }
        if list == 0 {
            for (number, to) in [(0x8769, starts[1]), (0x8825, starts[2])] {
                out.extend(u16(number));
                out.extend(u16(4));
                out.extend(u32(1));
                out.extend(u32(to as u32));
            }
        }
        out.extend(u32(if list == 0 { starts[3] as u32 } else { 0 }));
    }
    out.extend(long);
    out
}

fn has(bytes: &[u8], text: &str) -> bool {
    memchr::memmem::find(bytes, text.as_bytes()).is_some()
}

fn assert_clean(bytes: &[u8], what: &str) {
    for secret in SECRETS {
        assert!(!has(bytes, secret), "{what}: {secret:?} is still there");
    }
}

fn segment(marker: u8, inside: &[&[u8]]) -> Vec<u8> {
    let inside = inside.concat();
    let length = (inside.len() as u16 + 2).to_be_bytes();
    [&[0xff, marker], &length[..], &inside].concat()
}

/// A JPEG with everything there is to hide, and a picture that has the bytes of markers.
fn jpeg(little: bool) -> Vec<u8> {
    let iptc = [
        b"Photoshop 3.0\x008BIM\x04\x04\0\0\0\0\0\x06Berlin",
        &b"8BIM\x03\xed\0\0\0\0\0\x02ok"[..],
    ];
    [
        b"\xff\xd8".to_vec(),
        segment(0xe1, &[b"Exif\0\0", &exif(little)]),
        segment(0xe1, &[XMP, b"<x:xmpmeta>Canon 52,30.2N</x:xmpmeta>"]),
        segment(0xed, &iptc),
        segment(0xeb, &[b"JP\0\x01\0\0\0\x01\0\0\0\x20jumb", b"c2pa Canon"]),
        segment(0xe1, &[b"Exif\0\0", &exif(!little)]),
        segment(0xda, &[b"\x01"]),
        b"pixels\xff\0\xff\xd0more\xff\xd9".to_vec(),
    ]
    .concat()
}

const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";

#[test]
fn all_that_a_jpeg_says_twice_is_gone() {
    for little in [true, false] {
        let one = jpeg(little);
        let mut bytes = one.clone();
        // A smaller version, and the video of a moving photo.
        bytes.extend(b"\0\0");
        bytes.extend(&one);
        let video = bytes.len();
        bytes.extend(b"\0\0\0\x18ftypmp42 Canon \xff\xd8\xff not a picture 52,30.2N");
        let length = bytes.len();
        assert!(SECRETS.iter().all(|secret| has(&one, secret)));
        assert!(formats::clean(&mut bytes));
        assert_clean(&bytes, "jpeg");
        assert_eq!(bytes.len(), length);
        assert_eq!(
            bytes
                .windows(9)
                .filter(|part| part == b"pixels\xff\0\xff")
                .count(),
            2
        );
        assert_eq!(
            bytes
                .windows(19)
                .filter(|part| part == b"2026:10:18 14:22:05")
                .count(),
            8
        );
        assert!(has(&bytes, "ok") && bytes[video..].iter().all(|&byte| byte == 0));
    }
}

#[test]
fn all_that_a_png_says_twice_is_gone() {
    let chunk = |kind: &[u8; 4], inside: &[u8]| {
        [
            &(inside.len() as u32).to_be_bytes(),
            &kind[..],
            inside,
            b"crc?",
        ]
        .concat()
    };
    let mut bytes = [
        b"\x89PNG\r\n\x1a\n".to_vec(),
        chunk(b"tEXt", b"exif:Make\0Canon"),
        chunk(b"tEXt", b"tiff:Model\0EOS R6"),
        chunk(b"tEXt", b"Title\0a day out"),
        chunk(b"iTXt", b"XML:com.adobe.xmp\0\0\0\0\0<x>52,30.2N</x>"),
        chunk(b"zTXt", b"Raw profile type exif\0\0Jane Doe"),
        chunk(b"IDAT", b"pixels"),
        // It may come after the picture too.
        chunk(b"eXIf", &exif(true)),
        chunk(b"IEND", b""),
        b"Canon hung on".to_vec(),
    ]
    .concat();
    assert!(formats::clean(&mut bytes));
    assert_clean(&bytes, "png");
    assert!(
        has(&bytes, "a day out") && has(&bytes, "pixels") && has(&bytes, "2026:10:18 14:22:05")
    );
    // Nobody reads one whose name is not there or whose checksum is wrong.
    assert!(has(&bytes, "tEXtComment\0"));
    assert_eq!(
        bytes.windows(4).filter(|part| part == b"crc?").count(),
        3,
        "only what changed"
    );
    let mut cut = [&b"\x89PNG\r\n\x1a\n\0\0\xff\0tEXt"[..], b"exif:Make\0Canon"].concat();
    assert!(formats::clean(&mut cut));
    assert_clean(&cut, "cut off");
}

#[test]
fn a_webp_and_a_tiff_are_cleaned() {
    let chunk = |kind: &[u8; 4], inside: &[u8]| {
        let fill: &[u8] = if inside.len() % 2 == 1 { b"\0" } else { b"" };
        [
            &kind[..],
            &(inside.len() as u32).to_le_bytes(),
            inside,
            fill,
        ]
        .concat()
    };
    let mut bytes = [
        b"RIFF\0\0\0\0WEBP".to_vec(),
        chunk(b"VP8 ", b"pixel"),
        chunk(b"EXIF", &exif(true)),
        chunk(b"XMP ", b"52,30.2N"),
    ]
    .concat();
    assert!(formats::clean(&mut bytes));
    assert_clean(&bytes, "webp");
    assert!(has(&bytes, "pixel"));
    for little in [true, false] {
        let mut tiff = exif(little);
        assert!(formats::clean(&mut tiff));
        assert_clean(&tiff, "tiff");
    }
}

#[test]
fn what_is_broken_or_hostile_does_no_harm() {
    let whole = [jpeg(true), exif(false)];
    for one in &whole {
        for cut in 0..one.len() {
            formats::clean(&mut one[..cut].to_vec());
        }
        let mut chance = 7_u32;
        for _ in 0..20_000 {
            let mut bytes = one.clone();
            for _ in 0..4 {
                chance = chance.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = chance as usize % bytes.len();
                bytes[at] = if chance & 0x1000 == 0 {
                    0xff
                } else {
                    (chance >> 24) as u8
                };
            }
            formats::clean(&mut bytes);
        }
    }
    // A list that leads to itself, and one that claims to be endless.
    formats::clean(&mut b"II*\0\x08\0\0\0\0\0\x08\0\0\0".to_vec());
    formats::clean(
        &mut b"II*\0\x08\0\0\0\xff\xff\x4a\x01\x04\0\xff\xff\xff\xff\x08\0\0\0".to_vec(),
    );
}

#[test]
fn a_picture_that_can_not_be_cleaned_is_refused() {
    let f = Fixture::new("scrub");
    let bin = f.folder("bin");
    let tools = Tools::stand_ins(&bin);
    let clean = |name: &str| clean(&f.path(name), &tools, &Cancel::new());
    // A phone's picture under another name, and one of a kind that hides more than a TIFF.
    f.write("IMG_1.jpg", "\0\0\0\x18ftypheic Canon");
    fs::write(f.path("raw.dng"), exif(true)).unwrap();
    f.write("photo.heic", "x");
    for name in ["IMG_1.jpg", "raw.dng", "photo.heic"] {
        assert_eq!(
            clean(name).unwrap_err().to_string(),
            "that needs exiftool",
            "{name}"
        );
    }
    let script = "#!/bin/sh\nfor last; do :; done\nprintf 'cleaned %s' \"${last##*/}\"\n";
    fs::write(bin.join("exiftool"), script).unwrap();
    fs::set_permissions(bin.join("exiftool"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(clean("photo.heic").unwrap(), b"cleaned photo.heic");
    fs::write(bin.join("exiftool"), "#!/bin/sh\nexit 1\n").unwrap();
    assert_eq!(
        clean("photo.heic").unwrap_err().to_string(),
        "exiftool couldn't read it"
    );
    let heic = Path::new("a.HEIC");
    assert!(
        applies(heic) && possible(heic, &tools) && !possible(heic, &Tools::stand_ins(f.root()))
    );
    assert!(applies(Path::new("a.JPEG")) && !applies(Path::new("a.pdf")));
}

#[test]
fn copies_to_share_keep_their_names() {
    let f = Fixture::new("copies");
    let tools = Tools::stand_ins(f.root());
    for name in ["Camera/IMG_1.jpg", "Desktop/IMG_1.jpg"] {
        f.write(name, "");
        fs::write(f.path(name), jpeg(true)).unwrap();
    }
    f.write("notes.txt", "notes");
    let runtime = f.folder("run");
    // Copies of two days ago, and another program's folder of the same age.
    let ago = SystemTime::now() - 2 * KEPT;
    for name in ["run/maia-shared-1-1", "run/other"] {
        let old = fs::File::open(f.folder(name)).unwrap();
        old.set_modified(ago).unwrap();
    }
    let files = ["Camera/IMG_1.jpg", "notes.txt", "Desktop/IMG_1.jpg"].map(|name| f.path(name));
    let copies = |files: &[PathBuf]| copies(files, &runtime, &tools, &Cancel::new());
    let shared = copies(&files).unwrap();
    assert!(shared[1] == files[1] && shared[0] != shared[2]);
    for at in [0, 2] {
        assert!(shared[at].ends_with("IMG_1.jpg") && shared[at].starts_with(&runtime));
        assert_clean(&fs::read(&shared[at]).unwrap(), "copy");
        assert!(
            has(&fs::read(&files[at]).unwrap(), "Canon"),
            "the original is as it was"
        );
    }
    let mode = |path: &Path| fs::metadata(path).unwrap().mode() & 0o777;
    assert_eq!(
        (mode(&shared[0]), mode(shared[0].parent().unwrap())),
        (0o600, 0o700)
    );
    assert!(!f.path("run/maia-shared-1-1").exists() && f.path("run/other").exists());
    let before = fs::read_dir(&runtime).unwrap().count();
    let refused = copies(&[files[0].clone(), f.write("b.heic", "")]).unwrap_err();
    let said = "Couldn't leave out the place in b.heic: that needs exiftool";
    assert_eq!(refused.to_string(), said);
    assert_eq!(
        fs::read_dir(&runtime).unwrap().count(),
        before,
        "nothing is left"
    );
}

#[test]
fn other_programs_find_nothing_either() {
    let f = Fixture::new("exiv2");
    let system = Tools::system();
    let run = |name: &str, args: &[&str]| {
        let tool = system.tool(name).unwrap().args(args);
        tool.within(f.root()).run().unwrap()
    };
    let Some(magick) = crate::magick::command(&system).filter(|_| system.have("exiv2")) else {
        eprintln!("needs ImageMagick and exiv2: skipped");
        return;
    };
    run(
        magick,
        &["-size", "96x64", "gradient:red-blue", "photo.jpg"],
    );
    let mut args = Vec::new();
    for field in [
        "set Exif.GPSInfo.GPSLatitude 52/1 30/1 1234/100",
        "set Exif.GPSInfo.GPSLatitudeRef N",
        "set Exif.Image.Make Canon",
        "set Exif.Image.Model EOS R6",
        "set Exif.Image.Artist Jane Doe",
        "set Exif.Image.Orientation 6",
        "set Exif.Photo.DateTimeOriginal 2026:10:18 14:22:05",
        "set Exif.Photo.BodySerialNumber 123456789",
        "set Xmp.exif.GPSLatitude 52,30.2N",
        "set Iptc.Application2.City Berlin",
    ] {
        args.extend(["-M", field]);
    }
    args.push("photo.jpg");
    assert!(run("exiv2", &args).ok());
    for name in ["photo.png", "photo.webp", "photo.tif"] {
        run(magick, &["photo.jpg", name]);
    }
    // ImageMagick does not take the fields along into this one.
    args.pop();
    args.push("photo.tif");
    assert!(run("exiv2", &args).ok());
    for name in ["photo.jpg", "photo.png", "photo.webp", "photo.tif"] {
        let pixels = |name: &str| run(magick, &[name, "-depth", "8", "rgb:-"]).out;
        let before = pixels(name);
        assert!(
            run("exiv2", &["-pa", name]).text().contains("Canon"),
            "{name}"
        );
        let clean = clean(&f.path(name), &system, &Cancel::new()).unwrap();
        fs::write(f.path(name), &clean).unwrap();
        let after = run("exiv2", &["-pa", name]);
        for secret in SECRETS.iter().chain(&["52/1", "GPSLatitude"]) {
            assert!(
                !after.text().contains(secret),
                "{name}: {secret}\n{}",
                after.text()
            );
        }
        assert!(
            after.text().contains("2026:10:18 14:22:05"),
            "{name}: the date stays"
        );
        assert_clean(&clean, name);
        assert!(
            !before.is_empty() && pixels(name) == before,
            "{name}: the same picture"
        );
    }
}
