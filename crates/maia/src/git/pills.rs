//! The names that stand on a commit, as pills: branches, those of remotes, tags.

use maia_git::history::RefKind;
use maia_ui::{Look, icons, line, style};
use rune::{Color, El, Icon};

use super::reader::Ref;

/// A name is cut in the middle where it is wider than this.
const WIDEST: f32 = 168.0;

fn sign(kind: RefKind) -> Option<&'static Icon> {
    match kind {
        RefKind::Head => None,
        RefKind::Branch => Some(&icons::GIT_BRANCH),
        RefKind::Remote => Some(&icons::CLOUD),
        RefKind::Tag => Some(&icons::TAG),
    }
}

/// What a pill is, for a screen reader and a tooltip.
fn told(of: &Ref) -> String {
    let what = match of.kind {
        RefKind::Head => format!("{}, the current branch", of.name),
        RefKind::Branch => format!("Branch {}", of.name),
        RefKind::Remote => format!("{} on its remote", of.name),
        RefKind::Tag => format!("Tag {}", of.name),
    };
    if of.on_remotes.is_empty() {
        what
    } else {
        format!("{what}, also on {}", of.on_remotes.join(", "))
    }
}

/// How much of the accent is in the ground of a branch.
const TINT: f32 = 0.14;

/// One name.
pub fn pill(look: &Look, of: &Ref) -> El {
    let c = &look.colors;
    let (ground, ink): (Option<Color>, Color) = match of.kind {
        RefKind::Head => (Some(c.accent), c.on_accent),
        RefKind::Branch => {
            let (ground, ink) = look.own_tint(c.accent, TINT);
            (Some(ground), ink)
        }
        RefKind::Remote | RefKind::Tag => (None, c.quiet),
    };
    let sign = sign(of.kind).map(|icon| rune::icon(icon, 11.0).color(ink));
    // The branch is at the same place there.
    let also = (!of.on_remotes.is_empty()).then(|| rune::icon(&icons::CLOUD, 11.0).color(ink));
    let pill = rune::row()
        .h(18.0)
        .px(6.0)
        .gap(4.0)
        .items_center()
        .radius(look.corner(style::TINY))
        .children(sign)
        .child(
            line(of.name.clone(), style::SMALL, ink)
                .truncate_middle()
                .max_w(WIDEST),
        )
        .children(also);
    let pill = match ground {
        Some(ground) => pill.fill(ground),
        None => pill.border(1.0, c.edge),
    };
    look.told(pill, &told(of), &[])
}

/// As many of them as `most`, and how many more there are.
pub fn pills(look: &Look, all: &[Ref], most: usize) -> Vec<El> {
    let mut shown: Vec<El> = all.iter().take(most).map(|of| pill(look, of)).collect();
    let more = all.get(most..).unwrap_or_default();
    if !more.is_empty() {
        let names: Vec<String> = more.iter().map(told).collect();
        let count = line(format!("+{}", more.len()), style::SMALL, look.colors.quiet);
        shown.push(look.told(count, &names.join(", "), &[]));
    }
    shown
}
