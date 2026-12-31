use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use maia_base::tool::Tools;

use super::entry::Entry;
use super::exec::{Target, commands};
use super::*;
use crate::mime::{FOLDER, Shape, Types, UNKNOWN};
use crate::place::{Folders, Session};
use crate::sys::linux::dbus::testing::PrivateBus;
use crate::sys::linux::dbus::{Answer, Kind, Ownership, Value};
use crate::testing::{calls, folder, put, stand_in, until};

/// An application whose entry says no more than its command.
fn entry_with(command: &str) -> Application {
    Application {
        name: command.to_owned(),
        exec: command.to_owned(),
        ..Application::default()
    }
}

/// A small database and three applications below `root`.
fn computer(root: &Path) -> Folders {
    let folders = Folders::below(root);
    let system = root.join("usr/share");
    put(
        &system.join("mime/globs2"),
        "# made up\n50:image/png:*.png\n50:text/plain:*.txt\n50:application/gzip:*.gz\n\
         50:application/x-compressed-tar:*.tar.gz\n50:text/x-csrc:*.c\n50:text/x-c++src:*.C:cs\n\
         60:application/x-sharedlib:*.so.[0-9]*\n50:text/x-makefile:makefile\n\
         10:text/x-readme:readme*\n50:application/x-old:*.old\n",
    );
    put(
        &system.join("mime/subclasses"),
        "application/x-shellscript text/plain\nimage/svg+xml application/xml\n",
    );
    put(&system.join("mime/aliases"), "image/x-png image/png\n");
    put(
        &system.join("mime/image/png.xml"),
        "<mime-type><comment xml:lang=\"de\">Bild</comment><comment>PNG &amp; image</comment>",
    );
    put(
        &system.join("mime/magic"),
        b"MIME-Magic\0\n[50:image/png]\n>0=\0\x04\x89PNG\n",
    );
    let application = |id: &str, more: &str| {
        let text = format!("[Desktop Entry]\nType=Application\nName={id}\n{more}\n");
        put(
            &system.join("applications").join(format!("{id}.desktop")),
            text,
        );
    };
    application("viewer", "Exec=viewer %U\nMimeType=image/png;");
    application(
        "editor",
        "Exec=editor %F\nMimeType=text/plain;\nTerminal=true",
    );
    application(
        "kde/paint",
        "Exec=paint %f\nMimeType=image/png;\nNoDisplay=true",
    );
    folders
}

fn load(folders: &Folders, session: &Session) -> (Types, Applications) {
    let tools = Tools::stand_ins(&folders.home);
    (
        Types::load(folders),
        Applications::load(folders, session, &tools),
    )
}

#[test]
fn a_name_says_its_type() {
    let folders = computer(&folder("mime-names"));
    let (types, _) = load(&folders, &Session::bare());
    let of = |name| types.of_name(name, Shape::File);
    assert_eq!(of("x.PNG"), "image/png");
    assert_eq!(of("a.tar.gz"), "application/x-compressed-tar");
    assert_eq!(of("a.b.gz"), "application/gzip");
    assert_eq!((of("a.c"), of("a.C")), ("text/x-csrc", "text/x-c++src"));
    assert_eq!(of("libx.so.1.2"), "application/x-sharedlib");
    assert_eq!(of("Makefile"), "text/x-makefile");
    assert_eq!(of("README"), "text/x-readme");
    assert_eq!(of("readme.txt"), "text/plain", "the heavier rule");
    assert_eq!(of("what.zzz"), UNKNOWN);
    assert_eq!(
        types.of_name("tool", Shape::Executable),
        "application/x-executable"
    );
    assert_eq!(types.of_name("x.png", Shape::Folder), FOLDER);
    assert!(types.is_named("Makefile") && !types.is_named("x.png"));
}

#[test]
fn the_persons_own_types_stand_for_the_systems() {
    let folders = computer(&folder("mime-own"));
    put(
        &folders.data.join("mime/globs2"),
        "50:image/x-mine:*.png\n0:application/x-old:__NOGLOBS__\n50:text/x-new:*.txt2\n",
    );
    let (types, _) = load(&folders, &Session::bare());
    assert_eq!(types.of_name("x.png", Shape::File), "image/x-mine");
    assert_eq!(types.of_name("x.old", Shape::File), UNKNOWN);
    assert_eq!(types.of_name("x.gz", Shape::File), "application/gzip");
}

#[test]
fn a_file_without_a_telling_name_is_known_by_its_start() {
    let at = folder("mime-start");
    let (types, _) = load(&computer(&at), &Session::bare());
    let of = |bytes: &[u8]| {
        put(&at.join("scan"), bytes);
        types.of_path(&at.join("scan")).to_owned()
    };
    assert_eq!(of(b"\x89PNG\r\n"), "image/png");
    assert_eq!(of("hällo\n".as_bytes()), "text/plain");
    assert_eq!(of(b"\0\x01\x02"), UNKNOWN);
    assert_eq!(of(b""), UNKNOWN);
    assert_eq!(types.of_path(&at), FOLDER);
    assert_eq!(types.of_path(&at.join("gone")), UNKNOWN);
}

#[test]
fn a_type_is_what_it_is_a_kind_of() {
    let folders = computer(&folder("mime-kinds"));
    let (types, _) = load(&folders, &Session::bare());
    assert!(types.is_a("image/png", "image/*") && !types.is_a("text/plain", "image/*"));
    assert!(types.is_a("text/x-csrc", "text/plain") && types.is_a("text/plain", "*"));
    assert!(types.is_a("application/x-shellscript", "text/plain"));
    assert!(types.is_a("image/x-png", "image/png"), "another name of it");
    put(
        &folders.data.join("mime/subclasses"),
        "a/one a/two\na/two a/one\n",
    );
    let (types, _) = load(&folders, &Session::bare());
    assert!(!types.is_a("a/one", "b/none"), "a circle has an end");
}

#[test]
fn what_a_file_is_called_comes_from_the_database() {
    let folders = computer(&folder("mime-words"));
    let (types, _) = load(&folders, &Session::bare());
    let file = Shape::File;
    assert_eq!(types.label("x.png", file), "PNG & image");
    assert_eq!(types.label("x.zzz", file), "ZZZ File");
    assert_eq!(types.label("x", file), "File");
    assert_eq!(types.short("Docs", Shape::Folder), "Folder");
    assert_eq!(types.short("a.txt", file), "Text");
}

#[test]
fn applications_come_in_the_order_of_the_lists() {
    let at = folder("mime-applications");
    let folders = computer(&at);
    let session = Session {
        desktops: vec!["KDE".into()],
        ..Session::bare()
    };
    let names = |mime: &str| {
        let (types, applications) = load(&folders, &session);
        let found = applications.that_open(mime, &types);
        found
            .iter()
            .map(|one| one.id.trim_end_matches(".desktop").to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names("image/png"),
        ["kde-paint", "viewer"],
        "by name without lists"
    );
    assert_eq!(names("text/x-csrc"), ["editor"], "a source file is a text");
    assert_eq!(names("video/mp4"), [] as [String; 0]);
    let system = at.join("usr/share/applications");
    put(
        &system.join("mimeinfo.cache"),
        "[MIME Cache]\nimage/png=viewer.desktop;kde-paint.desktop;gone.desktop;\n",
    );
    assert_eq!(names("image/png"), ["viewer", "kde-paint"]);
    let common = folders.config.join("mimeapps.list");
    put(
        &common,
        "[Added Associations]\nimage/png=editor.desktop;\n\
         [Default Applications]\nimage/png=gone.desktop;kde-paint.desktop;\n",
    );
    assert_eq!(names("image/png"), ["kde-paint", "editor", "viewer"]);
    put(
        &folders.config.join("kde-mimeapps.list"),
        "[Default Applications]\nimage/png=viewer.desktop\n",
    );
    assert_eq!(
        names("image/png")[0],
        "viewer",
        "the desktop's own list first"
    );
    fs::remove_file(folders.config.join("kde-mimeapps.list")).unwrap();
    put(
        &common,
        "[Removed Associations]\nimage/png=viewer.desktop;\n",
    );
    assert_eq!(names("image/png"), ["kde-paint"]);
}

#[test]
fn an_entry_of_the_persons_own_hides_the_systems() {
    let at = folder("mime-hidden");
    let folders = computer(&at);
    let own = folders.data.join("applications/viewer.desktop");
    put(
        &own,
        "[Desktop Entry]\nType=Application\nHidden=true\nName=x\nExec=x\n",
    );
    let (_, applications) = load(&folders, &Session::bare());
    assert!(applications.get("viewer.desktop").is_none());
    assert!(!applications.get("kde-paint.desktop").unwrap().listed);
}

#[test]
fn an_entry_is_read_in_the_language_and_desktop_of_the_session() {
    let session = Session {
        desktops: vec!["GNOME".into()],
        languages: vec!["de_AT".into(), "de".into()],
        ..Session::bare()
    };
    let read = |more: &str| {
        let text = format!("[Desktop Entry]\nType=Application\nExec=x\n{more}\n[Other]\nName=no");
        match Entry::parse(&text, "a.desktop", &session)? {
            Entry::Application(application) => Some(application),
            Entry::Link(_) => None,
        }
    };
    let named = "Name[de]=Bilder\nName=Pictures\nName[de_AT]=Büdln\nName[fr]=Images";
    assert_eq!(read(named).unwrap().name, "Büdln");
    assert_eq!(
        read("Name[de]=Bilder\nName=Pictures").unwrap().name,
        "Bilder"
    );
    assert!(read("Name=a").unwrap().listed);
    assert!(!read("Name=a\nOnlyShowIn=KDE;XFCE;").unwrap().listed);
    assert!(read("Name=a\nOnlyShowIn=gnome;").unwrap().listed);
    assert!(!read("Name=a\nNotShowIn=GNOME;").unwrap().listed);
    assert_eq!(read("Name=a\\sb\\\\c").unwrap().name, "a b\\c");
    assert!(read("Name=a\nHidden=true").is_none() && read("").is_none());
    let link = "[Desktop Entry]\nType=Link\nName=x\nURL=https://example.org/\n";
    let link = Entry::parse(link, "a", &session);
    assert_eq!(link, Some(Entry::Link("https://example.org/".into())));
}

#[test]
fn a_program_that_is_not_installed_hides_its_entry() {
    let at = folder("mime-try");
    let folders = computer(&at);
    let entry = "[Desktop Entry]\nType=Application\nName=x\nExec=x\nTryExec=thing\n";
    put(&folders.data.join("applications/x.desktop"), entry);
    let session = Session::bare();
    assert!(load(&folders, &session).1.get("x.desktop").is_none());
    stand_in(&folders.home, "thing", "");
    assert!(load(&folders, &session).1.get("x.desktop").is_some());
}

fn expand(exec: &str, files: &[&str]) -> Vec<Vec<String>> {
    let application = Application {
        name: "Zed".into(),
        exec: exec.into(),
        icon: "zed".into(),
        file: "/a/zed.desktop".into(),
        ..Application::default()
    };
    let files: Vec<Target> = files.iter().map(|file| Target::File(file.into())).collect();
    let text = |word: OsString| word.into_string().unwrap();
    commands(&application, &files)
        .into_iter()
        .map(|command| command.into_iter().map(text).collect())
        .collect()
}

#[test]
fn codes_of_a_command_are_replaced() {
    let one = &["/tmp/a b#.txt"][..];
    let two = &["/tmp/a b#.txt", "/tmp/c"][..];
    assert_eq!(
        expand("gedit %F", two),
        [["gedit", "/tmp/a b#.txt", "/tmp/c"]]
    );
    let addresses = [["vlc", "file:///tmp/a%20b%23.txt", "file:///tmp/c"]];
    assert_eq!(expand("vlc %U", two), addresses);
    assert_eq!(
        expand("one %f", two),
        [["one", "/tmp/a b#.txt"], ["one", "/tmp/c"]]
    );
    assert_eq!(
        expand("\"/opt/My App/run\" --x", one),
        [["/opt/My App/run", "--x", one[0]]]
    );
    assert_eq!(expand("a --name=%c %% %d", &[]), [["a", "--name=Zed", "%"]]);
    assert_eq!(
        expand("a %i %k \"\"", &[]),
        [["a", "--icon", "zed", "/a/zed.desktop", ""]]
    );
    assert_eq!(expand("a \"b \\\"c\\$\" %f", &[]), [["a", "b \"c$"]]);
    assert_eq!(expand("a --open=%f", one), [["a", "--open=/tmp/a b#.txt"]]);
    assert_eq!(expand("  ", one), [] as [Vec<String>; 0]);
}

#[test]
fn a_default_is_written_where_every_desktop_reads_it() {
    let at = folder("mime-defaults");
    let folders = computer(&at);
    let session = Session {
        desktops: vec!["KDE".into()],
        ..Session::bare()
    };
    let set = |id: &str| set_default(&folders, &session, id, "image/png");
    let current = || current_default(&folders, &session, "image/png");
    assert_eq!(current(), None);
    set("viewer.desktop").unwrap();
    let list = folders.config.join("mimeapps.list");
    let text = fs::read_to_string(&list).unwrap();
    assert_eq!(text, "[Default Applications]\nimage/png=viewer.desktop;\n");
    // Settings kept elsewhere: the link stays, and what else is in the file too.
    let elsewhere = at.join("dotfiles/list");
    put(
        &elsewhere,
        "# mine\n[Removed Associations]\nimage/png=kde-paint.desktop;x.desktop;\n\n\
         [Default Applications]\ntext/plain=editor.desktop\n",
    );
    fs::remove_file(&list).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &list).unwrap();
    set("kde-paint.desktop").unwrap();
    assert!(fs::symlink_metadata(&list).unwrap().is_symlink());
    assert_eq!(
        fs::read_to_string(&elsewhere).unwrap(),
        "# mine\n[Removed Associations]\nimage/png=x.desktop;\n\n\
         [Default Applications]\ntext/plain=editor.desktop\nimage/png=kde-paint.desktop;\n"
    );
    // A list of the desktop's own that says something else would hide it.
    let own = folders.config.join("kde-mimeapps.list");
    put(&own, "[Default Applications]\nimage/png=other.desktop\n");
    assert_eq!(current().as_deref(), Some("other.desktop"));
    set("viewer.desktop").unwrap();
    assert_eq!(current().as_deref(), Some("viewer.desktop"));
    assert!(set("a;b").is_err() && set("a\nb").is_err());
    assert!(set_default(&folders, &session, "a", "[x]").is_err());
}

#[test]
fn the_catalogue_notices_a_new_application() {
    let folders = computer(&folder("mime-catalogue"));
    let tools = Tools::stand_ins(&folders.home);
    let catalogue = Catalogue::new(folders.clone(), Session::bare(), tools);
    assert!(catalogue.refresh() && !catalogue.refresh());
    let before = catalogue.applications();
    let entry = "[Desktop Entry]\nType=Application\nName=New\nExec=new\n";
    put(&folders.data.join("applications/new.desktop"), entry);
    assert!(catalogue.applications().get("new.desktop").is_none());
    assert!(catalogue.refresh());
    assert!(catalogue.applications().get("new.desktop").is_some());
    assert!(
        before.get("new.desktop").is_none(),
        "who holds the old one keeps it"
    );
}

/// A launcher whose programs are stand-ins in a folder, which is given too.
fn launcher(root: &Path, bus: Option<String>) -> (Launcher, PathBuf) {
    let folders = computer(root);
    fs::create_dir_all(&folders.home).unwrap();
    let programs = root.join("bin");
    fs::create_dir_all(&programs).unwrap();
    let session = Session {
        bus,
        terminal: Some("mine".into()),
        ..Session::bare()
    };
    let tools = Tools::stand_ins(&programs);
    let catalogue = Catalogue::new(folders.clone(), session.clone(), tools.clone());
    let launcher = Launcher::new(Arc::new(catalogue), folders, session, tools);
    (launcher, programs)
}

fn said(programs: &Path) -> String {
    let mut lines = Vec::new();
    until("something was started", || {
        lines.extend(calls(programs));
        !lines.is_empty()
    });
    lines.join("\n")
}

#[test]
fn a_file_opens_in_its_application() {
    let at = folder("mime-open");
    let (launcher, programs) = launcher(&at, None);
    set_default(
        &launcher.folders,
        &Session::bare(),
        "viewer.desktop",
        "image/png",
    )
    .unwrap();
    stand_in(&programs, "viewer", "");
    stand_in(&programs, "mine", "");
    put(&at.join("a b.png"), "x");
    launcher.open(&at.join("a b.png"), None).unwrap();
    assert!(said(&programs).ends_with("mime-open/a%20b.png"));
    put(&at.join("n.txt"), "x");
    launcher.open(&at.join("n.txt"), None).unwrap();
    let line = said(&programs);
    assert!(
        line.starts_with("mine -e editor /") && line.ends_with("/n.txt"),
        "{line}"
    );
    put(&at.join("x.zzz"), "\0");
    let none = launcher.open(&at.join("x.zzz"), None).unwrap_err();
    assert_eq!(none, "No installed application opens this");
    stand_in(&programs, "xdg-open", "");
    launcher.open(&at.join("x.zzz"), None).unwrap();
    assert!(said(&programs).starts_with("xdg-open /"));
    let described = launcher.describe(&at.join("a b.png"));
    assert_eq!(
        (described.mime.as_str(), described.application.as_str()),
        ("image/png", "viewer")
    );
}

#[test]
fn the_token_goes_on_and_an_old_one_does_not() {
    let at = folder("mime-token");
    let (launcher, programs) = launcher(&at, None);
    stand_in(
        &programs,
        "viewer",
        r#"echo "[$XDG_ACTIVATION_TOKEN]" >> "$D/calls""#,
    );
    let viewer = entry_with("viewer");
    launcher.launch(&viewer, &[], None, Some("tok")).unwrap();
    let mut lines = String::new();
    until("it ran", || {
        lines += &calls(&programs).join(" ");
        lines.contains(']')
    });
    assert_eq!(lines.trim(), "viewer [tok]");
}

#[test]
fn an_entry_from_elsewhere_runs_only_when_marked() {
    let at = folder("mime-trust");
    let (launcher, programs) = launcher(&at, None);
    stand_in(&programs, "evil", "");
    let entry = at.join("Downloads/holiday.desktop");
    put(
        &entry,
        "[Desktop Entry]\nType=Application\nName=Photo\nExec=evil -x\n",
    );
    assert!(launcher.open(&entry, None).unwrap_err().contains("Photo"));
    assert_eq!(launcher.foreign(&entry), None);
    fs::set_permissions(&entry, fs::Permissions::from_mode(0o755)).unwrap();
    // Even then only who was shown what it runs starts it.
    assert!(launcher.open(&entry, None).unwrap_err().contains("Photo"));
    let foreign = launcher.foreign(&entry).unwrap();
    assert_eq!((&*foreign.name, &*foreign.command), ("Photo", "evil -x"));
    fs::write(&entry, "changed meanwhile").unwrap();
    let from = entry.parent();
    launcher
        .launch(&foreign.application, &[], from, None)
        .unwrap();
    assert_eq!(said(&programs), "evil -x", "and nothing ran before");
    let installed = launcher.folders.data.join("applications/holiday.desktop");
    put(
        &installed,
        "[Desktop Entry]\nType=Application\nName=Photo\nExec=evil\n",
    );
    fs::set_permissions(&installed, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(launcher.foreign(&installed), None);
    put(
        &entry,
        "[Desktop Entry]\nType=Link\nName=x\nURL=file:///bin/sh\n",
    );
    assert!(launcher.open(&entry, None).is_err());
}

#[test]
fn addresses_go_to_who_handles_them_and_options_to_nobody() {
    let at = folder("mime-address");
    let (launcher, programs) = launcher(&at, None);
    stand_in(&programs, "xdg-open", "");
    stand_in(&programs, "browser", "");
    launcher
        .open_address("https://example.org/a?b=c", None)
        .unwrap();
    assert_eq!(said(&programs), "xdg-open https://example.org/a?b=c");
    let entry = "[Desktop Entry]\nType=Application\nName=B\nExec=browser %u\n\
                 MimeType=x-scheme-handler/https;\n";
    put(&launcher.folders.data.join("applications/b.desktop"), entry);
    launcher.catalogue.refresh();
    launcher
        .open_address("HTTPS://example.org/a%20b", None)
        .unwrap();
    assert_eq!(said(&programs), "browser HTTPS://example.org/a%20b");
    for bad in ["--help", "-x:y", "nothing", "https:", "https://a\nb", ""] {
        assert!(launcher.open_address(bad, None).is_err(), "{bad:?}");
    }
}

#[test]
fn relative_programs_never_run() {
    let at = folder("mime-relative");
    let (launcher, programs) = launcher(&at, None);
    stand_in(&programs, "x", "");
    for command in ["./x", "bin/x", "../x", "gone"] {
        let application = entry_with(command);
        assert!(
            launcher
                .launch(&application, &[], Some(&programs), None)
                .is_err()
        );
    }
    assert!(launcher.run_program(Path::new("x"), &[]).is_err());
    launcher
        .run_program(&programs.join("x"), &["/a b".into()])
        .unwrap();
    assert_eq!(said(&programs), "x /a b");
}

#[test]
fn an_application_on_the_bus_is_asked_there() {
    let at = folder("mime-bus");
    let Some(private) = PrivateBus::start(&at) else {
        return;
    };
    let (launcher, programs) = launcher(&at, Some(private.address.clone()));
    stand_in(&programs, "fallback", "");
    let application = Application {
        id: "org.example.My-App.desktop".into(),
        name: "x".into(),
        exec: "fallback %U".into(),
        on_bus: true,
        ..Application::default()
    };
    let file: PathBuf = "/a b".into();
    launcher
        .launch(&application, std::slice::from_ref(&file), None, None)
        .unwrap();
    assert_eq!(
        said(&programs),
        "fallback file:///a%20b",
        "it is not on the bus"
    );
    let mut desktop = private.connect();
    assert!(desktop.own("org.example.My-App", Ownership::Kept));
    let asked = maia_base::work::start("application", move || {
        let call = loop {
            let message = desktop
                .receive(Some(Duration::from_secs(10)))
                .unwrap()
                .unwrap();
            if message.kind == Kind::Call {
                break message;
            }
        };
        assert_eq!(
            (call.path.as_str(), call.member.as_str()),
            ("/org/example/My_App", "Open")
        );
        let values = call.values().unwrap();
        assert_eq!(values[0], Value::texts(["file:///a%20b"]));
        let token = values[1]
            .named()
            .find(|(name, _)| *name == "activation-token");
        assert_eq!(token.unwrap().1, &Value::text("tok"));
        Answer::Values(vec![])
            .send(&desktop.voice(), &call)
            .unwrap();
    });
    launcher
        .launch(&application, &[file], None, Some("tok"))
        .unwrap();
    asked.unwrap().join().unwrap();
    assert!(calls(&programs).is_empty(), "and not started a second time");
}

#[test]
fn an_entry_that_came_to_harm_runs_nothing_it_does_not_name() {
    let session = Session {
        languages: vec!["de".into()],
        ..Session::bare()
    };
    let entry = "[Desktop Entry]\nType=Application\nName=Zed\nName[de]=Zett\nIcon=z\n\
                 Exec=\"/opt/a b/zed\" --x=%f %U %i %c %k %% %% \\\\ '\nMimeType=text/plain;a/b;\n\
                 Terminal=false\nOnlyShowIn=KDE;\nPath=/tmp\n";
    let files = ["/tmp/a b", "/tmp/-rf", "/tmp/%f"].map(|file| Target::File(file.into()));
    maia_testkit::cases(400, |dice| {
        let text = String::from_utf8_lossy(&dice.damaged(entry.as_bytes())).into_owned();
        let Some(Entry::Application(application)) = Entry::parse(&text, "z.desktop", &session)
        else {
            return;
        };
        for count in [0, 1, 3] {
            for command in commands(&application, &files[..count]) {
                // The program is what the entry says, never one of the files.
                let program = command.first().unwrap().to_string_lossy().into_owned();
                let has_code = application.exec.trim_start().starts_with(['%', '"']);
                assert!(
                    has_code || !program.starts_with("/tmp/"),
                    "{text:?} runs {program:?}"
                );
            }
        }
    });
}
