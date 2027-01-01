//! With a real disk image, made here, and the programs of macOS that look through it. Nothing is
//! started but programs that say their version.

use std::cell::Cell;
use std::os::unix::fs::PermissionsExt;

use maia_base::Wake;
use maia_testkit::TempFolder;

use super::*;
use crate::sys::swap::APP;
use crate::testing::put;
use crate::update::Updater;
use crate::update::release::{Found, parse};

const NEW: &str = "9.9.9";
const IMAGE: &str = "Maia-9.9.9-macos-universal.dmg";

fn run(program: &str, arguments: &[&str]) {
    let tool = Tools::system().tool(program).unwrap().args(arguments);
    let done = tool.run().and_then(maia_base::tool::Answer::or_complaint);
    assert!(done.is_ok(), "{program} {arguments:?}: {done:?}");
}

/// The source of a program that says it is Maia of that version.
fn source(number: &str) -> String {
    format!("#include <stdio.h>\nint main(void) {{ puts(\"maia {number}\"); return 0; }}\n")
}

/// Makes an application at `app` that is Maia of the version `number`, for `processors`.
fn make_app(app: &Path, number: &str, processors: &[&str]) {
    let list = include_str!("../../../../../../packaging/macos/Info.plist");
    put(
        &app.join("Contents/Info.plist"),
        list.replace("@VERSION@", number),
    );
    put(&app.join("Contents/Resources/LICENSE.txt"), "free");
    let code = app.with_extension("c");
    put(&code, source(number));
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    let program = app.join(PROGRAM);
    let mut arguments = vec!["-o", program.to_str().unwrap(), code.to_str().unwrap()];
    arguments.extend(processors.iter().flat_map(|one| ["-arch", *one]));
    run("cc", &arguments);
    fs::remove_file(code).unwrap();
    sign(app);
}

fn sign(app: &Path) {
    let app = app.to_str().unwrap();
    run("codesign", &["--force", "--sign", "-", app]);
}

const BOTH: [&str; 2] = ["arm64", "x86_64"];

/// Packs the folder `of` as the image of the release.
fn pack(of: &Path, image: &Path) {
    let (of, image) = (of.to_str().unwrap(), image.to_str().unwrap());
    let options = [
        "create", "-quiet", "-ov", "-volname", "Maia", "-format", "UDZO",
    ];
    run(
        "hdiutil",
        &[&options[..], &["-srcfolder", of, image]].concat(),
    );
}

fn release(sum: &str) -> Release {
    let below = "https://github.com/yappologistic/Maia/releases/download/v9.9.9";
    let file = |name: &str| format!(r#"{{"name":"{name}","browser_download_url":"{below}/{name}""#);
    let answer = format!(
        r#"{{"tag_name":"v{NEW}","assets":[{}}},{},"digest":"sha256:{sum}"}}]}}"#,
        file(SUMS),
        file(IMAGE)
    );
    match parse(answer.as_bytes()) {
        Some(Found::Release(release)) => release,
        other => panic!("{other:?}"),
    }
}

/// A Mac with Maia in a folder of its own, and the release that `make` makes an application for.
struct Stage {
    folder: TempFolder,
    updater: Updater,
    release: Release,
}

impl Stage {
    fn new(make: impl FnOnce(&Path)) -> Self {
        let folder = TempFolder::new();
        let at = |name: &str| folder.path().join(name);
        let app = at("Applications").join(APP);
        make_app(&app, VERSION, &BOTH);
        make(&at("disk").join(APP));
        let image = at(IMAGE);
        pack(&at("disk"), &image);
        let sum = sum_of(&image).unwrap();
        let listed = format!("{sum}  {IMAGE}\n");
        let program = Program {
            file: app.join(PROGRAM),
            image: None,
            search: vec![],
        };
        let cache = at("cache");
        let tools = Tools::system();
        let mut updater = Updater::new(program, VERSION, &at(""), &cache, tools, Wake::none());
        updater.fetch = Arc::new(move |address, to| match to {
            Some(to) => {
                assert!(address.ends_with(IMAGE));
                fs::copy(&image, to).map_err(|why| why.to_string())?;
                Ok(vec![])
            }
            None => Ok(listed.clone().into()),
        });
        Self {
            release: release(&sum),
            folder,
            updater,
        }
    }

    fn apply(&self) -> State {
        self.apply_and_tell(&|_| ())
    }

    fn apply_and_tell(&self, installing: &dyn Fn(&str)) -> State {
        let release = self.release.clone();
        let fetch = &*self.updater.fetch;
        self.updater.means.apply(release, fetch, installing)
    }

    fn beside(&self) -> PathBuf {
        self.folder.path().join("Applications/.maia-update")
    }

    /// Whether only the old Maia is there.
    fn is_untouched(&self) -> bool {
        let app = self.folder.path().join("Applications").join(APP);
        let real = Real {
            tools: Tools::system(),
        };
        real.number(&app).as_deref() == Some(VERSION)
            && !self.beside().exists()
            && !self.folder.path().join("cache/updates").exists()
    }
}

fn is_mounted(at: &Path) -> bool {
    let all = Tools::system().tool("mount").unwrap().run().unwrap();
    all.text().contains(at.to_str().unwrap())
}

#[test]
fn a_release_is_made_ready_beside_and_its_image_is_closed() {
    let stage = Stage::new(|app| make_app(app, NEW, &BOTH));
    assert!(stage.updater.replaces_itself());
    let image = stage.folder.path().join("cache/updates/Maia.dmg");
    let told = Cell::new(0);
    let installing = |version: &str| {
        assert_eq!(version, "v9.9.9");
        assert!(image.exists(), "the download is over");
        told.set(told.get() + 1);
    };
    let ready = State::Ready("v9.9.9".into());
    assert_eq!(stage.apply_and_tell(&installing), ready);
    assert_eq!(told.get(), 1, "the rest is not called a download");
    let next = stage.beside().join("next");
    let real = Real {
        tools: Tools::system(),
    };
    assert_eq!(real.check(&next, NEW), Ok(()));
    assert!(!is_mounted(stage.folder.path()));
    let left = fs::read_dir(stage.folder.path().join("cache/updates")).unwrap();
    assert_eq!(left.count(), 0, "the download is gone");
    // Once more: what was ready makes room.
    assert_eq!(stage.apply(), State::Ready("v9.9.9".into()));
}

#[test]
fn what_is_not_the_maia_of_the_release_is_left_out() {
    let says = |make: &dyn Fn(&Path)| {
        let stage = Stage::new(make);
        let said = stage.apply();
        assert!(stage.is_untouched(), "{said:?}");
        assert!(!is_mounted(stage.folder.path()));
        match said {
            State::Failed(why) => why,
            other => panic!("{other:?}"),
        }
    };
    let changed = |change: &'static dyn Fn(&Path)| {
        move |app: &Path| {
            make_app(app, NEW, &BOTH);
            change(app);
        }
    };
    let why = says(&|app| make_app(app, "9.9.8", &BOTH));
    assert!(why.contains("another version"), "{why}");
    let why = says(&|app| make_app(app, NEW, &["arm64"]));
    assert!(why.contains("every Mac"), "{why}");
    let why = says(&changed(&|app| {
        put(&app.join("Contents/Resources/LICENSE.txt"), "changed");
    }));
    assert!(why.contains("signature"), "{why}");
    let why = says(&changed(&|app| {
        put(&app.join("Contents/Resources/more"), "added");
    }));
    assert!(why.contains("signature"), "{why}");
    let list = |from: &'static str, to: &'static str| {
        move |app: &Path| {
            make_app(app, NEW, &BOTH);
            let file = app.join("Contents/Info.plist");
            let text = fs::read_to_string(&file).unwrap();
            assert!(text.contains(from));
            fs::write(file, text.replace(from, to)).unwrap();
            sign(app);
        }
    };
    let why = says(&list("io.github.yappologistic.Maia", "io.github.other"));
    assert!(why.contains("isn't Maia"), "{why}");
    let why = says(&list("<string>13.0</string>", "<string>99.0</string>"));
    assert!(why.contains("needs macOS 99.0"), "{why}");
    let why = says(&changed(&|app| {
        std::os::unix::fs::symlink("/etc", app.join("Contents/Resources/link")).unwrap();
    }));
    assert!(why.contains("isn't Maia's"), "{why}");
}

#[test]
fn a_wrong_download_is_not_even_opened() {
    let mut stage = Stage::new(|app| make_app(app, NEW, &BOTH));
    let right = Arc::clone(&stage.updater.fetch);
    stage.updater.fetch = Arc::new(move |address, to| {
        let done = right(address, to)?;
        if let Some(to) = to {
            let mut bytes = fs::read(to).unwrap();
            bytes[100] ^= 1;
            fs::write(to, bytes).unwrap();
        }
        Ok(done)
    });
    assert!(matches!(stage.apply(), State::Failed(why) if why.contains("checksum")));
    assert!(stage.is_untouched());
}

#[test]
fn an_image_that_a_maia_left_open_is_closed_before_the_next() {
    let stage = Stage::new(|app| make_app(app, NEW, &BOTH));
    let disk = stage.folder.path().join("cache/updates/disk");
    fs::create_dir_all(&disk).unwrap();
    let real = Real {
        tools: Tools::system(),
    };
    real.open_image(&stage.folder.path().join(IMAGE), &disk)
        .unwrap();
    assert!(is_mounted(&disk) && disk.join(APP).exists());
    assert!(fs::write(disk.join("x"), "").is_err(), "for reading only");
    assert_eq!(stage.apply(), State::Ready("v9.9.9".into()));
    assert!(!is_mounted(stage.folder.path()));
}

#[test]
fn only_an_application_that_can_be_written_to_is_replaced() {
    let folder = TempFolder::new();
    let at = |name: &str| folder.path().join(name);
    let app = at("Applications").join(APP);
    put(&app.join(PROGRAM), "maia");
    let program = app.join(PROGRAM);
    assert_eq!(replaceable(&program), Some(app.clone()));
    let build = at("target/release/maia");
    put(&build, "maia");
    assert_eq!(replaceable(&build), None);
    let link = at("Link.app");
    std::os::unix::fs::symlink(&app, &link).unwrap();
    assert_eq!(replaceable(&link.join(PROGRAM)), None);
    let passing = at("AppTranslocation/1/d").join(APP);
    put(&passing.join(PROGRAM), "maia");
    assert_eq!(replaceable(&passing.join(PROGRAM)), None);
    let rights = |mode| {
        fs::set_permissions(at("Applications"), fs::Permissions::from_mode(mode)).unwrap();
    };
    rights(0o555);
    assert_eq!(replaceable(&program), None);
    rights(0o755);
    assert_eq!(
        replaceable(Path::new("/Volumes/Maia/Maia.app/Contents/MacOS/maia")),
        None
    );
}

#[test]
fn versions_of_macos_are_compared_by_their_numbers() {
    assert!(is_enough("13.0", "13.0") && is_enough("26.1", "13") && is_enough("13.0.1", "13.0"));
    assert!(!is_enough("12.7.6", "13.0") && !is_enough("9.9", "10.0"));
}
