use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::Wake;
use maia_base::tool::Tools;

use super::theme::Themes;
use super::*;
use crate::picture::encode_png;
use crate::testing::{Folder, plain, wait};

const RED: [u8; 4] = [255, 0, 0, 255];
const DRAWING: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">
<rect width="64" height="64" fill="blue"/></svg>"#;

fn folders(folder: &Folder) -> IconFolders {
    IconFolders::new(
        &folder.join("data"),
        &folder.join("home"),
        &[folder.join("system")],
    )
}

/// A theme with these folders, each with what its section says.
fn theme(folder: &Folder, name: &str, inherits: &str, inside: &[(&str, &str)]) {
    let names: Vec<&str> = inside.iter().map(|(name, _)| *name).collect();
    let mut index = format!(
        "[Icon Theme]\nName=x\nInherits={inherits}\nDirectories={},not/there\n[not/there]\nSize=9\n",
        names.join(",")
    );
    for (name, says) in inside {
        index.push_str(&["[", name, "]\n", &says.replace(' ', "\n"), "\n"].concat());
    }
    folder.file(&format!("system/icons/{name}/index.theme"), index);
}

fn icon(folder: &Folder, path: &str) -> PathBuf {
    let bytes = if path.ends_with("svg") {
        DRAWING.as_bytes().to_vec()
    } else {
        encode_png(&plain(48, 48, RED), &[]).unwrap()
    };
    folder.file(path, bytes)
}

#[test]
fn the_best_size_of_the_first_theme_that_has_it() {
    let folder = Folder::new();
    theme(
        &folder,
        "Set",
        "Parent",
        &[
            ("16", "Size=16 Type=Fixed"),
            ("16@2", "Size=16 Scale=2 Type=Fixed"),
            ("48", "Size=48 Threshold=4"),
            ("scalable", "Size=64 Type=Scalable MinSize=16 MaxSize=512"),
            ("symbolic", "Size=16 Type=Scalable"),
        ],
    );
    theme(&folder, "Parent", "Set,hicolor", &[("32", "Size=32")]);
    theme(&folder, "hicolor", "", &[("32", "Size=32")]);
    let set = |path: &str| icon(&folder, &format!("system/icons/Set/{path}"));
    let (small, twice, large) = (set("16/a.png"), set("16@2/a.png"), set("48/a.png"));
    let drawn = set("scalable/b.svg");
    let small_b = set("16/b.png");
    let mono = set("symbolic/c-symbolic.svg");
    set("symbolic/c.svg");
    let own = icon(&folder, "data/icons/Set/48/a.svg");
    let parent = icon(&folder, "system/icons/Parent/32/d.png");
    let last = icon(&folder, "system/icons/hicolor/32/e.png");
    let common = {
        theme(&folder, "Adwaita", "", &[("32", "Size=32")]);
        icon(&folder, "system/icons/Adwaita/32/d.png");
        icon(&folder, "system/icons/Adwaita/32/e.png")
    };
    let themes = Themes::read(&folders(&folder), Some("Set"));
    assert_eq!(themes.find("a", 16), Some(small));
    assert_eq!(themes.find("a", 32), Some(twice));
    assert_eq!(
        themes.find("a", 44),
        Some(own),
        "a drawing before a picture"
    );
    assert_eq!(
        themes.find("b", 40),
        Some(drawn),
        "drawings are for every size"
    );
    assert_ne!(
        themes.find("b", 16),
        Some(small_b),
        "at the size of the small one too"
    );
    assert_eq!(
        themes.find("c", 16),
        None,
        "what has one colour is for those who ask"
    );
    assert_eq!(themes.find("c-symbolic", 16), Some(mono));
    assert_eq!(
        themes.find("d", 99),
        Some(parent),
        "what it inherits from comes first"
    );
    assert_eq!(themes.find("e", 32), Some(common), "hicolor is last");
    assert_ne!(themes.find("e", 32), Some(last));
    fs::remove_file(large).unwrap();
    for name in ["", "../16/a", "x/../a", "none"] {
        assert_eq!(themes.find(name, 16), None, "{name}");
    }
}

#[test]
fn a_theme_that_leads_out_of_its_folder_is_none() {
    let folder = Folder::new();
    theme(
        &folder,
        "Set",
        "../../outside,..",
        &[("../../../outside/32", "Size=32")],
    );
    icon(&folder, "outside/32/a.png");
    folder.file(
        "outside/index.theme",
        "[Icon Theme]\nDirectories=32\n[32]\nSize=32\n",
    );
    let themes = Themes::read(&folders(&folder), Some("Set"));
    assert_eq!(themes.find("a", 32), None);
    let themes = Themes::read(&folders(&folder), Some("../../outside"));
    assert_eq!(themes.find("a", 32), None);
}

#[test]
fn icons_are_drawn_once_and_anew_when_the_theme_changes() {
    let folder = Folder::new();
    theme(&folder, "One", "", &[("48", "Size=48")]);
    theme(&folder, "Two", "", &[("s", "Size=48 Type=Scalable")]);
    icon(&folder, "system/icons/One/48/folder.png");
    icon(&folder, "system/icons/Two/s/folder.svg");
    let icons = Icons::new(folders(&folder), Some("One".to_owned()), Wake::none());
    let names = IconNames::of_folder(Path::new("/x"), true, &[]);
    assert!(icons.get(&names, 24).is_none());
    let again = |other: u64| wait(|| icons.get(&names, 24).filter(|icon| icon.id != other));
    let first = wait(|| icons.get(&names, 24));
    assert_eq!(
        (first.pixels.size(), first.pixels.at(3, 3)),
        ([24, 24], RED)
    );
    assert_eq!(icons.get(&names, 24).unwrap().id, first.id);
    icons.set_theme(Some("Two".to_owned()));
    let second = wait(|| icons.get(&names, 100));
    assert_eq!(
        (second.pixels.size(), second.pixels.at(3, 3)),
        ([100, 100], [0, 0, 255, 255])
    );
    assert_eq!(
        again(first.id).pixels.at(3, 3),
        [0, 0, 255, 255],
        "none is left of the other"
    );
    // One that no theme has is not looked for again and again.
    let none = IconNames::one("none");
    let before = icons.generation();
    icons.get(&none, 24);
    wait(|| (icons.generation() != before).then_some(()));
    let before = icons.generation();
    assert!(icons.get(&none, 24).is_none());
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(icons.generation(), before);
    // Until one is installed.
    icons.refresh();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(icons.generation(), before, "nothing has changed");
    icon(&folder, "system/icons/Two/s/none.svg");
    icons.refresh();
    wait(|| icons.get(&none, 24));
}

#[test]
fn a_path_is_an_icon_of_its_own() {
    let folder = Folder::new();
    let path = icon(&folder, "app/icon.png");
    let icons = Icons::new(folders(&folder), None, Wake::none());
    let names = IconNames::one(path.to_str().unwrap());
    assert_eq!(wait(|| icons.get(&names, 32)).pixels.width(), 32);
}

#[test]
fn files_and_folders_have_names_from_the_nearest_to_the_general() {
    let folder = Folder::new();
    folder.file(
        "one/mime/generic-icons",
        "application/pdf:x-office-document\nnonsense\n",
    );
    folder.file("two/mime/generic-icons", "application/pdf:other\na/b:c\n");
    let generic = GenericNames::read(&[folder.join("one"), folder.join("two")]);
    let names = |mime, executable| IconNames::of_file(mime, executable, &generic).0.to_vec();
    assert_eq!(
        names("application/pdf", false),
        [
            "application-pdf",
            "x-office-document",
            "application-x-generic",
            "text-x-generic",
            "unknown"
        ]
    );
    assert_eq!(names("a/b", true)[1..3], ["c", "application-x-executable"]);
    assert_eq!(names("image/png", true)[1], "image-x-generic");
    let home = folder.join("home");
    let special = special_folders(&home, &folder.join("config"), "/trash".into());
    let first = |path: &Path| IconNames::of_folder(path, false, &special).0[0].clone();
    assert_eq!(first(&home.join("Downloads")), "folder-download");
    assert_eq!(first(&home), "user-home");
    assert_eq!(first(&home.join("Music")), "folder-music");
    assert_eq!(first(Path::new("/trash")), "user-trash");
    assert_eq!(first(Path::new("/other")), "folder");
}

#[test]
fn the_theme_is_what_the_desktop_is_set_to() {
    let folder = Folder::new();
    let config = folder.join("config");
    let tools = Tools::stand_ins(&folder.join("bin"));
    assert_eq!(configured_theme(&tools, &config), None);
    folder.file(
        "config/kdeglobals",
        "[General]\nTheme=no\n[Icons]\nTheme=breeze-dark\n",
    );
    assert_eq!(
        configured_theme(&tools, &config).as_deref(),
        Some("breeze-dark")
    );
    folder.file(
        "config/gtk-3.0/settings.ini",
        "[Settings]\ngtk-icon-theme-name = \"Papirus\"\n",
    );
    assert_eq!(
        configured_theme(&tools, &config).as_deref(),
        Some("Papirus")
    );
    folder.program("gsettings", "echo \"'Adwaita'\"");
    assert_eq!(
        configured_theme(&tools, &config).as_deref(),
        Some("Adwaita")
    );
}

#[test]
fn small_icons_are_exact_and_large_ones_go_in_steps() {
    let sides = [3.0, 15.6, 33.0, 64.0, 65.0, 200.0, 5000.0].map(pixels_for);
    assert_eq!(sides, [8, 16, 33, 64, 80, 208, 512]);
}

#[test]
fn a_drawing_of_which_nothing_is_seen_is_no_icon() {
    let folder = Folder::new();
    theme(&folder, "hicolor", "", &[("s", "Size=48 Type=Scalable")]);
    let letters = r#"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48">
        <text x="4" y="40">X</text></svg>"#;
    folder.file("system/icons/hicolor/s/letters.svg", letters);
    icon(&folder, "system/icons/hicolor/s/square.svg");
    let icons = Icons::new(folders(&folder), None, Wake::none());
    let [letters, square] = ["letters", "square"].map(IconNames::one);
    assert!(icons.get(&letters, 16).is_none() && icons.get(&square, 16).is_none());
    // They are drawn one after the other.
    wait(|| icons.get(&square, 16));
    assert!(icons.get(&letters, 16).is_none());
}
