//! Sending files to a phone: a code for its camera, and how far it has come.

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use maia_base::say;
use maia_base::tool::Tools;
use maia_base::work::Cancel;
use maia_desktop::phone::{self, Cleaner, Item, Offer, SPAN, Sharing, Status, qr};
use maia_ops::scrub;
use maia_ui::{
    Button, Dialog as Sheet, Look, icons, line, meter, mono, spinner, style, switch, words,
};
use rune::{Color, Cx, El, ImageFilter, Pixels, Tx, WakeKey};

use super::common::sign;
use crate::app::App;
use crate::dialog::{Dialog, News};

const TICK: WakeKey = WakeKey::new(22);
/// How wide and high the code is with its margin.
const CODE: f32 = 216.0;
/// The empty modules all around a code, without which cameras do not find it.
const MARGIN: usize = 4;
/// Files listed by name. The others are counted.
const SEEN: usize = 5;

/// Takes the place out of photos for the phone.
struct Scrubber(Tools);

impl Cleaner for Scrubber {
    fn applies(&self, path: &Path) -> bool {
        scrub::applies(path)
    }

    fn clean(&self, path: &Path) -> Result<Vec<u8>, String> {
        scrub::clean(path, &self.0, &Cancel::new()).map_err(|error| say::error(&error))
    }
}

pub(super) struct Phone {
    items: Vec<Item>,
    /// Folders that cannot be sent here.
    left_out: usize,
    /// Until this goes, files can be fetched.
    sharing: Option<Sharing>,
    status: Status,
    left: Duration,
    /// The code of the address it was made for.
    code: Option<(String, Pixels)>,
    /// Whether photos go without their place.
    clean: bool,
    /// Photos that cannot be cleaned here, and are not sent while that is wanted.
    stuck: usize,
}

impl Phone {
    /// Takes in how it stands, and closes when it is over. Why it never began stays to be read.
    fn heard(&mut self, status: Status, left: Duration) -> News {
        if matches!(status.address, Some(Err(_))) {
            self.sharing = None;
        } else if status.over || left.is_zero() {
            return News::Close;
        }
        if self.news(status, left) {
            News::Some
        } else {
            News::None
        }
    }

    fn news(&mut self, status: Status, left: Duration) -> bool {
        let is_new = status != self.status || left.as_secs() != self.left.as_secs();
        if let Some(Ok(address)) = &status.address
            && self.code.as_ref().is_none_or(|(known, _)| known != address)
        {
            self.code = code(address).map(|pixels| (address.clone(), pixels));
        }
        (self.status, self.left) = (status, left);
        is_new
    }

    /// The code, or what is there until it is.
    fn picture(&self, look: &Look) -> El {
        let c = &look.colors;
        let card = rune::row()
            .size(CODE, CODE)
            .center()
            .radius(look.corner(style::MENU));
        match (&self.status.address, &self.code) {
            (Some(Ok(_)), Some((_, pixels))) => {
                // Every module is as many whole points, so that none is wider than another.
                let side = f32::from(u16::try_from(pixels.size().0).unwrap_or(u16::MAX));
                let side = side * (CODE / side).floor().max(1.0);
                let code = rune::el()
                    .size(side, side)
                    .pixels(pixels)
                    .image_filter(ImageFilter::Nearest)
                    .role("img")
                    .label("The code to point the phone's camera at");
                // Dark on light whatever the theme: that is what cameras look for.
                card.fill(Color::WHITE).child(code)
            }
            (Some(Err(_)), _) => card
                .fill(c.desk)
                .child(rune::icon(&icons::SMARTPHONE, 40.0).color(c.faint)),
            _ => card.fill(c.desk).child(spinner(look, 20.0, c.faint)),
        }
    }

    fn items(&self, look: &Look) -> Option<El> {
        let c = &look.colors;
        let row = |item: &Item| {
            let size = if item.folder {
                "Zip".to_owned()
            } else {
                say::size(item.size)
            };
            rune::row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(sign(look, &item.path, item.folder, 16.0))
                .child(
                    line(item.saved_name(), style::TEXT, c.ink)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(line(size, style::META, c.quiet))
        };
        let more = self
            .items
            .len()
            .checked_sub(SEEN)
            .filter(|more| *more > 0)
            .map(|more| line(format!("and {more} more"), style::TEXT, c.quiet));
        (self.items.len() > 1).then(|| {
            rune::col()
                .w_full()
                .gap(4.0)
                .children(self.items.iter().take(SEEN).map(row))
                .children(more)
        })
    }

    fn place(&self, app: &App) -> Option<El> {
        let look = &app.look;
        let has = self
            .items
            .iter()
            .any(|it| !it.folder && scrub::applies(&it.path));
        if !has {
            return None;
        }
        let words_of = "Leave out where photos were taken, and the camera";
        let row = rune::row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(switch(
                look,
                "phone/clean",
                words_of,
                self.clean,
                |app: &mut App, on, _| app.phone_clean(on),
            ))
            .child(words(words_of, style::TEXT, look.colors.ink).grow(1.0));
        let stuck = (self.clean && self.stuck > 0).then(|| {
            let what = say::count(self.stuck, "photo is", "photos are");
            let why = format!("{what} not sent: cleaning HEIC and raw photos needs exiftool.");
            words(why, style::TEXT, look.colors.quiet)
        });
        Some(rune::col().w_full().gap(4.0).child(row).children(stuck))
    }

    /// The address, and what to do with it.
    fn address(&self, app: &App) -> Vec<El> {
        let look = &app.look;
        let c = &look.colors;
        let address = match &self.status.address {
            None => return Vec::new(),
            Some(Err(why)) => return vec![words(why.clone(), style::TEXT, c.danger)],
            Some(Ok(address)) => address,
        };
        let shown = address.trim_end_matches('/').to_owned();
        let link = copies(
            look,
            "phone/address",
            &shown,
            "Copy Address",
            address.clone(),
        );
        let Some(command) = &self.status.blocked else {
            let how = "Point the phone's camera at the code. It has to be on the same network.";
            return vec![words(how, style::TEXT, c.quiet), link];
        };
        let why = "The firewall turns phones away. This command lets them in:";
        let command = copies(
            look,
            "phone/firewall",
            command,
            "Copy Command",
            command.clone(),
        );
        vec![link, words(why, style::TEXT, c.danger), command]
    }

    fn taken(&self, look: &Look) -> impl Iterator<Item = El> {
        let all = self.items.len();
        let (ink, sign) = (look.colors.ink, look.colors.accent);
        self.status.taken.iter().map(move |(device, whole)| {
            let said = format!("{device} has {whole} of {all}");
            rune::row()
                .gap(8.0)
                .items_center()
                .child(rune::icon(&icons::CIRCLE_CHECK, 16.0).color(sign))
                .child(line(said, style::TEXT, ink))
        })
    }
}

/// Text in the letters of code that is copied when it is pressed.
fn copies(look: &Look, key: &str, shown: &str, what: &str, whole: String) -> El {
    let c = &look.colors;
    let row = rune::row()
        .key(key.to_owned())
        .w_full()
        .min_h(style::HIGH)
        .px(10.0)
        .py(6.0)
        .gap(8.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("button")
        .child(mono(look, shown).wrap().grow(1.0).min_w(0.0))
        .child(rune::icon(&icons::COPY, 14.0).color(c.quiet));
    look.told(look.answers(row, Some(c.field)), what, &[])
        .label(format!("{what}: {shown}"))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            tx.copy(whole.clone());
            app.notices.say("Copied");
        })
}

/// The code for `text`, one pixel for each module, dark on white with its margin.
fn code(text: &str) -> Option<Pixels> {
    let code = qr::Code::new(text.as_bytes())?;
    let side = code.side() + 2 * MARGIN;
    let modules = (0..side).flat_map(|y| (0..side).map(move |x| (x, y)));
    let bytes: Vec<u8> = modules
        .flat_map(|(x, y)| {
            let at = x.checked_sub(MARGIN).zip(y.checked_sub(MARGIN));
            let within = at.filter(|(x, y)| *x < code.side() && *y < code.side());
            let dark = within.is_some_and(|(x, y)| code.is_dark(x, y));
            let ink = if dark { 16 } else { 255 };
            [ink, ink, ink, 255]
        })
        .collect();
    let side = u32::try_from(side).ok()?;
    Some(Pixels::from_rgba(side, side, bytes))
}

impl Dialog for Phone {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let title = match self.items.as_slice() {
            [one] => one.saved_name(),
            many => say::count(many.len(), "item", "items"),
        };
        let size: u64 = self.items.iter().map(|item| item.size).sum();
        let about = if size > 0 {
            format!("To a phone, {}", say::size(size))
        } else {
            "To a phone".to_owned()
        };
        let left_out = (self.left_out > 0).then(|| {
            let what = say::count(self.left_out, "folder is", "folders are");
            let why = format!("{what} left out: sending folders needs bsdtar.");
            words(why, style::TEXT, c.quiet)
        });
        let side = rune::col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(12.0)
            .children(self.address(app))
            .children(self.items(look))
            .children(self.place(app))
            .children(left_out)
            .children(self.taken(look));
        let narrow = cx.window_size().0 < 560.0;
        let both = if narrow {
            rune::col().w_full().gap(16.0).items_center()
        } else {
            rune::row().w_full().gap(20.0).items_start()
        };
        let both = both.child(self.picture(look)).child(side);
        let left = matches!(self.status.address, Some(Ok(_))).then(|| {
            let seconds = self.left.as_secs();
            let share = self.left.as_secs_f32() / SPAN.as_secs_f32();
            let words = format!("{}:{:02}", seconds / 60, seconds % 60);
            rune::row()
                .grow(1.0)
                .gap(12.0)
                .items_center()
                .child(rune::row().w(160.0).child(meter(look, share, c.accent)))
                .child(line(format!("{words} left"), style::META, c.quiet))
        });
        let stop = if matches!(self.status.address, Some(Err(_))) {
            "Close"
        } else {
            "Stop Sending"
        };
        Sheet::new(look, "phone", title)
            .icon(&icons::SMARTPHONE)
            .about(about)
            .width(580.0)
            .body([both])
            .foot(
                left.into_iter().chain([
                    rune::spacer(),
                    Button::new(look, "phone/stop", stop)
                        .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                        .el(),
                ]),
            )
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        let Some(sharing) = &self.sharing else {
            return News::None;
        };
        let news = self.heard(sharing.status(), sharing.left());
        if self.sharing.is_some() {
            // On to the next whole second.
            let rest = Duration::from_nanos(u64::from(self.left.subsec_nanos()) + 1_000_000);
            tx.wake_after_key(TICK, rest);
        }
        if matches!(news, News::Close) {
            app.notices.say("Nothing is sent to the phone any more");
        }
        news
    }
}

impl App {
    /// Offers what is chosen to a phone for five minutes.
    pub(super) fn send_to_phone(&mut self) {
        if self.chosen_on_disk("Choose what to send first").is_none() {
            return;
        }
        let tab = self.tab();
        let ids = tab.choice.targets(&tab.view);
        let items: Vec<Item> = ids
            .into_iter()
            .filter_map(|id| {
                let item = tab.item(id)?;
                let folder = item.is_folder();
                Some(Item {
                    path: tab.path_of(id)?,
                    folder,
                    size: if folder { 0 } else { item.size() },
                })
            })
            .collect();
        let Some((offer, left_out)) = self.offer(items) else {
            return self.notices.complain("Sending folders needs bsdtar");
        };
        let items = offer.items.clone();
        let sharing = share(offer, self);
        self.show_phone(items, left_out, sharing);
    }

    /// What can be sent of `items`, and how many folders cannot. `None` when nothing can.
    fn offer(&self, mut items: Vec<Item>) -> Option<(Offer, usize)> {
        let tools = self.engines.around.tools.clone();
        let all = items.len();
        if !phone::can_zip(&tools) {
            items.retain(|item| !item.folder);
        }
        let left_out = all - items.len();
        (!items.is_empty()).then(|| {
            let offer = Offer {
                items,
                clean: self.settings.share_without_place,
                cleaner: Arc::new(Scrubber(tools.clone())),
                temporary: self.passing_folder(),
                tools,
            };
            (offer, left_out)
        })
    }

    pub(super) fn show_phone(
        &mut self,
        items: Vec<Item>,
        left_out: usize,
        sharing: Option<Sharing>,
    ) {
        let tools = &self.engines.around.tools;
        let photos = items.iter().filter(|it| !it.folder);
        let photos = photos.filter(|it| scrub::applies(&it.path));
        let stuck = photos
            .filter(|it| !scrub::possible(&it.path, tools))
            .count();
        // Nothing is waited for where nothing answers.
        let nobody = sharing
            .is_none()
            .then(|| Err("No phone can be reached".into()));
        let status = Status {
            address: nobody,
            ..Status::default()
        };
        self.show(Phone {
            items,
            left_out,
            sharing,
            status,
            left: SPAN,
            code: None,
            clean: self.settings.share_without_place,
            stuck,
        });
    }

    /// Shows `status` as if it had come, for pictures and tests.
    #[cfg(any(test, feature = "pictures"))]
    pub(super) fn phone_says(&mut self, status: Status, left: Duration) {
        if let Some(open) = self.dialog_as::<Phone>() {
            open.news(status, left);
        }
    }

    fn phone_clean(&mut self, on: bool) {
        if let Some(open) = self.dialog_as::<Phone>() {
            open.clean = on;
            if let Some(sharing) = &open.sharing {
                sharing.set_clean(on);
            }
        }
        self.settings.share_without_place = on;
        self.keep_settings();
    }
}

/// Begins to answer phones. Tests have no network.
fn share(offer: Offer, app: &App) -> Option<Sharing> {
    (!cfg!(test)).then(|| Sharing::start(offer, app.engines.bell.wake()))
}
