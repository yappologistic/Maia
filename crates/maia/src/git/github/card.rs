//! Who the person is.

use maia_base::say;
use maia_git::github::{Badge, Person, Profile};
use maia_ui::{Look, icons, line, style, words};
use rune::{Color, El, Icon, Tx};

use crate::app::App;
use crate::git::faces::disc;

const PICTURE: f32 = 96.0;
/// The picture is asked for at twice the size it has on screen, for sharp ones.
const SHARP: f32 = 2.0;

/// A colour from its red, green and blue.
fn color([red, green, blue]: [u8; 3]) -> Color {
    Color::srgb_u8(red, green, blue)
}

fn face(app: &App, person: (&str, &str), address: &str, size: f32) -> El {
    let faces = app.git.github.faces.as_ref();
    let picture = faces.and_then(|faces| faces.at(address, (size * SHARP) as u32));
    disc(&app.look, picture.as_ref(), person, size)
}

fn title(profile: &Profile) -> &str {
    if profile.name.is_empty() {
        &profile.login
    } else {
        &profile.name
    }
}

fn handle(profile: &Profile) -> String {
    let login = format!("@{}", profile.login);
    if profile.pronouns.is_empty() {
        login
    } else {
        format!("{login} \u{b7} {}", profile.pronouns)
    }
}

/// Something that opens a page of GitHub's.
fn link(look: &Look, key: String, told: &str, address: String, el: El) -> El {
    let el = el.key(key).role("link");
    look.answers(look.told(el, told, &[]), None)
        .on_press(move |app: &mut App, _: &mut Tx| app.open_web(&address))
}

/// The name of a part of the card.
fn head(look: &Look, name: &str) -> El {
    line(name.to_owned(), style::HEAD, look.colors.quiet)
        .role("heading")
        .mt(24.0)
        .mb(8.0)
}

/// All of it, in a column of its own.
pub fn whole(app: &App, profile: &Profile, width: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let own = (profile.login.as_str(), title(profile));
    let page = format!("https://github.com/{}", profile.login);
    let picture = link(
        look,
        "github/self".into(),
        "Open Your Profile on GitHub",
        page,
        rune::el()
            .size(PICTURE, PICTURE)
            .radius(PICTURE / 2.0)
            .child(face(app, own, &profile.picture, PICTURE)),
    );
    let text = |text: &str, font, ink| words(text.to_owned(), font, ink).w_full();
    let status = (!profile.status.is_empty()).then(|| {
        rune::row()
            .w_full()
            .mt(8.0)
            .gap(8.0)
            .child(
                rune::row()
                    .h(18.0)
                    .items_center()
                    .child(maia_ui::dot(c.good, 6.0)),
            )
            .child(
                words(profile.status.clone(), style::META, c.quiet)
                    .grow(1.0)
                    .min_w(0.0),
            )
    });
    let bio = (!profile.bio.is_empty()).then(|| text(&profile.bio, style::TEXT, c.ink).mt(12.0));
    rune::col()
        .w(width)
        .pt(24.0)
        .pb(24.0)
        .items_start()
        .child(picture)
        .child(text(title(profile), style::TITLE, c.ink).mt(12.0))
        .child(text(&handle(profile), style::META, c.quiet).mt(2.0))
        .children(status)
        .children(bio)
        .child(facts(look, profile, width))
        .child(people(app, profile))
        .children(badges(look, profile))
        .children(organisations(app, profile))
        .children(languages(look, profile, width))
}

/// Where, with whom, their website, and since when.
fn facts(look: &Look, profile: &Profile, width: f32) -> El {
    let c = &look.colors;
    let fact = |icon: &'static Icon, words: &str, ink| {
        rune::row()
            .max_w(width)
            .h(24.0)
            .gap(8.0)
            .items_center()
            .child(rune::icon(icon, 14.0).color(c.quiet))
            .child(line(words.to_owned(), style::META, ink).shrink().min_w(0.0))
    };
    let site = (!profile.website.is_empty()).then(|| {
        let address = if profile.website.contains("://") {
            profile.website.clone()
        } else {
            format!("https://{}", profile.website)
        };
        let shown = address.split_once("://").map_or(&*address, |it| it.1);
        let shown = shown.trim_end_matches('/').to_owned();
        let row = fact(&icons::GLOBE, &shown, c.accent_text).radius(look.corner(style::TINY));
        link(look, "github/site".into(), &shown, address, row)
    });
    let plain = |icon, words: &str| (!words.is_empty()).then(|| fact(icon, words, c.ink));
    let joined = profile.joined();
    rune::col()
        .mt(12.0)
        .items_start()
        .children(plain(&icons::MAP_PIN, &profile.location))
        .children(plain(&icons::BRIEFCASE, &profile.company))
        .children(site)
        .children(plain(
            &icons::CALENDAR_DAYS,
            joined.as_deref().unwrap_or_default(),
        ))
}

fn counts(profile: &Profile) -> String {
    let followers = if profile.followers == 1 {
        "follower"
    } else {
        "followers"
    };
    let (many, following) = (
        say::number(profile.followers),
        say::number(profile.following),
    );
    format!("{many} {followers} \u{b7} {following} following")
}

/// Who follows them, and how many.
fn people(app: &App, profile: &Profile) -> El {
    let look = &app.look;
    let c = &look.colors;
    let faces = profile.faces.iter().enumerate().map(|(at, person)| {
        rune::row()
            .size(22.0, 22.0)
            .center()
            .radius(11.0)
            .fill(c.sheet)
            .ml(if at == 0 { 0.0 } else { -6.0 })
            .child(face(
                app,
                (&person.login, &person.login),
                &person.picture,
                18.0,
            ))
    });
    let row = rune::col()
        .mt(12.0)
        .py(2.0)
        .gap(6.0)
        .items_start()
        .radius(look.corner(style::TINY))
        .children((!profile.faces.is_empty()).then(|| rune::row().children(faces)))
        .child(line(counts(profile), style::META, c.ink));
    let told = format!("{}, open your followers on GitHub", counts(profile));
    link(
        look,
        "github/followers".into(),
        &told,
        profile.followers_address(),
        row,
    )
}

fn badges(look: &Look, profile: &Profile) -> Option<El> {
    let badges = profile.badges.iter().map(|badge| {
        let address = profile.badge_address(badge);
        let key = format!("github/badge/{}", badge.id);
        link(look, key, &badge.label(), address, medal(look, badge))
    });
    (!profile.badges.is_empty()).then(|| {
        rune::col()
            .child(head(look, "Achievements"))
            .child(rune::row().flex_wrap().gap(10.0).children(badges))
    })
}

/// What stands for an achievement; one that is newer than this list has its first letter.
fn sign(id: &str) -> Option<&'static Icon> {
    Some(match id {
        "pull-shark" => &icons::GIT_PULL_REQUEST,
        "starstruck" => &icons::STAR,
        "quickdraw" => &icons::ZAP,
        "yolo" => &icons::ROCKET,
        "pair-extraordinaire" => &icons::USERS,
        "galaxy-brain" => &icons::SPARKLES,
        "public-sponsor" | "heart-on-your-sleeve" => &icons::HEART,
        "open-sourcerer" => &icons::WAND_SPARKLES,
        "arctic-code-vault-contributor" => &icons::ARCHIVE,
        _ => return None,
    })
}

fn medal(look: &Look, badge: &Badge) -> El {
    let c = &look.colors;
    let inner = if let Some(icon) = sign(&badge.id) {
        rune::icon(icon, 16.0).color(Color::WHITE)
    } else {
        let first = badge.name.chars().next().map(String::from);
        line(first.unwrap_or_default(), style::LABEL, Color::WHITE).a11y_hidden()
    };
    let disc = rune::row()
        .size(34.0, 34.0)
        .center()
        .radius(17.0)
        .fill(color(badge.colour()))
        .border(2.5, color(badge.tier.colour()))
        .child(inner);
    let count = (badge.count > 1).then(|| {
        rune::row()
            .pin(None, None, Some(-5.0), Some(-4.0))
            .h(15.0)
            .px(4.0)
            .center()
            .radius(7.5)
            .fill(c.ink)
            .border(1.0, c.sheet)
            .child(line(format!("\u{d7}{}", badge.count), style::SMALL, c.sheet).a11y_hidden())
    });
    rune::el()
        .size(34.0, 34.0)
        .radius(17.0)
        .child(disc)
        .children(count)
}

fn organisations(app: &App, profile: &Profile) -> Option<El> {
    let look = &app.look;
    let each = |of: &Person| {
        let picture = rune::el().size(28.0, 28.0).radius(14.0).child(face(
            app,
            (&of.login, &of.login),
            &of.picture,
            28.0,
        ));
        let key = format!("github/of/{}", of.login);
        link(look, key, &of.login, of.address(), picture)
    };
    (!profile.organisations.is_empty()).then(|| {
        rune::col().child(head(look, "Organisations")).child(
            rune::row()
                .flex_wrap()
                .gap(8.0)
                .children(profile.organisations.iter().map(each)),
        )
    })
}

fn languages(look: &Look, profile: &Profile, width: f32) -> Option<El> {
    let c = &look.colors;
    let all = &profile.languages;
    let share = |share: f32| format!("{:.0} %", share * 100.0);
    let parts = all.iter().map(|it| {
        rune::el()
            .w((width * it.share).max(2.0))
            .shrink()
            .h_full()
            .fill(color(it.colour))
    });
    let bar = rune::row()
        .w(width)
        .h(8.0)
        .gap(1.0)
        .radius(4.0)
        .clip_rounded(4.0)
        .a11y_hidden()
        .children(parts);
    let names = all.iter().map(|it| {
        rune::row()
            .w_full()
            .h(22.0)
            .gap(8.0)
            .items_center()
            .child(maia_ui::dot(color(it.colour), 8.0))
            .child(
                line(it.name.clone(), style::META, c.ink)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(line(share(it.share), style::META, c.quiet))
    });
    (!all.is_empty()).then(|| {
        rune::col()
            .w(width)
            .child(head(look, "Languages"))
            .child(bar.mb(6.0))
            .children(names)
    })
}

/// The most of it, over the year in a narrow panel.
pub fn short(app: &App, profile: &Profile, width: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let own = (profile.login.as_str(), title(profile));
    let page = format!("https://github.com/{}", profile.login);
    let picture = link(
        look,
        "github/self".into(),
        "Open Your Profile on GitHub",
        page,
        rune::el()
            .size(48.0, 48.0)
            .radius(24.0)
            .child(face(app, own, &profile.picture, 48.0)),
    );
    let counts = line(counts(profile), style::META, c.quiet)
        .shrink()
        .min_w(0.0);
    let followers = link(
        look,
        "github/followers".into(),
        &format!("{}, open your followers on GitHub", self::counts(profile)),
        profile.followers_address(),
        rune::row()
            .h(24.0)
            .max_w(width - 64.0)
            .items_center()
            .radius(look.corner(style::TINY))
            .child(counts),
    );
    let who = rune::col()
        .grow(1.0)
        .min_w(0.0)
        .items_start()
        .child(line(title(profile).to_owned(), style::SECTION, c.ink).max_w(width - 64.0))
        .child(line(handle(profile), style::META, c.quiet).max_w(width - 64.0))
        .child(followers);
    rune::row()
        .w(width)
        .pt(16.0)
        .gap(16.0)
        .child(picture)
        .child(who)
}
