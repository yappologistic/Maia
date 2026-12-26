//! The facts about a file, below its preview.

use std::fs::Metadata;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};

use maia_base::{say, time};
use maia_fs::origin::{self, Origin};
use maia_fs::people;
use maia_media::colours::{Colours, hex};
use maia_media::exif;
use maia_ui::{line, style};
use rune::{Color, El, ScrollSpec, Tx};

use super::show::Place;
use super::subject::Subject;
use super::turn::Now;
use crate::app::App;

/// The room for the names of facts.
const NAMES: f32 = 92.0;
/// Between the edge of the inspector and what is written in it.
pub(super) const EDGE: f32 = 14.0;
/// The height of a fact, of the button below them, and the room above and below them all.
const ROW: f32 = 22.0;
const BUTTON: f32 = 34.0;
const PAD: f32 = 8.0;
/// Colours of a picture that are told.
const MOST_COLOURS: usize = 6;

/// What is said about a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// Words.
    Words(String),
    /// Words that lead to an address of the web.
    Web(String, String),
    /// The colours of a picture, and how much of it each takes.
    Colours(Vec<([u8; 3], f32)>),
    /// Languages with their colours and shares.
    Shares(Vec<(String, [u8; 3], f32)>),
}

/// One fact.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    name: &'static str,
    said: Said,
    /// Whether only few people look for it.
    rare: bool,
}

impl Fact {
    /// `name` is `words`.
    pub fn new(name: &'static str, words: impl Into<String>) -> Self {
        Self::of(name, Said::Words(words.into()))
    }

    /// `name` is what `said` says.
    pub fn of(name: &'static str, said: Said) -> Self {
        Self {
            name,
            said,
            rare: false,
        }
    }

    /// One that is only shown among all of them.
    pub fn rare(name: &'static str, words: impl Into<String>) -> Self {
        Self {
            rare: true,
            ..Self::new(name, words)
        }
    }

    /// The colours of a picture.
    pub fn colours(colours: &Colours) -> Option<Self> {
        let told: Vec<_> = colours.palette.iter().take(MOST_COLOURS).copied().collect();
        (!told.is_empty()).then(|| Self::of("Colours", Said::Colours(told)))
    }
}

/// What was read about a file besides its preview.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// What the system says, each in its place.
    list: Vec<Fact>,
    /// Where a photo was taken.
    pub place: Option<(f64, f64)>,
}

/// A moment in full, as the person writes dates.
fn moment(seconds: i64, pattern: &str) -> String {
    let pattern = if pattern.is_empty() {
        "%-d %b %Y, %H:%M"
    } else {
        pattern
    };
    time::format(seconds, pattern)
}

impl Facts {
    /// Reads what there is to say about `subject`, whose bytes are in `file`. Blocks.
    pub(super) fn read(subject: &Subject, file: Option<&Path>, pattern: &str) -> Self {
        let mut facts = Self::default();
        let mut add = |fact| facts.list.push(fact);
        let about = std::fs::symlink_metadata(&subject.path).ok();
        // What a link leads to is what is shown, and the link itself only said.
        let whole = std::fs::metadata(&subject.path).ok().or(about);
        let when = |at: std::io::Result<std::time::SystemTime>| {
            at.ok().map(|at| moment(time::seconds(at), pattern))
        };
        if let Some(at) = whole.as_ref().and_then(|about| when(about.created())) {
            add(Fact::new("Created", at));
        }
        let changed = whole
            .as_ref()
            .and_then(|about| when(about.modified()))
            .or_else(|| {
                let at = subject.modified?.div_euclid(1_000_000_000);
                Some(moment(at, pattern))
            });
        if let Some(at) = changed {
            add(Fact::new("Modified", at));
        }
        if let Some(about) = &whole {
            add(Fact::new("Permissions", rights(about)));
        }
        if subject.link
            && let Ok(to) = std::fs::read_link(&subject.path)
        {
            add(Fact::new("Link to", to.display().to_string()));
        }
        if let Some(file) = file {
            facts.photo(file, pattern);
        }
        if let Some(origin) = origin::read(&subject.path) {
            facts.origin(&origin);
        }
        if !subject.mime.is_empty() {
            facts.list.push(Fact::rare("Kind", &subject.mime));
        }
        if let Some(about) = &whole {
            facts.rare(about, pattern);
        }
        facts
    }

    fn photo(&mut self, file: &Path, pattern: &str) {
        let Some(photo) = exif::read(file) else {
            return;
        };
        if let Some([year, month, day, hour, minute, second]) = photo.taken {
            let taken = i32::try_from(year).ok().and_then(|year| {
                let [month, day, hour, minute, second] =
                    [month, day, hour, minute, second].map(u32::cast_signed);
                time::from_local(year, month, day, hour, minute, second)
            });
            if let Some(taken) = taken {
                self.list.push(Fact::new("Taken", moment(taken, pattern)));
            }
        }
        if let Some(place) = photo.place {
            let said = Said::Web(exif::place(place), exif::map_url(place));
            self.list.push(Fact::of("Place", said));
            self.place = Some(place);
        }
    }

    fn origin(&mut self, origin: &Origin) {
        let parts = [("From", &origin.address), ("Page", &origin.page)];
        for (name, address) in parts {
            let Some(address) = address else { continue };
            let short = origin::short(address);
            // What someone wrote into the file is only a link when it leads to the web.
            let said = if origin::is_web(address) {
                Said::Web(short, address.clone())
            } else {
                Said::Words(short)
            };
            self.list.push(Fact::of(name, said));
        }
    }

    fn rare(&mut self, about: &Metadata, pattern: &str) {
        let mut add = |name, words| self.list.push(Fact::rare(name, words));
        if let Ok(at) = about.accessed() {
            add("Accessed", moment(time::seconds(at), pattern));
        }
        add("Changed", moment(about.ctime(), pattern));
        add("Owner", people::name(people::users(), about.uid()));
        add("Group", people::name(people::groups(), about.gid()));
        add("Links", say::number(about.nlink()));
        add("Inode", about.ino().to_string());
        let device = about.dev();
        add("Device", format!("{}:{}", major(device), minor(device)));
        let taken = about.blocks().saturating_mul(512);
        add("On disk", say::size(taken));
    }
}

/// The two halves of a device's number, as Linux packs them.
fn major(device: u64) -> u64 {
    (device >> 8 & 0xfff) | (device >> 32 & !0xfff)
}

fn minor(device: u64) -> u64 {
    (device & 0xff) | (device >> 12 & 0xffff_ff00)
}

/// "rw-r--r-- (644)".
fn rights(about: &Metadata) -> String {
    let kind = about.file_type();
    let mode = about.mode();
    let words = say::mode(mode, about.is_dir());
    let words = words.get(1..).unwrap_or(&words);
    let end = if kind.is_socket() { " socket" } else { "" };
    format!("{words} ({:o}){end}", mode & 0o7777)
}

/// Everything said of what is shown now, in order.
fn told(app: &App, now: &Now) -> Vec<Fact> {
    let subject = &now.subject;
    let mut all = Vec::new();
    if subject.folder {
        let total = app.engines.totals.get(&subject.path);
        if let Some(total) = total {
            let files = say::count(total.files as usize, "file", "files");
            let folders = say::count(total.folders as usize, "folder", "folders");
            all.push(Fact::new("Size", say::size(total.size)));
            all.push(Fact::new("Holds", format!("{files}, {folders}")));
        }
        if let Some(count) = app.inspect.counted(&subject.path) {
            all.extend(code(&count));
        }
    }
    all.extend(now.show.iter().flat_map(|show| show.facts(app)));
    let place = maia_base::paths::short(subject.path.parent().unwrap_or(&subject.path));
    all.push(Fact::new("Location", place));
    all.extend(now.facts.list.iter().cloned());
    all
}

/// Lines of code, and in which languages.
pub fn code(count: &maia_text::count::Count) -> Vec<Fact> {
    let lines = say::count(count.lines as usize, "line", "lines");
    let more = if count.is_part { "more than " } else { "" };
    let all = count.lines.max(1) as f32;
    let shares = count.languages.iter().map(|share| {
        let part = share.lines as f32 / all;
        (share.name.to_owned(), share.colour, part)
    });
    let shares: Vec<_> = shares.take(MOST_COLOURS).collect();
    let most = shares.first().map(|(name, ..)| name.clone());
    let words = match most {
        Some(name) if shares.len() == 1 => format!("{more}{lines} of {name}"),
        Some(name) => format!("{more}{lines}, most of it {name}"),
        None => format!("{more}{lines}"),
    };
    vec![
        Fact::new("Code", words),
        Fact::of("Languages", Said::Shares(shares)),
    ]
}

/// The facts in a place as wide as `at`, and how high they are: no more than that is.
pub fn facts(app: &App, now: &Now, at: Place) -> (El, f32) {
    let look = &app.look;
    let all = told(app, now);
    let more = app.inspect.options.all_facts;
    let has_rare = all.iter().any(|fact| fact.rare);
    let shown = all.into_iter().filter(|fact| more || !fact.rare);
    let wide = (at.size[0] - 2.0 * EDGE - NAMES).max(40.0);
    let rows: Vec<El> = shown.map(|fact| row(app, &fact, at, wide)).collect();
    let words = if more { "Show less" } else { "Show more" };
    let button = has_rare.then(|| {
        rune::row().h(BUTTON).items_center().pl(NAMES - 12.0).child(
            maia_ui::Button::new(look, at.key("facts/more"), words)
                .kind(maia_ui::Kind::Plain)
                .on_press(|app: &mut App, _: &mut Tx| {
                    let options = &mut app.inspect.options;
                    options.all_facts = !options.all_facts;
                })
                .el(),
        )
    });
    let last = if button.is_some() { BUTTON } else { 0.0 };
    let high = (rows.len() as f32 * ROW + last + 2.0 * PAD).min(at.size[1]);
    let el = rune::col()
        .key(at.key("facts"))
        .size(at.size[0], high)
        .scroll(ScrollSpec::default())
        .px(EDGE)
        .py(PAD)
        .role("group")
        .label("Facts")
        .children(rows)
        .children(button);
    (el, high)
}

fn row(app: &App, fact: &Fact, at: Place, wide: f32) -> El {
    let c = &app.look.colors;
    let said = match &fact.said {
        Said::Words(words) => value(app, words, at, fact.name),
        Said::Web(words, address) => web(app, words, address, at, fact.name),
        Said::Colours(colours) => swatches(app, colours, at),
        Said::Shares(shares) => languages(app, shares, at, wide),
    };
    rune::row()
        .h(ROW)
        .items_center()
        .child(line(fact.name, style::META, c.quiet).w(NAMES))
        .child(said.max_w(wide))
}

fn value(app: &App, words: &str, at: Place, name: &str) -> El {
    let el = line(words.to_owned(), style::META, app.look.colors.ink)
        .key(at.key(&format!("facts/{name}")))
        .truncate()
        .min_w(0.0)
        .shrink()
        .selectable(true);
    // Only what may not fit is said again by a tooltip.
    if words.len() > 24 {
        app.look.told(el, words, &[])
    } else {
        el
    }
}

fn web(app: &App, words: &str, address: &str, at: Place, name: &str) -> El {
    let look = &app.look;
    let link = rune::row()
        .key(at.key(&format!("facts/{name}")))
        .role("link")
        .min_w(0.0)
        .shrink()
        .child(
            line(words.to_owned(), style::META, look.colors.accent_text)
                .truncate()
                .min_w(0.0)
                .shrink(),
        );
    let to = address.to_owned();
    look.told(link, address, &[])
        .cursor(rune::Cursor::Pointer)
        .on_press(move |app: &mut App, _: &mut Tx| app.open_web(&to))
}

fn swatches(app: &App, colours: &[([u8; 3], f32)], at: Place) -> El {
    let look = &app.look;
    let each = colours.iter().enumerate().map(|(number, (colour, share))| {
        let [red, green, blue] = *colour;
        let code = hex(*colour);
        let spot = rune::el()
            .key(at.key(&format!("facts/colour/{number}")))
            .size(18.0, 18.0)
            .radius(look.corner(9.0))
            .fill(Color::srgb_u8(red, green, blue))
            .border(1.0, look.colors.ink.alpha(0.16))
            .role("button")
            .label(format!("Copy {code}"))
            .cursor(rune::Cursor::Pointer)
            .on_press({
                let code = code.clone();
                move |app: &mut App, tx: &mut Tx| {
                    tx.copy(code.clone());
                    app.notices.say(format!("Copied {code}"));
                }
            });
        let percent = (share * 100.0).round().max(1.0);
        look.told(
            spot,
            &format!("{code} · {percent}% of the picture · click to copy"),
            &[],
        )
    });
    rune::row().gap(6.0).items_center().children(each)
}

fn languages(app: &App, shares: &[(String, [u8; 3], f32)], at: Place, wide: f32) -> El {
    let look = &app.look;
    let colour = |[red, green, blue]: [u8; 3]| Color::srgb_u8(red, green, blue);
    let percent = |share: f32| format!("{}%", (share * 100.0).round().max(1.0));
    let parts = shares.iter().map(|(_, tone, share)| {
        let long = (wide * share - 1.0).max(3.0);
        rune::el().h_full().w(long).fill(colour(*tone))
    });
    let words: Vec<String> = shares
        .iter()
        .map(|(name, _, share)| format!("{name} {}", percent(*share)))
        .collect();
    let bar = rune::row()
        .key(at.key("facts/languages"))
        .role("img")
        .size(wide, 8.0)
        .gap(1.0)
        .radius(look.corner(4.0))
        .clip_rounded(look.corner(4.0))
        .fill(look.colors.press)
        .children(parts);
    look.told(bar, &words.join(", "), &[])
}

impl App {
    /// Opens an address in the browser.
    pub fn open_web(&mut self, address: &str) {
        let launcher = std::sync::Arc::clone(&self.engines.launcher);
        let address = address.to_owned();
        self.launching.push(
            self.engines
                .errand(move || launcher.open_address(&address, None).err()),
        );
    }

    /// Opens a file with the program for it, or shows a folder in the panel `id`.
    pub(super) fn open_place(&mut self, id: crate::panels::Id, path: PathBuf, is_folder: bool) {
        if is_folder {
            self.go(id, crate::tab::Moment::new(path));
        } else {
            self.open_files(vec![path]);
        }
    }
}
