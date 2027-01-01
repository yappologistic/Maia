use super::made::Since;
use super::*;
use maia_fs::facts::Nothing;
use maia_fs::listing::{About, Builder};
use maia_fs::look::SortKey;
use maia_testkit::TempFolder;
use std::fs;

mod written;

struct Bench {
    dir: TempFolder,
    rules: Rules,
    shop: Workshop,
}

impl Bench {
    fn new(files: &[&str]) -> Self {
        let dir = TempFolder::new();
        maia_testkit::fill(dir.path(), files);
        let rules = Rules {
            show_hidden: false,
            show_system: false,
            folders: Folders::First,
            other_disks: true,
            pinned: Arc::default(),
            recent: Arc::default(),
            pick: None,
            facts: Arc::new(Nothing),
            tags: Arc::new(Tags::new(Wake::none())),
            trash: Trash::at(&dir.path().join("trash"), &[]),
            skip: Arc::new(|_, _| false),
        };
        let shop = Workshop {
            pool: Arc::new(Pool::new("test", 2)),
            wake: Wake::none(),
        };
        Self { dir, rules, shop }
    }

    fn path(&self, below: &str) -> PathBuf {
        self.dir.path().join(below)
    }

    fn tab(&self) -> Tab {
        let read: ReadArchive = Arc::new(|path| {
            let archive = path.ancestors().find(|part| part.extension().is_some())?;
            let mut batch = Builder::top();
            batch.item(b"inside", &About::made_up(false, 1, None));
            archive
                .is_file()
                .then(|| Ok((archive.to_owned(), batch.finish())))
        });
        let mut tab = Tab::new(1, ViewSettings::default(), &self.shop.wake, read);
        self.go(&mut tab, "");
        tab
    }

    fn go(&self, tab: &mut Tab, below: &str) {
        tab.go(Moment::new(self.path(below)), None, &self.rules, &self.shop);
        self.settle(tab);
    }

    fn settle(&self, tab: &mut Tab) {
        let start = Instant::now();
        loop {
            tab.poll(&self.rules, &self.shop);
            if !tab.is_busy() && tab.building.is_none() && !tab.stale && !tab.late {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "it never came to rest"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn listed(tab: &Tab) -> Vec<String> {
    let name = |id: &u32| tab.item(*id).unwrap().text().into_owned();
    tab.view.items.iter().map(name).collect()
}

fn chosen(tab: &Tab) -> Vec<String> {
    let name = |path: PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
    tab.targets().into_iter().map(name).collect()
}

#[test]
fn what_was_chosen_is_chosen_again_on_the_way_back() {
    let bench = Bench::new(&["a.txt", "b.txt", "sub/c.txt"]);
    let mut tab = bench.tab();
    assert_eq!(listed(&tab), ["sub", "a.txt", "b.txt"]);
    tab.choose_path(&bench.path("b.txt"));
    tab.scroll = 40.0;
    bench.go(&mut tab, "sub");
    assert_eq!(
        (listed(&tab), chosen(&tab)),
        (vec!["c.txt".to_owned()], vec![])
    );
    let back = tab.past.back(tab.moment(), 1).unwrap();
    tab.arrive(back, None, &bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert_eq!(
        (chosen(&tab), tab.glance),
        (vec!["b.txt".to_owned()], Some(Glance::To(40.0)))
    );
}

/// The drives come from elsewhere, so a tab waits for them as for a disk that answers late.
fn sets_out(bench: &Bench, tab: &mut Tab) {
    let drives = Moment::new(place::COMPUTER.into());
    tab.go(drives, None, &bench.rules, &bench.shop);
    tab.poll(&bench.rules, &bench.shop);
}

#[test]
fn the_last_list_goes_out_of_sight_on_a_long_way() {
    let bench = Bench::new(&["a", "b"]);
    let mut tab = bench.tab();
    tab.choose_path(&bench.path("b"));
    sets_out(&bench, &mut tab);
    assert_eq!((listed(&tab).len(), tab.is_here()), (2, false));
    let soon = tab.due_in().unwrap();
    assert!(soon <= Duration::from_millis(250));
    std::thread::sleep(soon);
    assert!(tab.poll(&bench.rules, &bench.shop), "it is to be drawn");
    assert!(tab.view.items.is_empty() && tab.is_here() && tab.is_busy());
    assert_eq!(tab.due_in(), None);
    let mut drives = Builder::top();
    drives.item(b"Disk", &About::made_up(true, 0, None));
    tab.put(drives.finish());
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["Disk"]);
    assert_eq!(tab.first(), tab.view.items.first().copied());
}

#[test]
fn a_folder_is_there_in_the_frame_after_the_press() {
    let bench = Bench::new(&["a", "sub/c"]);
    let mut tab = bench.tab();
    let goes = |tab: &mut Tab, below: &str| {
        let to = Moment::new(bench.path(below));
        tab.go(to, None, &bench.rules, &bench.shop);
        tab.poll(&bench.rules, &bench.shop);
        tab.is_here()
    };
    // A computer that has a lot to do may take longer, and hardly every time. Without the wait for it
    // no folder is ever there.
    let begun = Instant::now();
    while !(goes(&mut tab, "sub") && goes(&mut tab, "")) {
        assert!(begun.elapsed() < Duration::from_secs(20), "it never is");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_place_that_was_left_before_it_was_read_is_come_back_to_as_it_was() {
    let bench = Bench::new(&["a", "b", "sub/c"]);
    let mut tab = bench.tab();
    tab.choose_path(&bench.path("b"));
    tab.scroll = 40.0;
    bench.go(&mut tab, "sub");
    let (rules, shop) = (&bench.rules, &bench.shop);
    let back = tab.past.back(tab.moment(), 1).unwrap();
    // On to the drives before any of it is there, soon and after a while.
    for wait in [0, 300] {
        tab.arrive(back.clone(), None, rules, shop);
        std::thread::sleep(Duration::from_millis(wait));
        if wait > 0 {
            tab.leave_behind();
        }
        let left = tab.moment();
        assert_eq!((left.cursor, left.scroll), (Some(bench.path("b")), 40.0));
    }
}

#[test]
fn a_long_list_is_not_empty_before_it_is_worked_out() {
    let names: Vec<String> = (0..=AT_ONCE).map(|at| format!("many/{at}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let bench = Bench::new(&names);
    let mut tab = bench.tab();
    sets_out(&bench, &mut tab);
    std::thread::sleep(Duration::from_millis(250));
    tab.poll(&bench.rules, &bench.shop);
    let many = Moment::new(bench.path("many"));
    tab.go(many, None, &bench.rules, &bench.shop);
    while tab.view.items.is_empty() {
        assert!(tab.is_busy());
        tab.poll(&bench.rules, &bench.shop);
    }
    assert_eq!(tab.view.all.files, AT_ONCE as usize + 1);
}

#[test]
fn a_long_list_that_takes_its_time_comes_back_where_it_was_left() {
    let names: Vec<String> = (0..=AT_ONCE).map(|at| format!("many/{at}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let bench = Bench::new(&names);
    let mut tab = bench.tab();
    let left = Moment {
        scroll: 500.0,
        ..Moment::new(bench.path("many"))
    };
    tab.go(left, None, &bench.rules, &bench.shop);
    while tab.coming.is_none() {
        tab.way = Some(Instant::now());
        tab.poll(&bench.rules, &bench.shop);
    }
    // It is read, and the list before it goes while the new one is still being worked out.
    tab.way = Instant::now().checked_sub(Duration::from_secs(1));
    assert!(tab.leave_behind());
    bench.settle(&mut tab);
    assert_eq!(tab.view.all.files, AT_ONCE as usize + 1);
    assert_eq!(tab.glance, Some(Glance::To(500.0)));
}

#[test]
fn a_place_is_left_as_what_it_is_though_nothing_of_it_was_read() {
    let bench = Bench::new(&["a", "in/b"]);
    let mut tab = bench.tab();
    tab.flip_flat(&bench.rules, &bench.shop);
    tab.choose_path(&bench.path("in/b"));
    let left = tab.moment();
    assert_eq!((left.flat, left.cursor), (true, Some(bench.path("in/b"))));
}

#[test]
fn reading_again_keeps_what_is_chosen_and_drops_what_is_gone() {
    let bench = Bench::new(&["a", "b", "c"]);
    let mut tab = bench.tab();
    for name in ["a", "c"] {
        let id = tab.listing.find([bench.path(name).as_path()])[0];
        tab.choice.toggle(id);
    }
    fs::remove_file(bench.path("c")).unwrap();
    fs::write(bench.path("0"), "").unwrap();
    tab.changed(&bench.path(""), &bench.rules, &bench.shop);
    // Until the folder is read, the list stays as it was.
    assert_eq!(listed(&tab), ["a", "b", "c"]);
    bench.settle(&mut tab);
    assert_eq!(
        (listed(&tab), chosen(&tab)),
        (
            vec!["0".into(), "a".into(), "b".into()],
            vec!["a".to_owned()]
        )
    );
}

#[test]
fn a_change_does_not_cut_short_what_is_being_read() {
    let bench = Bench::new(&["a"]);
    let mut tab = bench.tab();
    tab.read(&bench.rules, &bench.shop);
    std::thread::sleep(Duration::from_millis(20));
    fs::write(bench.path("b"), "").unwrap();
    tab.changed(&bench.path(""), &bench.rules, &bench.shop);
    // Begun anew with every change, it would never end in a folder that goes on changing.
    let Reading::Gather(gather) = &tab.reading else {
        panic!("it is no longer read");
    };
    assert!(gather.age() >= Duration::from_millis(20), "begun anew");
    // What came meanwhile is looked for without another word of the system.
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["a", "b"]);
    assert!(tab.due_in().is_none());
}

#[test]
fn a_folder_that_takes_long_to_read_rests_in_between() {
    let bench = Bench::new(&["a"]);
    let mut tab = bench.tab();
    tab.rests = Some(Instant::now() + Duration::from_millis(80));
    fs::write(bench.path("b"), "").unwrap();
    tab.changed(&bench.path(""), &bench.rules, &bench.shop);
    assert!(matches!(tab.reading, Reading::Done), "not at once");
    let due = tab.due_in().unwrap();
    assert!(due > Duration::ZERO && due <= Duration::from_millis(80));
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["a", "b"]);
    // The person does not wait for that.
    tab.rests = Some(Instant::now() + LONGEST);
    tab.read(&bench.rules, &bench.shop);
    assert!(tab.is_busy() && tab.rests.is_none());
}

#[test]
fn what_is_chosen_while_a_folder_is_read_again_stays_chosen() {
    let bench = Bench::new(&["a", "b", "c"]);
    let mut tab = bench.tab();
    tab.choose_path(&bench.path("a"));
    tab.read(&bench.rules, &bench.shop);
    // The person goes on meanwhile.
    tab.choose_path(&bench.path("b"));
    (tab.glance, tab.scroll) = (None, 40.0);
    bench.settle(&mut tab);
    assert_eq!(chosen(&tab), ["b"]);
    assert_eq!(tab.glance, Some(Glance::To(40.0)));
}

/// Windows takes two steps to put a new version in the place of a file.
#[test]
fn what_is_written_anew_stays_chosen_though_a_list_did_not_have_it() {
    let bench = Bench::new(&["a", "b", "c"]);
    let (a, aside) = (bench.path("a"), bench.path(".aside"));
    for goes_on in [false, true] {
        let mut tab = bench.tab();
        tab.choose_path(&a);
        let held = tab.held();
        tab.stay_chosen(1, std::slice::from_ref(&a), &held);
        fs::rename(&a, &aside).unwrap();
        tab.read(&bench.rules, &bench.shop);
        bench.settle(&mut tab);
        assert_eq!(chosen(&tab), [""; 0]);
        if goes_on {
            tab.choose_path(&bench.path("b"));
        }
        fs::rename(&aside, &a).unwrap();
        tab.read(&bench.rules, &bench.shop);
        bench.settle(&mut tab);
        assert_eq!(chosen(&tab), [if goes_on { "b" } else { "a" }]);
    }
}

#[test]
fn one_job_does_not_end_the_wait_for_another() {
    let bench = Bench::new(&["a", "b"]);
    let mut tab = bench.tab();
    for (job, name) in [(1, "a"), (2, "b")] {
        let path = bench.path(name);
        tab.choose_path(&path);
        tab.stay_chosen(job, &[path], &tab.held());
    }
    let waits_for = |tab: &Tab| match tab.awaited.as_ref().unwrap().since {
        Since::Job(job) => Some(job),
        Since::Then(_) => None,
    };
    tab.written_anew(1);
    assert_eq!(waits_for(&tab), Some(2));
    tab.written_anew(2);
    assert_eq!(waits_for(&tab), None);
}

/// Or else the next Delete would be about it.
#[test]
fn what_the_person_let_go_of_is_not_chosen_again_when_it_is_written_anew() {
    let bench = Bench::new(&["a", "b", "c", "sub/d"]);
    let (a, aside) = (bench.path("a"), bench.path(".aside"));
    let read = |tab: &mut Tab| {
        tab.read(&bench.rules, &bench.shop);
        bench.settle(tab);
    };
    let written = [a.clone(), bench.path("b")];
    for (chosen_first, does, left) in [
        (1, "lets go of all", vec![]),
        (2, "keeps one", vec!["b".to_owned()]),
        (1, "chooses another and lets go of it", vec![]),
        (1, "goes elsewhere and back", vec![]),
    ] {
        let mut tab = bench.tab();
        let first = written[..chosen_first].iter().map(PathBuf::as_path);
        let first = tab.listing.find(first);
        tab.choice.put_back(first, None);
        let held = tab.held();
        tab.stay_chosen(1, &written, &held);
        match does {
            "lets go of all" => tab.choice.clear(),
            "keeps one" => tab.choose_path(&written[1]),
            _ => {}
        }
        fs::rename(&a, &aside).unwrap();
        read(&mut tab);
        if does == "chooses another and lets go of it" {
            tab.choose_path(&bench.path("c"));
            tab.choice.clear();
        }
        if does == "goes elsewhere and back" {
            bench.go(&mut tab, "sub");
            let back = tab.past.back(tab.moment(), 1).unwrap();
            tab.arrive(back, None, &bench.rules, &bench.shop);
            bench.settle(&mut tab);
        }
        tab.written_anew(1);
        fs::rename(&aside, &a).unwrap();
        read(&mut tab);
        assert_eq!(chosen(&tab), left, "{does}");
    }
}

#[test]
fn a_new_order_is_followed_though_the_folder_is_read_again() {
    let bench = Bench::new(&["a", "b", "c"]);
    let mut tab = bench.tab();
    tab.choose_path(&bench.path("a"));
    tab.sort_by(SortKey::Size, None);
    tab.read(&bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert_eq!(tab.glance, Some(Glance::Ordered));
}

#[test]
fn what_is_chosen_in_a_tree_that_is_read_again_stays_chosen() {
    let bench = Bench::new(&["a/x/deep", "b"]);
    let mut tab = bench.tab();
    tab.settings.zoom = 0.1;
    for folder in ["a", "a/x"] {
        tab.unfold(&bench.path(folder), true);
        bench.settle(&mut tab);
    }
    tab.choose_path(&bench.path("a/x/deep"));
    assert_eq!(chosen(&tab), ["deep"]);
    tab.changed(&bench.path(""), &bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["a", "x", "deep", "b"]);
    assert_eq!(chosen(&tab), ["deep"]);
}

#[test]
fn a_tree_goes_on_when_a_folder_that_is_open_in_it_went() {
    let bench = Bench::new(&["a/x", "b/in", "c"]);
    let mut tab = bench.tab();
    tab.settings.zoom = 0.1;
    for folder in ["a", "b"] {
        tab.unfold(&bench.path(folder), true);
        bench.settle(&mut tab);
    }
    tab.choose_path(&bench.path("a/x"));
    fs::remove_dir_all(bench.path("b")).unwrap();
    tab.changed(&bench.path(""), &bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["a", "x", "c"]);
    assert_eq!(chosen(&tab), ["x"]);
}

#[test]
fn what_was_removed_leaves_at_once() {
    let bench = Bench::new(&["a", "b/in", "c"]);
    let mut tab = bench.tab();
    tab.choose_path(&bench.path("b"));
    tab.forget(&[bench.path("b")]);
    tab.poll(&bench.rules, &bench.shop);
    assert_eq!(listed(&tab), ["a", "c"]);
    assert!(
        tab.targets().is_empty(),
        "nothing may be done to what cannot be seen"
    );
}

#[test]
fn a_filter_hides_and_never_leaves_hidden_items_chosen() {
    let bench = Bench::new(&["apple", "pear", ".secret"]);
    let mut tab = bench.tab();
    tab.choice.add(&tab.view.clone(), 0..2);
    tab.set_filter("app");
    bench.settle(&mut tab);
    assert_eq!(
        (listed(&tab), chosen(&tab)),
        (vec!["apple".to_owned()], vec!["apple".to_owned()])
    );
    tab.set_filter("");
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["apple", "pear"]);
}

#[test]
fn a_tree_opens_folders_in_place() {
    let bench = Bench::new(&["a/x/deep", "a/y", "b"]);
    let mut tab = bench.tab();
    tab.settings.zoom = 0.1;
    tab.choose_path(&bench.path("b"));
    tab.unfold(&bench.path("a"), true);
    bench.settle(&mut tab);
    assert_eq!(
        (listed(&tab), chosen(&tab)),
        (
            ["a", "x", "y", "b"].map(String::from).to_vec(),
            vec!["b".to_owned()]
        )
    );
    tab.unfold(&bench.path("a/x"), true);
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["a", "x", "deep", "y", "b"]);
    fs::write(bench.path("a/z"), "").unwrap();
    tab.changed(&bench.path("a"), &bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["a", "x", "deep", "y", "z", "b"]);
    assert_eq!(chosen(&tab), ["b"]);
    tab.fold_all(&bench.path("a"));
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["a", "b"]);
}

#[test]
fn every_file_below_is_listed_when_flat() {
    let bench = Bench::new(&["a/x/deep", "a/y", "b"]);
    let mut tab = bench.tab();
    tab.set_flat(true, &bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["b", "deep", "y"]);
    tab.choose_path(&bench.path("a/x/deep"));
    tab.set_flat(false, &bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["a", "b"]);
    assert_eq!(tab.targets(), [] as [PathBuf; 0]);
}

#[test]
fn a_smart_folder_lists_what_it_looks_for() {
    let bench = Bench::new(&["a/report.txt", "b/report old.txt", "other"]);
    let mut tab = bench.tab();
    let smart = SmartFolder {
        name: "Reports".into(),
        root: bench.path(""),
        query: "report".into(),
        ..SmartFolder::default()
    };
    tab.go(Moment::found(smart), None, &bench.rules, &bench.shop);
    bench.settle(&mut tab);
    let mut found = listed(&tab);
    found.sort();
    assert_eq!(
        (found, tab.title()),
        (
            vec!["report old.txt".into(), "report.txt".into()],
            "Reports".to_owned()
        )
    );
}

#[test]
fn trouble_is_told_apart() {
    let bench = Bench::new(&["pack.zip", "locked/x"]);
    let mut tab = bench.tab();
    bench.go(&mut tab, "nowhere");
    assert_eq!(tab.trouble, Some(Trouble::Gone));
    bench.go(&mut tab, "pack.zip/folder");
    assert_eq!(
        (&tab.trouble, listed(&tab)),
        (&None, vec!["inside".to_owned()])
    );
    assert_eq!(tab.archive, Some(bench.path("pack.zip")));
    assert!(!tab.is_real());
    bench.go(&mut tab, "");
    assert!(tab.is_real() && tab.trouble.is_none());
}

/// It is written anew more than once, and the second time while what came of the first is read.
#[test]
fn an_archive_that_changes_while_it_is_read_is_read_once_more() {
    let bench = Bench::new(&["pack.zip"]);
    let mut tab = bench.tab();
    bench.go(&mut tab, "pack.zip/folder");
    tab.read(&bench.rules, &bench.shop);
    assert!(tab.is_busy() && !tab.is_real() && !tab.is_coming_in());
    assert!(tab.watched().any(|path| *path == bench.path("pack.zip")));
    tab.changed(bench.dir.path(), &bench.rules, &bench.shop);
    assert!(tab.late, "that is not forgotten");
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["inside"]);
    // A folder that takes its place is one on the disk.
    fs::remove_file(bench.path("pack.zip")).unwrap();
    fs::create_dir_all(bench.path("pack.zip/folder/real")).unwrap();
    tab.changed(bench.dir.path(), &bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert!(tab.is_real(), "{:?}", tab.archive);
    assert_eq!(listed(&tab), ["real"]);
}

#[test]
fn a_folders_own_view_does_not_follow_to_other_folders() {
    let bench = Bench::new(&["a/x", "b/y"]);
    let mut tab = bench.tab();
    tab.settings.zoom = 0.3;
    let own = ViewSettings {
        zoom: 1.0,
        ..ViewSettings::default()
    };
    let saved = Some((own, Some(SaveScope::ThisFolder)));
    tab.go(
        Moment::new(bench.path("a")),
        saved,
        &bench.rules,
        &bench.shop,
    );
    assert_eq!(
        (tab.settings.zoom, tab.scope),
        (1.0, Some(SaveScope::ThisFolder))
    );
    bench.go(&mut tab, "b");
    assert_eq!((tab.settings.zoom, tab.scope), (0.3, None));
}

#[test]
fn a_long_list_is_worked_out_away_from_the_window() {
    let bench = Bench::new(&[]);
    for n in 0..=AT_ONCE {
        fs::write(bench.path(&format!("{n}")), "").unwrap();
    }
    let mut tab = bench.tab();
    assert_eq!(tab.view.items.len(), AT_ONCE as usize + 1);
    tab.set_filter("4000");
    assert_eq!(tab.found(), None, "the list is of no filter yet");
    tab.poll(&bench.rules, &bench.shop);
    assert!(tab.building.is_some(), "the window does not wait for it");
    bench.settle(&mut tab);
    assert_eq!(listed(&tab), ["4000"]);
    assert_eq!(tab.found(), tab.view.items.first().copied());
}

#[test]
fn columns_stay_through_the_view_of_a_folder() {
    let bench = Bench::new(&["a/x", "b/y"]);
    let wear = |tab: &mut Tab, view: ViewSettings| {
        let saved = Some((view, Some(SaveScope::ThisFolder)));
        let to = Moment::new(bench.path("a"));
        tab.go(to, saved, &bench.rules, &bench.shop);
    };
    let sorted = ViewSettings {
        sort: SortKey::Modified,
        ..ViewSettings::default()
    };
    let mut tab = bench.tab();
    tab.settings.column_view = true;
    wear(&mut tab, sorted.clone());
    assert!(tab.settings.column_view);
    assert_eq!(tab.settings.sort, SortKey::Modified);
    bench.go(&mut tab, "b");
    assert!(tab.settings.column_view);
    assert_eq!(tab.settings.sort, SortKey::Name, "the view of before");

    let mut tab = bench.tab();
    tab.settings.stack_view = true;
    wear(&mut tab, sorted);
    assert!(tab.settings.stack_view);
    let columns = ViewSettings {
        column_view: true,
        ..ViewSettings::default()
    };
    wear(&mut tab, columns.clone());
    assert!(tab.settings.column_view && !tab.settings.stack_view);

    // Columns that are the folder's own are left with it.
    let mut tab = bench.tab();
    wear(&mut tab, columns);
    assert!(tab.settings.column_view);
    bench.go(&mut tab, "b");
    assert!(!tab.settings.column_view);
}

#[test]
fn a_long_list_stands_for_the_files_it_shows_until_the_next_is_there() {
    let bench = Bench::new(&[]);
    for n in 0..AT_ONCE + 50 {
        fs::write(bench.path(&format!("{n:05}")), "").unwrap();
    }
    let mut tab = bench.tab();
    let before = listed(&tab);
    tab.choose_path(&bench.path("02000"));
    // Without the ones that were read first all the others have other numbers.
    for id in 0..40 {
        fs::remove_file(tab.path_of(id).unwrap()).unwrap();
    }
    let version = tab.version;
    tab.read(&bench.rules, &bench.shop);
    let start = Instant::now();
    while tab.version == version {
        tab.poll(&bench.rules, &bench.shop);
        if tab.version == version {
            assert_eq!(listed(&tab), before);
            assert_eq!(chosen(&tab), ["02000"]);
        }
        assert!(start.elapsed() < Duration::from_secs(10), "it never came");
        std::thread::yield_now();
    }
    bench.settle(&mut tab);
    let after = listed(&tab);
    assert_eq!(after.len(), before.len() - 40);
    assert!(after.is_sorted());
    assert_eq!(chosen(&tab), ["02000"]);
}

#[test]
fn what_is_chosen_while_a_long_list_comes_stays_chosen() {
    let bench = Bench::new(&[]);
    for n in 0..AT_ONCE + 50 {
        fs::write(bench.path(&format!("{n:05}")), "").unwrap();
    }
    let mut tab = bench.tab();
    tab.choose_path(&bench.path("00100"));
    fs::remove_file(tab.path_of(0).unwrap()).unwrap();
    tab.read(&bench.rules, &bench.shop);
    let start = Instant::now();
    while tab.coming.is_none() {
        tab.poll(&bench.rules, &bench.shop);
        assert!(start.elapsed() < Duration::from_secs(10), "it never came");
    }
    tab.step(Step::Last, Reach::One);
    let last = chosen(&tab);
    // One more reading comes before the first is listed, and something is removed meanwhile.
    fs::remove_file(bench.path("00200")).unwrap();
    tab.forget(&[bench.path("00200")]);
    tab.read(&bench.rules, &bench.shop);
    bench.settle(&mut tab);
    assert_eq!(chosen(&tab), last);
    assert_eq!(tab.view.items.len(), AT_ONCE as usize + 48);
    assert!(tab.coming.is_none());
}

#[test]
fn all_that_was_read_of_a_long_tree_is_listed() {
    let bench = Bench::new(&["one/a", "two/b"]);
    for n in 0..AT_ONCE + 50 {
        fs::write(bench.path(&format!("{n:05}")), "").unwrap();
    }
    let mut tab = bench.tab();
    tab.settings.zoom = 0.1;
    tab.refresh();
    for folder in ["one", "two"] {
        tab.unfold(&bench.path(folder), true);
    }
    bench.settle(&mut tab);
    tab.choose_path(&bench.path("two/b"));
    assert_eq!(listed(&tab)[..4], ["one", "a", "two", "b"]);
    // Both are read again while one list is still being worked out.
    for name in ["one/a2", "two/a"] {
        fs::write(bench.path(name), "").unwrap();
        let folder = bench.path(name).parent().unwrap().to_owned();
        tab.changed(&folder, &bench.rules, &bench.shop);
    }
    bench.settle(&mut tab);
    assert_eq!(listed(&tab)[..6], ["one", "a", "a2", "two", "a", "b"]);
    assert_eq!(tab.targets(), [bench.path("two/b")]);
}

#[test]
fn the_end_of_a_search_in_files_is_something_new() {
    let bench = Bench::new(&["a.txt", "b.txt"]);
    fs::write(bench.path("a.txt"), "the lamp is lit\n").unwrap();
    let mut tab = bench.tab();
    tab.search_contents(true);
    // Again and again, for what is found and the end may come together.
    for words in ["lamp", "lit", "the"].into_iter().cycle().take(30) {
        tab.set_filter(words);
        assert!(tab.is_sifting(), "what is listed is of the words before");
        let start = Instant::now();
        loop {
            let was_busy = tab.inside.as_ref().unwrap().is_busy();
            let is_new = tab.poll(&bench.rules, &bench.shop);
            if !tab.inside.as_ref().unwrap().is_busy() {
                assert!(is_new || !was_busy, "nobody would hear that it is over");
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
        }
        bench.settle(&mut tab);
        assert!(!tab.is_sifting());
    }
    tab.set_filter("");
    bench.settle(&mut tab);
    assert!(!tab.is_sifting(), "there is nothing to look for");
}

#[test]
fn letters_lead_to_the_next_name_that_begins_with_them() {
    let bench = Bench::new(&["Apple", "\u{c4}rger", "avocado", "birch", "\u{e4}rmel"]);
    let mut tab = bench.tab();
    tab.choose_path(&bench.path("Apple"));
    for (typed, there) in [
        ("a", "avocado"),
        ("a", "Apple"),
        ("aa", "avocado"),
        ("ap", "Apple"),
        ("app", "Apple"),
        ("\u{e4}", "\u{c4}rger"),
        ("\u{e4}\u{e4}", "\u{e4}rmel"),
        ("birches", "\u{e4}rmel"),
    ] {
        tab.jump_to(typed);
        assert_eq!(chosen(&tab), [there], "{typed}");
    }
}

#[test]
fn what_is_chosen_while_everything_below_is_found_stays_chosen() {
    let bench = Bench::new(&["a.txt", "b.txt", "sub/c.txt"]);
    let mut tab = bench.tab();
    tab.choose_path(&bench.path("a.txt"));
    tab.flip_flat(&bench.rules, &bench.shop);
    let mut found = Builder::top();
    found.item(b"a.txt", &About::made_up(false, 1, None));
    found.item(b"b.txt", &About::made_up(false, 1, None));
    tab.listing.push(found.finish());
    tab.stale = true;
    tab.built = Instant::now().checked_sub(Duration::from_secs(9)).unwrap();
    assert!(tab.build(&bench.rules, &bench.shop));
    let id = tab.listing.find([bench.path("b.txt").as_path()])[0];
    tab.choice.only(id);
    bench.settle(&mut tab);
    assert_eq!(chosen(&tab), ["b.txt"]);
}
