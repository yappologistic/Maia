//! Maia in the person's own folders: the program, its entry in the menus, its icon, and being
//! the application that opens folders.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use maia_base::files::{holds, put_over, read_start, save_json, write_whole};
use maia_base::say;
use maia_base::tool::Tools;

use crate::mime::{Catalogue, FOLDER};
use crate::place::{Folders, Session};
use crate::program::{ICON, Program};
use crate::sys::linux::manager;
use crate::sys::portal::Routing;
use crate::sys::program::{is_same, is_writable};
use crate::sys::programs::before::{self, When};
use crate::sys::programs::{current_default, set_default};

/// The id of Maia's desktop entry.
pub(crate) const ENTRY: &str = "io.github.yappologistic.Maia.desktop";

/// What Maia calls itself, in its entry and to the desktop.
const NAME: &str = "io.github.yappologistic.Maia";

/// What is kept of the lists of defaults is some lines.
const LONGEST: u64 = 1 << 20;

/// Installs and uninstalls. Its methods write files and may ask the bus, so they are for a
/// worker; what they give back is words for the person.
#[derive(Clone, Debug)]
pub(crate) struct Installer {
    folders: Folders,
    session: Session,
    tools: Tools,
    program: Program,
    catalogue: Arc<Catalogue>,
    routing: Routing,
    /// Keeps the application that opened folders before Maia did.
    memory: PathBuf,
    /// Keeps what the lists of defaults said before. Maia 0.8.0 and older know only `memory`.
    lists: PathBuf,
}

impl Installer {
    /// One for `program`. `data` is Maia's own data folder.
    pub(crate) fn new(
        program: Program,
        folders: Folders,
        session: Session,
        catalogue: Arc<Catalogue>,
        routing: Routing,
        data: &Path,
    ) -> Self {
        Self {
            tools: catalogue.tools().clone(),
            folders,
            session,
            program,
            catalogue,
            routing,
            memory: data.join("previous-file-manager"),
            lists: data.join("previous-file-manager.json"),
        }
    }

    fn installed(&self) -> PathBuf {
        self.folders.bin.join("maia")
    }

    /// Whether another program has the place of the installed copy: one that is neither the
    /// running one nor any Maia, which all name themselves to the desktop.
    fn is_taken(&self) -> bool {
        let installed = self.installed();
        installed.exists()
            && !is_same(&self.program.file, &installed)
            && !is_same(self.program.starts(), &installed)
            && !holds(&installed, NAME.as_bytes())
    }

    fn entry(&self) -> PathBuf {
        self.folders.data.join("applications").join(ENTRY)
    }

    fn icons(&self) -> PathBuf {
        self.folders.data.join("icons/hicolor")
    }

    /// What the desktop and the bus start: the installed copy when there is one, so that a
    /// build tried out from elsewhere does not become the one they know.
    pub(crate) fn starts(&self) -> PathBuf {
        let installed = self.installed();
        if installed.is_file() && !self.is_taken() {
            installed
        } else {
            self.program.starts().to_owned()
        }
    }

    /// Whether the program that runs is the installed copy and the menus know it.
    pub(crate) fn is_installed(&self) -> bool {
        is_same(&self.program.file, &self.installed()) && self.entry().is_file()
    }

    /// Brings what was installed in step with this version, once after a start: an update
    /// replaces only the program.
    pub(crate) fn refresh(&self) {
        if self.is_installed() {
            // An old icon is no reason to say anything.
            let _ = place_icon(&self.icons());
            let _ = self.renew_entry();
        }
        if self.is_default() {
            let _ = self.put_first(When::Since);
        }
        let program = self.starts();
        let program = self.is_default().then_some(program.as_path());
        let _ = manager::set_service(&self.folders, self.session.bus.as_deref(), program);
        self.routing.refresh(&self.starts());
    }

    /// Copies the program to the person's own programs and tells the menus about it.
    pub(crate) fn install(&self) -> Result<String, String> {
        if self.is_taken() {
            let there = self.installed();
            let there = there.display();
            return Err(format!("{there} is another program and was left as it is"));
        }
        self.put_in_place().map_err(|error| say::error(&error))?;
        let installed = self.installed();
        let shown = installed.display();
        let folder = &self.folders.bin;
        if self.program.search.contains(folder) {
            Ok(format!("Installed to {shown}"))
        } else {
            let folder = folder.display();
            Ok(format!("Installed to {shown} (add {folder} to your PATH)"))
        }
    }

    fn put_in_place(&self) -> io::Result<()> {
        let installed = self.installed();
        let entry = entry(&installed)?;
        if !is_same(&self.program.file, &installed) {
            fs::create_dir_all(&self.folders.bin)?;
            // Beside it, then over it: one that runs keeps its file.
            let copy = self
                .folders
                .bin
                .join(format!(".maia-install-{}", std::process::id()));
            let copied =
                fs::copy(&self.program.file, &copy).and_then(|_| put_over(&copy, &installed));
            if copied.is_err() {
                let _ = fs::remove_file(&copy);
            }
            copied?;
        }
        place_icon(&self.icons())?;
        write_whole(&self.entry(), entry.as_bytes())?;
        self.menus_changed();
        Ok(())
    }

    /// Writes the entry as this version has it, where it is still as Maia 0.8.0 wrote it.
    fn renew_entry(&self) -> io::Result<()> {
        let new = entry(&self.installed())?;
        let lines = new.split_inclusive('\n');
        let old: String = lines.filter(|line| !line.starts_with("TryExec=")).collect();
        if read_start(&self.entry(), LONGEST).as_deref() == Some(old.as_bytes()) {
            write_whole(&self.entry(), new.as_bytes())?;
        }
        Ok(())
    }

    /// Some desktops read a cache of the entries. Where the tool for it is missing there is
    /// none to bring up to date.
    fn menus_changed(&self) {
        let folder = self.folders.data.join("applications");
        if let Ok(tool) = self.tools.tool("update-desktop-database") {
            let _ = tool.arg(folder).timeout(Duration::from_secs(20)).run();
        }
        self.catalogue.refresh();
    }

    /// Whether folders open in Maia.
    pub(crate) fn is_default(&self) -> bool {
        self.current().as_deref() == Some(ENTRY)
    }

    fn current(&self) -> Option<String> {
        current_default(&self.folders, &self.session, FOLDER)
    }

    fn set(&self, id: &str) -> Result<(), String> {
        let set = set_default(&self.folders, &self.session, id, FOLDER);
        set.map_err(|error| say::error(&error))?;
        self.catalogue.refresh();
        Ok(())
    }

    /// Has folders open in Maia, also those that other applications want shown. Installs it
    /// first when the menus do not know it.
    pub(crate) fn set_default(&self) -> Result<String, String> {
        let known = self
            .folders
            .all_data()
            .any(|data| data.join("applications").join(ENTRY).is_file());
        if !known {
            self.install()?;
        }
        let was_default = self.is_default();
        if let Err(error) = self.put_first(When::Chosen) {
            if !was_default {
                // Some lists may name Maia by now. The first error says why it went wrong.
                let other = self.other().map(|(id, _)| id);
                let _ = self.give_back(other.as_deref());
            }
            return Err(say::error(&error));
        }
        self.catalogue.refresh();
        let bus = self.session.bus.as_deref();
        // Folders open in Maia all the same when this fails.
        let _ = manager::set_service(&self.folders, bus, Some(&self.starts()));
        Ok("Maia is now the default file manager".into())
    }

    /// The application that opened folders before, if it is still there, else another one that
    /// can: its id and its name.
    fn other(&self) -> Option<(String, String)> {
        let (types, applications) = (self.catalogue.types(), self.catalogue.applications());
        let before = self.opened();
        let before = before.and_then(|id| applications.get(&id));
        let others = applications.that_open(FOLDER, &types);
        let mut candidates = before.into_iter().chain(others);
        let other = candidates.find(|application| application.id != ENTRY)?;
        Some((other.id.clone(), other.name.clone()))
    }

    /// The application that the person had opening folders before Maia, if any.
    fn opened(&self) -> Option<String> {
        let before = read_start(&self.memory, 4096)?;
        let before = String::from_utf8_lossy(&before).trim().to_owned();
        (!before.is_empty()).then_some(before)
    }

    /// Makes Maia the first in the lists of defaults, before what is there, which is kept. Later it
    /// brings those in step where it is that still.
    fn put_first(&self, when: When) -> io::Result<()> {
        let opened = if self.is_default() {
            self.opened()
        } else {
            let now = self.current();
            // None is empty, so that one of an earlier time does not come back.
            write_whole(&self.memory, now.as_deref().unwrap_or_default().as_bytes())?;
            now
        };
        let (folders, what) = (&self.folders, (ENTRY, FOLDER));
        let plan = before::plan(
            folders,
            &self.session,
            what,
            opened.as_deref(),
            self.before(),
            when,
        );
        if plan != self.before() {
            save_json(&self.lists, &plan)?;
        }
        before::put_first(folders, what, &plan)
    }

    /// What the lists of defaults said before Maia.
    fn before(&self) -> Vec<before::Said> {
        let before = read_start(&self.lists, LONGEST).unwrap_or_default();
        serde_json::from_slice(&before).unwrap_or_default()
    }

    /// Has the lists of defaults say again what they said before Maia, and `other` where that is
    /// not known or names nothing that is installed.
    fn give_back(&self, other: Option<&str>) -> Result<(), String> {
        let applications = self.catalogue.applications();
        let given = before::give_back(
            &self.folders,
            &self.session,
            (ENTRY, FOLDER),
            self.before(),
            other,
            |id| applications.get(id).is_some(),
        );
        given.map_err(|error| say::error(&error))?;
        for memory in [&self.memory, &self.lists] {
            let _ = fs::remove_file(memory);
        }
        self.catalogue.refresh();
        Ok(())
    }

    /// Has folders open in what opened them before Maia, or in another file manager.
    pub(crate) fn unset_default(&self) -> Result<String, String> {
        let (other, name) = self.other().ok_or("No other file manager is installed")?;
        self.give_back(Some(&other))?;
        let opens = || {
            let (types, applications) = (self.catalogue.types(), self.catalogue.applications());
            let opens = applications.default_for(FOLDER, &types)?;
            (opens.id != ENTRY).then(|| opens.name.clone())
        };
        let name = if let Some(name) = opens() {
            name
        } else {
            // Nobody had chosen, and the desktop would take Maia from those there are.
            self.set(&other)?;
            name
        };
        let _ = manager::set_service(&self.folders, self.session.bus.as_deref(), None);
        Ok(format!("{name} opens folders again"))
    }

    /// Takes away what [`Installer::install`] and the others put there. Settings stay.
    pub(crate) fn uninstall(&self) -> Result<String, String> {
        let other = self.other().map(|(id, _)| id);
        self.give_back(other.as_deref())?;
        let _ = manager::set_service(&self.folders, self.session.bus.as_deref(), None);
        if self.routing.has_traces() {
            let restored = self.routing.set(None);
            restored.map_err(|error| say::error(&error))?;
        }
        let icons = self.icons();
        let program = (!self.is_taken()).then(|| self.installed());
        let files = [self.entry(), icon(&icons), old_icon(&icons)];
        for file in files.iter().chain(&program) {
            match fs::remove_file(file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(format!("{}: {}", file.display(), say::error(&error)));
                }
                _ => {}
            }
        }
        self.menus_changed();
        let said = "Maia uninstalled (settings were kept)";
        Ok(if program.is_some() {
            said.into()
        } else {
            let there = self.installed();
            format!("{said}. {} is another program and stays", there.display())
        })
    }
}

/// The desktop entry that starts `program`.
fn entry(program: &Path) -> io::Result<String> {
    // One whose program was deleted is no application for the desktop, thanks to `TryExec`.
    let there = program.to_string_lossy().replace('\\', "\\\\");
    let program = quoted(program)?;
    Ok(format!(
        "[Desktop Entry]
Type=Application
Name=Maia
GenericName=File Manager
Comment=Fast, keyboard-first file manager
TryExec={there}
Exec={program} %U
Icon=io.github.yappologistic.Maia
Terminal=false
Categories=System;FileTools;FileManager;
MimeType=inode/directory;
Keywords=files;folders;explorer;browser;
StartupWMClass=io.github.yappologistic.Maia
Actions=new-window;

[Desktop Action new-window]
Name=New Window
Exec={program} --window
"
    ))
}

/// `program` as one word of an `Exec` line. What is special there is escaped once for the line
/// and once more for the file.
fn quoted(program: &Path) -> io::Result<String> {
    let odd = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "A menu entry can't have this path",
        )
    };
    let text = program.to_str().ok_or_else(odd)?;
    if text.contains(char::is_control) {
        return Err(odd());
    }
    if text
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"/._-+".contains(&byte))
    {
        return Ok(text.to_owned());
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '`' | '$' => out.extend(["\\\\", c.encode_utf8(&mut [0; 4])]),
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(out)
}

fn icon(icons: &Path) -> PathBuf {
    icons.join("256x256/apps/io.github.yappologistic.Maia.png")
}

/// Where the icon was before 0.5. One that scales fits every size, so it would go on being the
/// one shown.
fn old_icon(icons: &Path) -> PathBuf {
    icons.join("scalable/apps/io.github.yappologistic.Maia.svg")
}

/// Puts the icon into the theme at `icons`. Writes nothing when it is there already. True when
/// something changed.
fn place_icon(icons: &Path) -> io::Result<bool> {
    let old = fs::remove_file(old_icon(icons)).is_ok();
    let path = icon(icons);
    if read_start(&path, ICON.len() as u64 + 1).as_deref() == Some(ICON) {
        return Ok(old);
    }
    write_whole(&path, ICON)?;
    // Themes keep a cache, which nobody trusts once the folder is newer.
    if is_writable(icons) {
        let _ = fs::File::open(icons).and_then(|folder| folder.set_modified(SystemTime::now()));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::linux::dbus::service;
    use crate::sys::linux::keyfile;
    use crate::testing::{calls, folder, put, stand_in};

    /// An installer whose program is a copy of its own, with stand-in tools in `tools`.
    fn installer(at: &Path) -> Installer {
        let folders = Folders::below(at);
        let tools = Tools::stand_ins(&at.join("tools"));
        let session = Session::bare();
        stand_in(&at.join("tools"), "update-desktop-database", "");
        stand_in(at, "built", &format!("# {NAME}"));
        let memory = folders.state.join("chooser");
        let routing = Routing::new(&folders, &session, &tools, memory);
        let catalogue = Catalogue::new(folders.clone(), session.clone(), tools);
        let program = Program {
            file: at.join("built"),
            image: None,
            search: vec![],
        };
        let data = folders.data.join("maia");
        Installer::new(
            program,
            folders,
            session,
            Arc::new(catalogue),
            routing,
            &data,
        )
    }

    fn manager(installer: &Installer, id: &str, name: &str) {
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec=sh %U\nMimeType=inode/directory;\n"
        );
        stand_in(&installer.folders.home.join("../tools"), "sh", "");
        put(&installer.folders.data.join("applications").join(id), entry);
        installer.catalogue.refresh();
    }

    #[test]
    fn it_is_installed_and_taken_away_again() {
        let at = folder("install");
        let mut installer = installer(&at);
        manager(&installer, "files.desktop", "Files");
        assert!(!installer.is_installed());
        assert_eq!(installer.starts(), at.join("built"));
        let said = installer.install().unwrap();
        assert!(said.ends_with("to your PATH)"), "{said}");
        assert_eq!(calls(&at.join("tools")).len(), 1);
        let installed = installer.folders.bin.join("maia");
        assert_eq!(installer.starts(), installed);
        assert!(
            maia_base::tool::Tool::program(&installed).is_ok(),
            "it runs"
        );
        let text = fs::read_to_string(installer.entry()).unwrap();
        let exec = keyfile::get(&text, "Desktop Entry", "Exec").unwrap();
        assert_eq!(exec, format!("{} %U", installed.display()));
        assert!(
            !installer.is_installed(),
            "the one that runs is still the other"
        );
        installer.program.file.clone_from(&installed);
        installer.program.search.push(installer.folders.bin.clone());
        assert!(installer.is_installed());
        assert!(
            !installer.install().unwrap().contains("PATH"),
            "over itself"
        );
        installer.set_default().unwrap();
        installer
            .routing
            .turn_on(&installed, Some((1, 21, 1)))
            .unwrap();
        installer.uninstall().unwrap();
        assert_eq!(installer.current(), None, "nobody had chosen one");
        assert!(!installer.routing.has_traces());
        for gone in [installed, installer.entry(), icon(&installer.icons())] {
            assert!(!gone.exists(), "{}", gone.display());
        }
    }

    #[test]
    fn another_program_of_the_name_is_left_alone() {
        let at = folder("install-other");
        let installer = installer(&at);
        let installed = installer.installed();
        put(&installed, "someone else's");
        let said = installer.install().unwrap_err();
        assert!(said.contains("is another program"), "{said}");
        assert_eq!(installer.starts(), at.join("built"));
        let said = installer.uninstall().unwrap();
        assert!(said.ends_with("is another program and stays"), "{said}");
        assert_eq!(fs::read(&installed).unwrap(), b"someone else's");
        // Any Maia makes room, also one that was cut off.
        put(&installed, format!("\x7fELF {NAME}"));
        installer.install().unwrap();
        assert_eq!(
            fs::read(&installed).unwrap(),
            fs::read(at.join("built")).unwrap()
        );
        assert!(!installer.uninstall().unwrap().contains("another"));
        assert!(!installed.exists());
    }

    #[test]
    fn the_manager_before_opens_folders_again() {
        let at = folder("install-default");
        let installer = installer(&at);
        assert!(installer.unset_default().unwrap_err().contains("No other"));
        manager(&installer, "aaa.desktop", "First");
        manager(&installer, "files.desktop", "Files");
        installer.set("files.desktop").unwrap();
        assert!(!installer.is_default());
        installer.set_default().unwrap();
        installer.set_default().unwrap();
        assert!(
            installer.is_default() && installer.entry().is_file(),
            "installed for it"
        );
        let service = service::path(&installer.folders, manager::NAME);
        assert!(service.is_file());
        assert_eq!(
            installer.unset_default().unwrap(),
            "Files opens folders again"
        );
        assert!(!installer.is_default() && !service.exists());
        // One that was removed since cannot open anything.
        installer.set_default().unwrap();
        fs::remove_file(installer.folders.data.join("applications/files.desktop")).unwrap();
        installer.catalogue.refresh();
        assert_eq!(
            installer.unset_default().unwrap(),
            "First opens folders again"
        );
        // A copy that a package put there needs no other.
        fs::remove_file(installer.entry()).unwrap();
        let system = installer.folders.data_dirs[0]
            .join("applications")
            .join(ENTRY);
        put(&system, entry(Path::new("/usr/bin/maia")).unwrap());
        installer.set_default().unwrap();
        assert!(!installer.entry().exists());
    }

    #[test]
    fn the_lists_say_again_what_they_said_before() {
        let at = folder("install-lists");
        let mut installer = installer(&at);
        installer.session.desktops = vec!["KDE".into()];
        manager(&installer, "aaa.desktop", "First");
        manager(&installer, "files.desktop", "Files");
        let system = installer.folders.data_dirs[0].join("applications/mimeapps.list");
        put(
            &system,
            "[Default Applications]\ninode/directory=files.desktop\n",
        );
        let common = installer.folders.config.join("mimeapps.list");
        let own = installer.folders.config.join("kde-mimeapps.list");
        let read = |path: &Path| fs::read_to_string(path).ok();

        // Nobody had chosen: the desktop's own choice counts again, and no list is left.
        installer.set_default().unwrap();
        installer.set_default().unwrap();
        assert!(installer.is_default());
        let said = installer.unset_default().unwrap();
        assert_eq!(said, "Files opens folders again");
        assert_eq!((read(&common), read(&own)), (None, None));

        // Each list had something else, and more than one application. What is there stays the
        // second, for when Maia is gone and nobody was told.
        let spare = installer.folders.data.join("applications/mimeapps.list");
        let texts = [
            "[Default Applications]\ntext/plain=x.desktop\ninode/directory=files.desktop;aaa.desktop;\n",
            "[Default Applications]\ninode/directory=aaa.desktop;\n",
        ];
        for uninstall in [false, true] {
            put(&common, texts[0]);
            put(&own, texts[1]);
            installer.set_default().unwrap();
            let first = |text: &str| text.replace("directory=", &format!("directory={ENTRY};"));
            assert_eq!(read(&common), Some(first(texts[0])));
            assert_eq!(read(&own), Some(first(texts[1])));
            assert_eq!(read(&spare).as_deref(), Some(texts[1]));
            installer.refresh();
            assert_eq!(read(&common), Some(first(texts[0])));
            if uninstall {
                installer.uninstall().unwrap();
            } else {
                installer.unset_default().unwrap();
            }
            assert_eq!(read(&common).as_deref(), Some(texts[0]));
            assert_eq!(read(&own).as_deref(), Some(texts[1]));
            assert_eq!(read(&spare), None);
        }
        assert!(!installer.memory.exists() && !installer.lists.exists());
    }

    #[test]
    fn what_another_program_chose_since_stays() {
        let at = folder("install-since");
        let installer = installer(&at);
        manager(&installer, "aaa.desktop", "First");
        manager(&installer, "files.desktop", "Files");
        installer.set("aaa.desktop").unwrap();
        installer.set_default().unwrap();
        installer.set("files.desktop").unwrap();
        let said = installer.unset_default().unwrap();
        assert_eq!(said, "Files opens folders again");
        assert_eq!(installer.current().as_deref(), Some("files.desktop"));
    }

    #[test]
    fn what_the_person_changes_behind_maia_stays() {
        let at = folder("install-order");
        let installer = installer(&at);
        manager(&installer, "aaa.desktop", "First");
        manager(&installer, "files.desktop", "Files");
        let list = installer.folders.config.join("mimeapps.list");
        let says = |programs: &str| format!("[Default Applications]\ninode/directory={programs}\n");
        let read = || fs::read_to_string(&list).unwrap();
        for is_started in [true, false] {
            put(&list, says("files.desktop;"));
            installer.set_default().unwrap();
            let changed = says(&format!("{ENTRY};aaa.desktop;files.desktop;"));
            put(&list, &changed);
            if is_started {
                installer.refresh();
                assert_eq!(read(), changed);
            }
            installer.unset_default().unwrap();
            assert_eq!(read(), says("aaa.desktop;files.desktop;"));
        }
    }

    #[test]
    fn what_was_chosen_on_another_desktop_stays() {
        let at = folder("install-desktops");
        let mut installer = installer(&at);
        installer.session.desktops = vec!["KDE".into()];
        manager(&installer, "aaa.desktop", "First");
        manager(&installer, "files.desktop", "Files");
        let own = installer.folders.config.join("kde-mimeapps.list");
        let text = "[Default Applications]\ninode/directory=aaa.desktop;\n";
        put(&own, text);
        installer.set_default().unwrap();
        let mut other = installer.clone();
        other.session.desktops = vec!["GNOME".into()];
        assert!(other.is_default());
        other.set("files.desktop").unwrap();
        installer.refresh();
        assert!(installer.is_default());
        assert_eq!(other.current().as_deref(), Some("files.desktop"));
        installer.unset_default().unwrap();
        assert_eq!(fs::read_to_string(&own).unwrap(), text);
        assert_eq!(other.current().as_deref(), Some("files.desktop"));
    }

    #[test]
    fn what_fails_half_way_is_undone() {
        let at = fs::canonicalize(folder("install-half")).unwrap();
        let mut installer = installer(&at);
        installer.session.desktops = vec!["KDE".into()];
        manager(&installer, "files.desktop", "Files");
        let config = installer.folders.config.clone();
        let text = "[Default Applications]\ninode/directory=files.desktop;\n";
        // A list that nobody can write, not even an administrator: the name of a new file beside it
        // would be too long for the system.
        let mut deep = at.join("deep");
        while deep.as_os_str().len() < 4080 {
            let left = 4085 - deep.as_os_str().len();
            deep.push("d".repeat(left.min(200)));
        }
        put(&deep.join("k"), text);
        fs::create_dir_all(&config).unwrap();
        std::os::unix::fs::symlink(deep.join("k"), config.join("kde-mimeapps.list")).unwrap();

        assert!(installer.set_default().is_err());
        assert!(!installer.is_default());
        assert!(!config.join("mimeapps.list").exists());
        let spare = installer.folders.data.join("applications/mimeapps.list");
        assert!(!spare.exists());
        assert!(!installer.lists.exists() && !installer.memory.exists());
        assert_eq!(fs::read_to_string(deep.join("k")).unwrap(), text);
    }

    #[test]
    fn what_is_added_to_the_spare_list_stays() {
        let at = folder("install-spare");
        let installer = installer(&at);
        manager(&installer, "files.desktop", "Files");
        let list = installer.folders.config.join("mimeapps.list");
        let spare = installer.folders.data.join("applications/mimeapps.list");
        let says = |programs: &str| format!("[Default Applications]\ninode/directory={programs}\n");
        for is_started in [true, false] {
            put(&list, says("files.desktop;"));
            installer.set_default().unwrap();
            assert_eq!(fs::read_to_string(&spare).unwrap(), says("files.desktop;"));
            let changed = says("files.desktop;other.desktop;");
            put(&spare, &changed);
            if is_started {
                installer.refresh();
                installer.set_default().unwrap();
                assert_eq!(fs::read_to_string(&spare).unwrap(), changed);
            }
            installer.unset_default().unwrap();
            assert_eq!(fs::read_to_string(&spare).unwrap(), changed);
            assert_eq!(fs::read_to_string(&list).unwrap(), says("files.desktop;"));
            fs::remove_file(&spare).unwrap();
        }
    }

    #[test]
    fn a_link_to_the_spare_list_does_not_come_before_maia() {
        let at = folder("install-link");
        let mut installer = installer(&at);
        installer.session.desktops = vec!["KDE".into()];
        manager(&installer, "files.desktop", "Files");
        let config = installer.folders.config.clone();
        let spare = installer.folders.data.join("applications/mimeapps.list");
        let text = "[Default Applications]\ninode/directory=files.desktop;\n";
        let other = "[Added Associations]\ntext/plain=files.desktop;\n";
        for (name, there) in [
            ("kde-mimeapps.list", Some(other)),
            ("kde-mimeapps.list", None),
            // That of a desktop the person uses at other times.
            ("gnome-mimeapps.list", Some(other)),
        ] {
            put(&config.join("mimeapps.list"), text);
            if let Some(there) = there {
                put(&spare, there);
            }
            let link = config.join(name);
            std::os::unix::fs::symlink(&spare, &link).unwrap();
            installer.set_default().unwrap();
            assert!(installer.is_default(), "{name} {there:?}");
            assert_eq!(fs::read_to_string(&spare).ok().as_deref(), there);
            installer.unset_default().unwrap();
            assert_eq!(
                fs::read_to_string(config.join("mimeapps.list")).unwrap(),
                text
            );
            fs::remove_file(&link).unwrap();
            let _ = fs::remove_file(&spare);
        }
    }

    #[test]
    fn no_list_names_a_maia_that_is_gone() {
        let at = folder("install-alone");
        let installer = installer(&at);
        let list = installer.folders.config.join("mimeapps.list");
        let text = "[Default Applications]\ntext/plain=x.desktop;\n";
        put(&list, text);
        installer.set_default().unwrap();
        installer.uninstall().unwrap();
        assert_eq!(fs::read_to_string(&list).unwrap(), text);
    }

    #[test]
    fn what_an_older_maia_wrote_is_brought_in_step() {
        let at = folder("install-older");
        let installer = installer(&at);
        manager(&installer, "aaa.desktop", "First");
        manager(&installer, "files.desktop", "Files");
        installer.install().unwrap();
        let list = installer.folders.config.join("mimeapps.list");
        let older = format!("[Default Applications]\ninode/directory={ENTRY};\n");
        let read = || fs::read_to_string(&list).unwrap();
        let known = "[Default Applications]\ninode/directory=files.desktop;\n";
        for (kept, second, back) in [("files.desktop", "files.desktop;", known), ("", "", "")] {
            put(&list, &older);
            put(&installer.memory, kept);
            installer.refresh();
            assert_eq!(
                read(),
                older
                    .replace(ENTRY, &format!("{ENTRY};{second}"))
                    .replace(";;", ";")
            );
            installer.refresh();
            installer.uninstall().unwrap();
            if back.is_empty() {
                assert_eq!(installer.current(), None);
            } else {
                assert_eq!(read(), back);
            }
        }
    }

    #[test]
    fn a_new_version_brings_its_icon() {
        let at = folder("install-icon");
        let icons = at.join("hicolor");
        put(&old_icon(&icons), "<svg/>");
        assert!(place_icon(&icons).unwrap());
        assert!(!old_icon(&icons).exists());
        assert_eq!(fs::read(icon(&icons)).unwrap(), ICON);
        let size = |at: usize| u32::from_be_bytes(ICON[at..at + 4].try_into().unwrap());
        assert_eq!((size(16), size(20)), (256, 256), "as its folder says");
        assert!(
            !place_icon(&icons).unwrap(),
            "launchers would load it again"
        );
        put(&icon(&icons), "old");
        assert!(place_icon(&icons).unwrap());
        assert_eq!(fs::read(icon(&icons)).unwrap(), ICON);
        // A program that is not the installed one changes no icon.
        let installer = installer(&at);
        installer.refresh();
        assert!(!icon(&installer.icons()).exists());
        installer.install().unwrap();
        put(&icon(&installer.icons()), "old");
        let mut installed = installer.clone();
        installed.program.file = installer.installed();
        let now = fs::read_to_string(installer.entry()).unwrap();
        let tries = format!("TryExec={}\n", installed.program.file.display());
        put(&installer.entry(), now.replace(&tries, ""));
        installed.refresh();
        assert_eq!(fs::read(icon(&installer.icons())).unwrap(), ICON);
        assert!(now.contains(&tries));
        assert_eq!(fs::read_to_string(installer.entry()).unwrap(), now);
        let own = now + "X-Mine=1\n";
        put(&installer.entry(), &own);
        installed.refresh();
        assert_eq!(fs::read_to_string(installer.entry()).unwrap(), own);
    }

    #[test]
    fn any_path_is_one_word_of_the_entry() {
        let word = |path: &str| quoted(Path::new(path)).unwrap();
        assert_eq!(
            word("/home/ana/.local/bin/maia"),
            "/home/ana/.local/bin/maia"
        );
        assert_eq!(word("/a b/50%"), "\"/a b/50%%\"");
        assert_eq!(word("/a\"$`\\"), r#""/a\\"\\$\\`\\\\""#);
        assert!(quoted(Path::new("/a\nExec=x")).is_err());
        // And read back the way every launcher reads it.
        let at = folder("install-quoted");
        let path = &at.join("my \"50%\" $files\\maia");
        let file = at.join("x.desktop");
        put(&file, entry(path).unwrap());
        let read = |file: &Path| {
            let tools = Tools::stand_ins(&at);
            crate::sys::programs::Entry::read(file, ENTRY, &Session::bare(), &tools)
        };
        assert_eq!(read(&file), None, "there is no such program");
        stand_in(&at, "my \"50%\" $files\\maia", "");
        let Some(crate::sys::programs::Entry::Application(application)) = read(&file) else {
            panic!("no application");
        };
        let commands = crate::sys::programs::commands(&application, &[]);
        assert_eq!(commands, [[path.as_os_str()]]);
    }
}
