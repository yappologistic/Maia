//! Setting a picture as the wallpaper. Every desktop has its own way; it is told from the names
//! of the session and from the programs that run in it.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::Path;
use std::time::Duration;

use maia_base::files::read_start;
use maia_base::tool::Tools;
use maia_base::{say, uri};

use crate::place::{Display, Session};

/// The most output or property names a setter is called for.
const MOST: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// Noctalia 5 and later.
    Noctalia,
    /// Noctalia as a configuration of Quickshell.
    NoctaliaShell,
    Gnome,
    Cinnamon,
    Mate,
    Kde,
    Xfce,
    Lxqt,
    Lxde,
    Sway,
    /// `swww`, or `awww` as it is called since.
    Swww(&'static str),
    Hyprpaper,
    /// The programs that window managers for X11 leave it to.
    Feh,
    Nitrogen,
    Xwallpaper,
}

/// What runs here.
#[derive(Clone, Debug, Default)]
struct Around {
    /// Names of running programs; Noctalia in Quickshell is `noctalia-shell`.
    running: Vec<String>,
    /// Connected outputs, such as `eDP-1`.
    outputs: Vec<String>,
}

impl Around {
    /// What `proc` and `sys`, which are `/proc` and `/sys`, say.
    fn look(proc: &Path, sys: &Path) -> Self {
        let mut found = Self::default();
        for process in fs::read_dir(proc).into_iter().flatten().flatten() {
            let number = process.file_name();
            if !number.as_encoded_bytes().iter().all(u8::is_ascii_digit) {
                continue;
            }
            let read = |name| read_start(&process.path().join(name), 4096).unwrap_or_default();
            let name = String::from_utf8_lossy(&read("comm")).trim().to_owned();
            if matches!(name.as_str(), "qs" | "quickshell" | ".quickshell-wra") {
                let arguments = read("cmdline");
                let mut arguments = arguments.split(|&byte| byte == 0);
                if arguments.any(|argument| argument == b"noctalia-shell") {
                    found.running.push("noctalia-shell".into());
                }
            }
            found.running.push(name);
        }
        // `card1-eDP-1/status` says "connected".
        for output in fs::read_dir(sys.join("class/drm"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = output.file_name().to_string_lossy().into_owned();
            let status = read_start(&output.path().join("status"), 64).unwrap_or_default();
            if let Some((card, output)) = name.split_once('-')
                && card.starts_with("card")
                && status.trim_ascii() == b"connected"
            {
                found.outputs.push(output.to_owned());
            }
        }
        found.outputs.sort();
        found.outputs.truncate(MOST);
        found
    }
}

/// How it is done here, given which programs there are.
fn way(session: &Session, around: &Around, tools: &Tools) -> Option<Way> {
    let runs = |name: &str| around.running.iter().any(|running| running == name);
    let is = |names: &[&str]| names.iter().any(|name| session.is(name));
    let when = |program: &str, way: Way| tools.have(program).then_some(way);
    // A shell that draws the wallpaper itself comes before the compositor it runs on.
    if runs("noctalia") && tools.have("noctalia") {
        return Some(Way::Noctalia);
    }
    if runs("noctalia-shell") && tools.have("qs") {
        return Some(Way::NoctaliaShell);
    }
    if is(&["KDE"]) {
        return when("plasma-apply-wallpaperimage", Way::Kde);
    }
    if is(&["XFCE"]) {
        return when("xfconf-query", Way::Xfce);
    }
    if is(&["LXQt"]) {
        return when("pcmanfm-qt", Way::Lxqt);
    }
    if is(&["LXDE"]) {
        return when("pcmanfm", Way::Lxde);
    }
    if is(&["X-Cinnamon", "Cinnamon"]) {
        return when("gsettings", Way::Cinnamon);
    }
    if is(&["MATE"]) {
        return when("gsettings", Way::Mate);
    }
    if is(&["GNOME", "Unity", "Budgie"]) {
        return when("gsettings", Way::Gnome);
    }
    // Other compositors leave it to a program of its own.
    for (daemon, program) in [("awww-daemon", "awww"), ("swww-daemon", "swww")] {
        if runs(daemon) && tools.have(program) {
            return Some(Way::Swww(program));
        }
    }
    if is(&["Hyprland"]) && runs("hyprpaper") && tools.have("hyprctl") {
        return Some(Way::Hyprpaper);
    }
    if is(&["sway"]) {
        return when("swaymsg", Way::Sway);
    }
    if session.display == Display::X11 {
        return when("feh", Way::Feh)
            .or_else(|| when("nitrogen", Way::Nitrogen))
            .or_else(|| when("xwallpaper", Way::Xwallpaper));
    }
    None
}

/// A program to run, and whether it all fails when it does.
struct Step {
    words: Vec<OsString>,
    needed: bool,
}

fn step(words: &[&dyn AsRef<OsStr>]) -> Step {
    let words = words.iter().map(|word| word.as_ref().to_owned()).collect();
    Step {
        words,
        needed: true,
    }
}

fn if_it_can(words: &[&dyn AsRef<OsStr>]) -> Step {
    Step {
        needed: false,
        ..step(words)
    }
}

/// What sets `picture` this way. `properties` is Xfce's list of them.
fn steps(way: Way, picture: &Path, around: &Around, properties: &str) -> Result<Vec<Step>, String> {
    let address = uri::from_path(picture);
    let gsettings = |schema: &str, key: &str, value: &dyn AsRef<OsStr>| {
        step(&[&"gsettings", &"set", &schema, &key, value])
    };
    // These two are given one line, which they take apart themselves.
    let spelled = || {
        let words = "The wallpaper can't be set to a file with such a name here";
        let path = picture
            .to_str()
            .filter(|path| !path.contains(char::is_control));
        path.ok_or(words)
    };
    Ok(match way {
        Way::Noctalia => with_noctalia(picture, &around.outputs),
        Way::NoctaliaShell => vec![step(&[
            &"qs",
            &"-c",
            &"noctalia-shell",
            &"ipc",
            &"call",
            &"wallpaper",
            &"set",
            &picture,
            &"all",
        ])],
        Way::Gnome => {
            let schema = "org.gnome.desktop.background";
            // GNOME 42 and later have another picture for the dark style.
            let mut dark = gsettings(schema, "picture-uri-dark", &address);
            dark.needed = false;
            vec![gsettings(schema, "picture-uri", &address), dark]
        }
        Way::Cinnamon => {
            let schema = "org.cinnamon.desktop.background";
            vec![gsettings(schema, "picture-uri", &address)]
        }
        Way::Mate => vec![gsettings(
            "org.mate.background",
            "picture-filename",
            &picture,
        )],
        Way::Kde => vec![step(&[&"plasma-apply-wallpaperimage", &picture])],
        Way::Xfce => with_xfce(picture, properties),
        Way::Lxqt => vec![step(&[&"pcmanfm-qt", &"--set-wallpaper", &picture])],
        Way::Lxde => vec![step(&[&"pcmanfm", &"--set-wallpaper", &picture])],
        Way::Sway => {
            let path = spelled()?.replace('\\', "\\\\").replace('"', "\\\"");
            vec![step(&[&"swaymsg", &format!("output * bg \"{path}\" fill")])]
        }
        Way::Swww(program) => vec![step(&[&program, &"img", &picture])],
        Way::Hyprpaper => {
            let path = spelled()?;
            // Newer ones load it on their own and refuse `preload`.
            vec![
                if_it_can(&[&"hyprctl", &"hyprpaper", &"preload", &path]),
                step(&[&"hyprctl", &"hyprpaper", &"wallpaper", &format!(",{path}")]),
            ]
        }
        Way::Feh => vec![step(&[&"feh", &"--bg-fill", &picture])],
        Way::Nitrogen => vec![step(&[
            &"nitrogen",
            &"--save",
            &"--set-zoom-fill",
            &picture,
        ])],
        Way::Xwallpaper => vec![step(&[&"xwallpaper", &"--zoom", &picture])],
    })
}

/// It takes the words after its command for one path, unless the first is an output: a path with a
/// blank goes to each of `outputs` by name.
fn with_noctalia(picture: &Path, outputs: &[String]) -> Vec<Step> {
    let has_blank = picture.to_string_lossy().contains(char::is_whitespace);
    if has_blank && !outputs.is_empty() {
        let to = |output| step(&[&"noctalia", &"msg", &"wallpaper-set", output, &picture]);
        outputs.iter().map(|output| to(output)).collect()
    } else {
        vec![step(&[&"noctalia", &"msg", &"wallpaper-set", &picture])]
    }
}

/// Sets each of the `properties` that hold a picture, or makes the first where there is none yet.
fn with_xfce(picture: &Path, properties: &str) -> Vec<Step> {
    let set = |property: &str, new: &[&dyn AsRef<OsStr>]| {
        let mut words: Vec<&dyn AsRef<OsStr>> = vec![&"xfconf-query", &"-c", &"xfce4-desktop"];
        words.extend_from_slice(new);
        words.extend([&"-p" as &dyn AsRef<OsStr>, &property, &"-s", &picture]);
        step(&words)
    };
    let known: Vec<Step> = xfce_pictures(properties)
        .map(|name| set(name, &[]))
        .collect();
    if known.is_empty() {
        let first = "/backdrop/screen0/monitor0/workspace0/last-image";
        vec![set(first, &[&"-n", &"-t", &"string"])]
    } else {
        known
    }
}

/// The properties of Xfce that hold a picture, one for each output and workspace.
fn xfce_pictures(properties: &str) -> impl Iterator<Item = &str> {
    let names = properties.lines().map(str::trim);
    names
        .filter(|name| name.starts_with("/backdrop/") && name.ends_with("/last-image"))
        .take(MOST)
}

/// Pictures that every desktop shows, by their extension.
pub(crate) const WALLPAPERS: &[&str] = &["jpg", "jpeg", "png", "webp"];

/// Sets `picture`, an absolute path, as the wallpaper of this session. Blocks.
pub(crate) fn set(session: &Session, tools: &Tools, picture: &Path) -> Result<(), String> {
    let around = Around::look(Path::new("/proc"), Path::new("/sys"));
    set_with(session, &around, tools, picture)
}

fn set_with(
    session: &Session,
    around: &Around,
    tools: &Tools,
    picture: &Path,
) -> Result<(), String> {
    let way = way(session, around, tools).ok_or("Maia can't set the wallpaper on this desktop")?;
    let run = |words: &[OsString]| {
        let (program, arguments) = words.split_first()?;
        let tool = tools.tool(&program.to_string_lossy());
        let tool = tool.map(|tool| tool.args(arguments).timeout(Duration::from_secs(15)));
        Some(tool.and_then(|tool| tool.run()?.or_complaint()))
    };
    let mut properties = String::new();
    if way == Way::Xfce {
        let list = ["xfconf-query", "-c", "xfce4-desktop", "-l"].map(OsString::from);
        let list = run(&list).and_then(Result::ok).unwrap_or_default();
        properties = String::from_utf8_lossy(&list).into_owned();
    }
    for step in steps(way, picture, around, &properties)? {
        let error = match run(&step.words) {
            Some(Err(error)) => say::error(&error),
            // It prints a refusal and says that all went well.
            Some(Ok(out)) if way == Way::Hyprpaper => {
                let said = String::from_utf8_lossy(&out).trim().to_owned();
                let low = said.to_lowercase();
                let bad = ["error", "invalid", "fail", "couldn't"];
                if !bad.iter().any(|word| low.contains(word)) {
                    continue;
                }
                said
            }
            _ => continue,
        };
        if step.needed {
            return Err(format!("Couldn't set the wallpaper: {error}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{calls, folder, put, stand_in};
    use crate::wallpaper::is_wallpaper;

    fn on(desktops: &[&str]) -> Session {
        Session {
            desktops: desktops.iter().map(|&name| name.into()).collect(),
            ..Session::bare()
        }
    }

    fn with(running: &[&str]) -> Around {
        Around {
            running: running.iter().map(|&name| name.into()).collect(),
            outputs: vec!["DP-1".into(), "eDP-1".into()],
        }
    }

    const PROGRAMS: [&str; 15] = [
        "noctalia",
        "qs",
        "gsettings",
        "plasma-apply-wallpaperimage",
        "xfconf-query",
        "pcmanfm-qt",
        "pcmanfm",
        "awww",
        "swww",
        "hyprctl",
        "swaymsg",
        "feh",
        "nitrogen",
        "xwallpaper",
        "other",
    ];

    #[test]
    fn each_desktop_has_its_way() {
        let at = folder("wallpaper-ways");
        for name in PROGRAMS {
            stand_in(&at, name, "");
        }
        let tools = Tools::stand_ins(&at);
        let way = |desktops: &[&str], running: &[&str]| way(&on(desktops), &with(running), &tools);
        assert_eq!(
            way(&["Hyprland"], &["Hyprland", "noctalia"]),
            Some(Way::Noctalia)
        );
        assert_eq!(
            way(&["niri"], &["qs", "noctalia-shell"]),
            Some(Way::NoctaliaShell)
        );
        assert_eq!(way(&["Hyprland"], &["hyprpaper"]), Some(Way::Hyprpaper));
        let both = ["hyprpaper", "swww-daemon"];
        assert_eq!(way(&["Hyprland"], &both), Some(Way::Swww("swww")));
        assert_eq!(way(&["niri"], &["awww-daemon"]), Some(Way::Swww("awww")));
        assert_eq!(way(&["Hyprland"], &[]), None, "nothing there draws one");
        assert_eq!(way(&["sway"], &[]), Some(Way::Sway));
        assert_eq!(way(&["ubuntu", "GNOME"], &[]), Some(Way::Gnome));
        assert_eq!(way(&["X-Cinnamon"], &[]), Some(Way::Cinnamon));
        assert_eq!(way(&["MATE"], &[]), Some(Way::Mate));
        assert_eq!(way(&["KDE"], &["swww-daemon"]), Some(Way::Kde));
        assert_eq!(way(&["XFCE"], &[]), Some(Way::Xfce));
        assert_eq!(way(&["LXQt"], &[]), Some(Way::Lxqt));
        assert_eq!(way(&[], &[]), None);
        let x11 = Session {
            display: Display::X11,
            ..on(&["i3"])
        };
        assert_eq!(super::way(&x11, &with(&[]), &tools), Some(Way::Feh));
        let nothing = Tools::stand_ins(&at.join("none"));
        for desktop in ["GNOME", "KDE", "sway"] {
            assert_eq!(super::way(&on(&[desktop]), &with(&[]), &nothing), None);
        }
    }

    fn words(way: Way, picture: &str, properties: &str) -> Vec<String> {
        let steps = steps(way, Path::new(picture), &with(&[]), properties).unwrap();
        let line = |step: Step| {
            let words: Vec<_> = step
                .words
                .iter()
                .map(|word| word.to_string_lossy())
                .collect();
            words.join("|")
        };
        steps.into_iter().map(line).collect()
    }

    const PLAIN: &str = "/p/dunes.jpg";
    const ODD: &str = "/p/My \"best\" shot.jpg";
    /// `xfconf-query -c xfce4-desktop -l` on a laptop with another screen.
    const XFCE: &str = "/backdrop/screen0/monitorHDMI-1/workspace0/color-style
/backdrop/screen0/monitorHDMI-1/workspace0/last-image
/backdrop/screen0/monitoreDP-1/workspace0/last-image
/backdrop/screen0/monitoreDP-1/workspace1/last-image
/desktop-icons/style
";

    #[test]
    fn the_commands_are_exact() {
        let set = "noctalia|msg|wallpaper-set";
        assert_eq!(words(Way::Noctalia, PLAIN, ""), [format!("{set}|{PLAIN}")]);
        let each = ["DP-1", "eDP-1"].map(|output| format!("{set}|{output}|{ODD}"));
        assert_eq!(words(Way::Noctalia, ODD, ""), each);
        let address = "file:///p/My%20%22best%22%20shot.jpg";
        let gnome = "gsettings|set|org.gnome.desktop.background|picture-uri";
        let expected = [
            format!("{gnome}|{address}"),
            format!("{gnome}-dark|{address}"),
        ];
        assert_eq!(words(Way::Gnome, ODD, ""), expected);
        let sway = r#"swaymsg|output * bg "/p/My \"best\" shot.jpg" fill"#;
        assert_eq!(words(Way::Sway, ODD, ""), [sway]);
        let hyprpaper = words(Way::Hyprpaper, PLAIN, "");
        assert_eq!(hyprpaper[1], "hyprctl|hyprpaper|wallpaper|,/p/dunes.jpg");
        let xfce = words(Way::Xfce, PLAIN, XFCE);
        assert_eq!(xfce.len(), 3);
        let set = "xfconf-query|-c|xfce4-desktop";
        let second = "-p|/backdrop/screen0/monitoreDP-1/workspace0/last-image|-s";
        assert_eq!(xfce[1], format!("{set}|{second}|{PLAIN}"));
        let new = &words(Way::Xfce, PLAIN, "")[0];
        assert!(new.starts_with(&format!("{set}|-n|-t|string|-p|/backdrop")));
        for way in [Way::Sway, Way::Hyprpaper] {
            assert!(steps(way, Path::new("/a\nexec b.png"), &with(&[]), "").is_err());
        }
    }

    #[test]
    fn it_is_set_and_refusals_are_told() {
        let at = folder("wallpaper-set");
        let dark = "case \"$3\" in *-dark) echo \"No such key\" >&2; exit 1;; esac";
        stand_in(&at, "gsettings", dark);
        stand_in(
            &at,
            "xfconf-query",
            &format!("[ \"$3\" != -l ] || printf '{XFCE}'"),
        );
        stand_in(&at, "hyprctl", "echo 'wallpaper failed (not preloaded)'");
        stand_in(
            &at,
            "plasma-apply-wallpaperimage",
            "echo 'no plugin' >&2; exit 1",
        );
        let tools = Tools::stand_ins(&at);
        let set = |desktop, running: &[&str]| {
            set_with(&on(&[desktop]), &with(running), &tools, Path::new(PLAIN))
        };
        assert_eq!(
            set("GNOME", &[]),
            Ok(()),
            "an older one has no dark picture"
        );
        assert_eq!(calls(&at).len(), 2);
        assert_eq!(set("XFCE", &[]), Ok(()));
        assert_eq!(calls(&at).len(), 4, "asked, then each of three");
        let said = set("Hyprland", &["hyprpaper"]).unwrap_err();
        assert!(said.contains("not preloaded"), "{said}");
        assert!(set("KDE", &[]).unwrap_err().contains("no plugin"));
        assert!(set("sway", &[]).unwrap_err().contains("on this desktop"));
        assert!(is_wallpaper("webp") && !is_wallpaper("gif") && !is_wallpaper("svg"));
    }

    #[test]
    fn what_runs_is_read() {
        let at = folder("wallpaper-around");
        put(&at.join("proc/12/comm"), "qs\n");
        put(&at.join("proc/12/cmdline"), "qs\0-c\0noctalia-shell\0");
        put(&at.join("proc/self/comm"), "no number\n");
        put(&at.join("sys/class/drm/card1-eDP-1/status"), "connected\n");
        put(
            &at.join("sys/class/drm/card1-DP-2/status"),
            "disconnected\n",
        );
        let around = Around::look(&at.join("proc"), &at.join("sys"));
        assert_eq!(around.running, ["noctalia-shell", "qs"]);
        assert_eq!(around.outputs, ["eDP-1"]);
    }
}
