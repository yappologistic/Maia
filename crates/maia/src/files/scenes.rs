//! States of these dialogs and panels for pictures and tests.

use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::meant::Meant;
use maia_config::Command;
use maia_desktop::phone::{Item, Status};
use maia_desktop::send::print::Printers;
use maia_ops::administrator::Errand;
use maia_ops::{Conflict, Phase, Problem, Reason, Task, Transfer};

use super::transfers::Ended;
use crate::app::App;
use crate::panels::Edge;
use crate::scenes::{Scene, go};
use crate::tab::Moment;

/// The scenes by their names.
pub const ALL: &[Scene] = &[
    ("files-jobs", jobs),
    ("files-jobs-over", jobs_over),
    ("files-jobs-none", jobs_none),
    ("files-chip", chip),
    ("files-question", question),
    ("files-question-folder", question_folder),
    ("files-question-photos", question_photos),
    ("files-question-name", question_name),
    ("files-question-waits", question_waits),
    ("files-question-waits-dark", |app| {
        app.desktop_is(true);
        question_waits(app);
    }),
    ("files-administrator", administrator),
    ("files-drag", drag),
    ("files-shelf", shelf),
    ("files-labels", labels),
    ("files-password", password),
    ("files-compress", compress),
    ("files-ask", ask),
    ("files-delete", delete),
    ("files-delete-dark", |app| {
        app.desktop_is(true);
        delete(app);
    }),
    ("files-print", print),
    ("files-phone", phone),
    ("files-phone-wrong", phone_wrong),
    ("files-earlier", earlier),
    ("files-history", history),
    ("files-open-with", open_with),
    ("files-run", run),
    ("files-properties", properties),
    ("files-properties-some", properties_of_some),
    ("files-naming", naming_rules),
    ("files-naming-wrong", naming_wrong),
    ("files-naming-together", naming_together),
    ("files-crop", crop),
    ("files-resize", resize),
    ("files-music", music),
    ("files-compare", compare),
    ("files-compare-side", compare_side),
    ("files-marks", marks),
    ("files-sync", sync),
];

/// How much one of the copies has to do that are caught on their way.
const LARGE: usize = 48 << 20;

/// A folder for what scenes need on the disk, beside what Maia keeps.
fn stage(app: &App, name: &str) -> PathBuf {
    let folder = app.engines.around.state.join("scenes").join(name);
    let _ = std::fs::create_dir_all(&folder);
    folder
}

fn write(path: &Path, bytes: &[u8]) {
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(path, bytes);
}

/// Asks again and again until it is so, for a few seconds at most.
fn until(is: impl Fn() -> bool) {
    for _ in 0..4_000 {
        if is() {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn copy(app: &mut App, from: Vec<PathBuf>, into: &Path) {
    app.start(
        Task::Copy(Transfer {
            otherwise: Conflict::Ask,
            ..Transfer::new(from, into)
        }),
        None,
    );
}

/// Copies `film` and stops halfway. On a busy computer it can be over first: then all is as it
/// was, and it is false.
fn stops_halfway(app: &mut App, film: &Path, into: &Path) -> bool {
    copy(app, vec![film.to_path_buf()], into);
    let Some(it) = app.jobs.running.pop() else {
        return true;
    };
    until(|| it.job.progress().part() > 0.3);
    it.job.pause();
    until(|| matches!(it.job.progress().phase, Phase::Paused | Phase::Finished));
    let is_over = it.job.progress().phase == Phase::Finished;
    if is_over {
        let _ = std::fs::remove_file(into.join(film.file_name().unwrap_or_default()));
    } else {
        app.jobs.running.push(it);
    }
    !is_over
}

/// One copy stopped halfway, and others that wait for it.
fn some(app: &mut App) {
    go(app, "Documents");
    let folder = stage(app, "jobs");
    let film = folder.join("Autumn by the lake.mkv");
    write(&film, &vec![7; LARGE]);
    let into = folder.join("Backup");
    let _ = std::fs::create_dir_all(&into);
    // Copied where the original is, it would be there before anybody sees it.
    app.engines.ops.never_share();
    let _ = (0..20).any(|_| stops_halfway(app, &film, &into));
    for name in ["Invoices 2025", "Recordings of the choir, unedited"] {
        let path = folder.join(name);
        write(&path.join("one.wav"), &[1; 9_000]);
        copy(app, vec![path], &into);
    }
    for it in &app.jobs.running {
        let is_there = |phase: Phase| !matches!(phase, Phase::Working);
        until(|| is_there(it.job.progress().phase));
    }
    std::thread::sleep(super::transfers::SEEN_AFTER);
}

pub fn jobs(app: &mut App) {
    some(app);
    app.open_transfers();
}

pub fn chip(app: &mut App) {
    some(app);
}

pub fn jobs_none(app: &mut App) {
    go(app, "Documents");
    app.open_transfers();
}

/// What went wrong, and what can be done about it.
pub fn jobs_over(app: &mut App) {
    go(app, "Documents");
    let film = Task::Move(Transfer::new(
        vec!["/data/Harbour.mkv".into()],
        "/media/Red",
    ));
    app.files.transfers.ended.push_back(Ended {
        id: 90,
        label: film.label(),
        cancelled: false,
        problems: Vec::new(),
        remarks: Vec::new(),
        more: 0,
        again: None,
        refused: None,
    });
    let paths: Vec<PathBuf> = ["hosts", "fstab", "passwd"]
        .map(|name| Path::new("/etc").join(name))
        .to_vec();
    let task = Task::Copy(Transfer::new(paths.clone(), "/opt/tools"));
    let problem = |path: &PathBuf| Problem {
        path: path.clone(),
        item: path.clone(),
        text: "you may not write there".into(),
        reason: Reason::Denied,
    };
    app.files.transfers.ended.push_front(Ended {
        id: 91,
        label: task.label(),
        cancelled: false,
        problems: paths.iter().map(problem).collect(),
        remarks: Vec::new(),
        more: 0,
        again: Some(task),
        refused: Some(Errand::Copy(paths, "/opt/tools".into())),
    });
    app.open_transfers();
}

fn asked(app: &mut App, folders: bool) {
    go(app, "Documents");
    let folder = stage(app, "question");
    let names = ["Garden plan.pdf", "Letter to the council.txt", "Seeds.csv"];
    let into = folder.join("Allotment");
    for (at, name) in names.iter().enumerate() {
        let (from, there) = (folder.join(name), into.join(name));
        if folders {
            write(&from.join("a"), b"new");
            write(&there.join("a"), b"old");
        } else {
            write(&there, &vec![1; 1_200 + at]);
            write(&from, &vec![1; 4_800 + at]);
        }
    }
    let from = names.iter().map(|name| folder.join(name)).collect();
    copy(app, from, &into);
    asks(app);
}

/// Waits until a job has its question.
fn asks(app: &mut App) {
    let asks = |app: &App| {
        let first = app.jobs.running.first();
        first.is_some_and(|it| matches!(it.job.progress().phase, Phase::Asking(_)))
    };
    until(|| asks(app));
}

pub fn question(app: &mut App) {
    asked(app, false);
    app.poll_jobs(false);
}

/// Two photos of one name.
pub fn question_photos(app: &mut App) {
    go(app, "Documents");
    let folder = stage(app, "photos");
    let (from, into) = (folder.join("Beach.jpg"), folder.join("Album"));
    write(
        &from,
        include_bytes!("../../../maia-media/samples/camera.jpg"),
    );
    write(
        &into.join("Beach.jpg"),
        include_bytes!("../../../maia-media/samples/progressive.jpg"),
    );
    copy(app, vec![from], &into);
    asks(app);
}

pub fn question_folder(app: &mut App) {
    asked(app, true);
    app.poll_jobs(false);
}

/// What is said of a question while the person writes. Nobody does in a picture, and the question
/// would open, so the job is gone by then.
fn question_waits(app: &mut App) {
    asked(app, false);
    app.poll_jobs(true);
    app.jobs.running.clear();
}

pub fn question_name(app: &mut App) {
    question(app);
    app.name_clash(true);
}

pub fn administrator(app: &mut App) {
    go(app, "Documents");
    let paths = ["hosts", "fstab"].map(|name| Path::new("/etc").join(name));
    app.ask_administrator(Errand::Delete(Meant::all(paths)));
}

/// Two files over a folder of the sidebar, as the right button carries them.
pub fn drag(app: &mut App) {
    go(app, "Documents");
    let home = app.engines.around.folders.home.clone();
    let paths = ["album.pdf", "letter.txt"].map(|name| home.join("Documents").join(name));
    app.show_carry(&paths, [120.0, 192.0], home.join("Music"));
}

pub fn shelf(app: &mut App) {
    go(app, "Documents");
    let home = app.engines.around.folders.home.clone();
    let names = ["letter.txt", "stock.csv", "notes.zip"];
    let mut paths: Vec<PathBuf> = names.map(|name| home.join("Documents").join(name)).into();
    paths.push(home.join("Music"));
    app.put_on_shelf(paths);
}

pub fn labels(app: &mut App) {
    go(app, "Documents");
    app.saved.tags = vec!["garden".into(), "taxes 2025".into()];
    let tab = app.tab_mut();
    let view = std::sync::Arc::clone(&tab.view);
    tab.choice.add(&view, 0..2);
    app.open_labels();
}

pub fn password(app: &mut App) {
    go(app, "Documents");
    let archive = app.tab().path.join("notes.zip");
    let after = super::After::Look(app.tab().id);
    app.ask_password(archive, true, after);
}

pub fn compress(app: &mut App) {
    go(app, "Documents");
    let folder = app.tab().path.clone();
    let paths = ["album.pdf", "letter.txt"].map(|name| folder.join(name));
    app.open_compress(paths.into(), folder, maia_ops::archive::Format::Zip);
}

/// Something is put into an archive that has a file of that name.
pub fn ask(app: &mut App) {
    go(app, "Documents");
    let folder = app.tab().path.clone();
    let paths = ["album.pdf", "letter.txt"].map(|name| folder.join(name));
    let ask = crate::ask::Ask::new(
        &maia_ui::icons::ARCHIVE,
        "2 names are in the archive already",
        "Keep Both gives what comes a free name. Either way the archive as it is now goes to the \
         trash, where Undo finds it.",
    );
    app.show(
        ask.about(paths.into())
            .answer("Replace", |_, _| {})
            .answer("Keep Both", |_, _| {}),
    );
}

/// Whether a file is deleted for good.
fn delete(app: &mut App) {
    go(app, "Documents");
    let file = app.tab().path.join("letter.txt");
    app.ask_delete(vec![file]);
    app.settle();
}

/// The folder with a few files in it that scenes share, in front.
fn samples(app: &mut App) -> PathBuf {
    let folder = stage(app, "samples");
    show(app, folder.clone());
    folder
}

fn show(app: &mut App, folder: PathBuf) {
    let id = app.panels.active();
    app.go(id, Moment::new(folder));
    app.settle();
}

/// Chooses the first `count` things that are listed.
fn choose(app: &mut App, count: usize) {
    let tab = app.tab_mut();
    let view = std::sync::Arc::clone(&tab.view);
    tab.choice.clear();
    tab.choice.add(&view, 0..count);
}

/// Has `command` done once the window is there.
fn then(app: &mut App, command: Command) {
    app.later(|| (), move |app, (), tx| app.run(command, tx));
}

pub fn print(app: &mut App) {
    go(app, "Documents");
    let folder = app.tab().path.clone();
    let printers = Printers {
        names: vec!["Hall".into(), "Office, second floor".into()],
        default: Some(1),
    };
    app.show_print(vec![folder.join("letter.txt")], Some(printers));
}

fn sent(app: &mut App, address: Option<Result<String, String>>) {
    go(app, "Documents");
    let folder = app.tab().path.clone();
    let items = ["album.pdf", "letter.txt"].map(|name| Item {
        path: folder.join(name),
        folder: false,
        size: 48_200,
    });
    app.show_phone(items.into(), None);
    let status = Status {
        taken: if address.as_ref().is_some_and(Result::is_ok) {
            vec![(std::net::Ipv4Addr::new(192, 0, 2, 9).into(), 1)]
        } else {
            Vec::new()
        },
        address,
        ..Status::default()
    };
    app.phone_says(status, Duration::from_secs(287));
}

pub fn phone(app: &mut App) {
    sent(app, Some(Ok("http://192.0.2.7:40123/k3y/".into())));
}

pub fn phone_wrong(app: &mut App) {
    sent(app, Some(Err("This computer is in no network".into())));
}

pub fn earlier(app: &mut App) {
    go(app, "Documents");
    let folder = app.tab().path.clone();
    app.note_copied(&[folder.join("letter.txt")], true);
    app.note_copied(
        &["album.pdf", "stock.csv"].map(|name| folder.join(name)),
        false,
    );
    app.show_earlier();
}

pub fn history(app: &mut App) {
    let folder = samples(app);
    for name in ["Plans", "Letters", "Seeds"] {
        drop(std::fs::remove_dir(folder.join(name)));
        app.start(Task::NewFolder(folder.clone(), name.into()), None);
        until(|| {
            let running = &app.jobs.running;
            running
                .iter()
                .all(|it| it.job.progress().phase == Phase::Finished)
        });
        app.poll_jobs(false);
    }
    app.show_history();
}

pub fn open_with(app: &mut App) {
    go(app, "Documents");
    choose(app, 1);
    then(app, Command::OpenWith);
}

pub fn run(app: &mut App) {
    go(app, "Documents");
    let program = app.tab().path.join("backup.sh");
    app.ask_run(&program);
}

pub fn properties(app: &mut App) {
    go(app, "Documents");
    app.properties_of(vec![app.tab().path.join("letter.txt")]);
}

pub fn properties_of_some(app: &mut App) {
    go(app, "");
    let paths = app.tab().paths(app.tab().view.items.clone());
    app.properties_of(paths);
}

pub fn naming_rules(app: &mut App) {
    go(app, "Pictures");
    choose(app, 6);
    app.later(
        || (),
        |app, (), tx| {
            app.rename_by_rules(tx);
            super::naming::ruled(app, "Harbour ##", "", "");
        },
    );
}

pub fn naming_wrong(app: &mut App) {
    go(app, "Pictures");
    choose(app, 6);
    app.later(
        || (),
        |app, (), tx| {
            app.rename_by_rules(tx);
            super::naming::ruled(app, "Harbour", "", "");
        },
    );
}

pub fn naming_together(app: &mut App) {
    go(app, "Pictures");
    choose(app, 6);
    then(app, Command::Rename);
}

pub fn crop(app: &mut App) {
    go(app, "Pictures");
    choose(app, 1);
    app.crop_picture();
    super::pictures::crop::cut(app);
}

pub fn resize(app: &mut App) {
    go(app, "Pictures");
    choose(app, 1);
    then(app, Command::ResizeCustom);
}

pub fn music(app: &mut App) {
    go(app, "Music");
    choose(app, 1);
    app.edit_music();
}

const BEFORE: &str = "# Garden\n\nBeans by the wall\nTomatoes in the glass house\nNothing under \
                      the oak\nWater twice a week\nCompost in March\n";
const AFTER: &str = "# Garden\n\nBeans by the wall\nTomatoes and basil in the glass house\nWater \
                     twice a week, in the evening when the sun is behind the house and the \
                     stones are cool\nCompost in March\nNew gloves\n";

fn differs(app: &mut App, side: bool) {
    let folder = stage(app, "differs");
    write(&folder.join("garden 2024.md"), BEFORE.as_bytes());
    write(&folder.join("garden 2025.md"), AFTER.as_bytes());
    show(app, folder);
    choose(app, 2);
    app.settings.diff_side = side;
    app.compare_files();
}

pub fn compare(app: &mut App) {
    differs(app, false);
}

pub fn compare_side(app: &mut App) {
    differs(app, true);
}

/// Two panels with folders that are almost alike.
fn sides(app: &mut App) {
    let folder = stage(app, "sides");
    let (here, there) = (folder.join("Garden"), folder.join("Garden on Red"));
    for name in ["Beds.txt", "Seeds.csv", "Plans/shed.txt"] {
        write(&there.join(name), b"as it was");
        write(&here.join(name), b"as it was");
    }
    write(&there.join("Old list.txt"), b"a list");
    write(&there.join("Seeds.csv"), b"before");
    let day = std::time::SystemTime::now() - Duration::from_hours(25);
    let mut file = std::fs::File::options();
    file.write(true);
    let _ = file
        .open(there.join("Seeds.csv"))
        .and_then(|it| it.set_modified(day));
    for name in ["Harbour.jpg", "Letter.txt", "Plans/pond.txt"] {
        write(&here.join(name), &vec![1; 40_000]);
    }
    show(app, here);
    let id = app.panels.active();
    app.split(id, Moment::new(there), Edge::Right);
    app.settle();
    app.panels.focus(id);
}

pub fn marks(app: &mut App) {
    sides(app);
    app.compare_panels();
}

pub fn sync(app: &mut App) {
    sides(app);
    app.sync_panels();
}
