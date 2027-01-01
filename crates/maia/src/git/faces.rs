//! The people of a history: their pictures from GitHub when those are wanted, else a disc of
//! their own colour with their initials.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_git::Repository;
use maia_git::github::Pictures;
use maia_git::people;
use maia_ui::{Look, style};
use rune::{Color, El, Pixels, SurfaceFit, TextStyle};

use crate::engines::Engines;

/// Pictures that are ready to draw: many screens of people at some tens of kilobytes each.
const MOST: usize = 400;
/// The longest side of a small one, enough for twice its size on screen.
const SMALL: u32 = 96;

/// Decodes a picture to one of at most so many pixels across, on a thread of its own.
type Decode = dyn Fn(Arc<[u8]>, u32) -> Receiver<Option<Pixels>>;

/// The colours people are told apart by, on light and on dark.
const HUES: [[u32; 2]; people::HUES] = [
    [0x0035_84e4, 0x0062_a0ea],
    [0x0021_90a4, 0x004f_c1d4],
    [0x002e_9e6b, 0x0057_c795],
    [0x005b_8c2a, 0x008f_c25a],
    [0x00a8_7a00, 0x00e0_b43a],
    [0x00c8_6414, 0x00f0_9a50],
    [0x00c4_4040, 0x00f0_7f7f],
    [0x00b8_3f86, 0x00e6_84bb],
    [0x0083_4fc0, 0x00b7_8ce8],
    [0x006f_6a80, 0x00a9_a4bc],
];

enum Face {
    /// It is being decoded.
    Coming(Receiver<Option<Pixels>>),
    Here(Pixels),
    /// What came is no picture.
    None,
}

/// The pictures of people, and those still on their way.
pub struct Faces(RefCell<Inner>);

struct Inner {
    pictures: Pictures,
    /// By where the bytes are, which stay the same as long as they are kept.
    ready: HashMap<usize, (Arc<[u8]>, Face)>,
    /// A thread that decodes, and the window to wake.
    decode: Box<Decode>,
}

impl Faces {
    /// Off until [`Self::poll`] says otherwise.
    pub fn new(engines: &Engines) -> Self {
        let folder = engines.around.ours.join("people");
        let pool = Arc::clone(&engines.long);
        let wake = engines.bell.wake();
        let decode = move |bytes: Arc<[u8]>, size: u32| {
            let (send, answer) = std::sync::mpsc::channel();
            let wake = wake.clone();
            pool.run(move || {
                let picture = maia_media::picture::decode(&bytes, size);
                let pixels = picture.map(|picture| pixels(&picture.pixels));
                if send.send(pixels).is_ok() {
                    wake.wake();
                }
            });
            answer
        };
        Self(RefCell::new(Inner {
            pictures: Pictures::new(folder, &engines.around.tools, engines.bell.wake()),
            ready: HashMap::new(),
            decode: Box::new(decode),
        }))
    }

    /// Switches them on or off as `on` says. True when someone on screen may look different.
    pub fn poll(&mut self, on: bool) -> bool {
        let inner = self.0.get_mut();
        let turned = inner.pictures.is_on() != on;
        inner.pictures.switch(on);
        if !on {
            inner.ready.clear();
            return turned;
        }
        let mut is_new = turned | inner.pictures.poll();
        for (_, face) in inner.ready.values_mut() {
            let Face::Coming(answer) = face else { continue };
            *face = match answer.try_recv() {
                Ok(Some(pixels)) => Face::Here(pixels),
                Ok(None) | Err(TryRecvError::Disconnected) => Face::None,
                Err(TryRecvError::Empty) => continue,
            };
            is_new = true;
        }
        is_new
    }

    /// The disc of a commit's author, `who` by address and name, with their picture once there is
    /// one.
    pub fn author(
        &self,
        look: &Look,
        who: (&str, &str),
        commit: &str,
        of: &Repository,
        size: f32,
    ) -> El {
        let picture = self.of_author(who.0, commit, of);
        disc(look, picture.as_ref(), who, size)
    }

    /// The picture of a commit's author, once there is one.
    pub fn of_author(&self, email: &str, commit: &str, of: &Repository) -> Option<Pixels> {
        let mut inner = self.0.borrow_mut();
        let bytes = inner.pictures.of_author(email, commit, of);
        inner.ready(bytes, SMALL)
    }

    /// The picture at an address of GitHub's, `size` pixels across.
    pub fn at(&self, address: &str, size: u32) -> Option<Pixels> {
        let mut inner = self.0.borrow_mut();
        let bytes = inner.pictures.at(address, size);
        inner.ready(bytes, size.max(SMALL))
    }
}

impl Inner {
    fn ready(&mut self, bytes: Option<Arc<[u8]>>, size: u32) -> Option<Pixels> {
        let bytes = bytes?;
        let key = bytes.as_ptr() as usize;
        if !self.ready.contains_key(&key) {
            if self.ready.len() >= MOST {
                self.ready.clear();
            }
            let coming = Face::Coming((self.decode)(Arc::clone(&bytes), size));
            self.ready.insert(key, (bytes, coming));
        }
        match self.ready.get(&key) {
            Some((_, Face::Here(pixels))) => Some(pixels.clone()),
            _ => None,
        }
    }
}

/// A picture that was read, as the window draws it.
pub fn pixels(of: &maia_media::Pixels) -> Pixels {
    Pixels::from_shared(of.width(), of.height(), Arc::clone(of.rgba()))
}

/// A person's own colour.
pub fn hue(look: &Look, email: &str, name: &str) -> Color {
    let hues = HUES.get(people::hue(email, name)).copied();
    look.colors.either(hues.unwrap_or_default())
}

/// The disc of a person, `size` points across: their picture, or their initials.
pub fn disc(look: &Look, picture: Option<&Pixels>, who: (&str, &str), size: f32) -> El {
    let disc = rune::el()
        .size(size, size)
        .radius(size / 2.0)
        .clip_rounded(size / 2.0)
        .center()
        .a11y_hidden();
    if let Some(picture) = picture {
        return disc.child(
            rune::el()
                .size(size, size)
                .pixels_fit(picture, SurfaceFit::Fill),
        );
    }
    let (email, name) = who;
    let own = hue(look, email, name);
    let font = TextStyle {
        size: (size * 0.4).round().max(8.0),
        ..style::HEAD.lh(size)
    };
    let tint = if look.colors.dark { 0.28 } else { 0.16 };
    let (ground, ink) = look.own_tint(own, tint);
    disc.fill(ground).child(
        rune::text(people::initials(name))
            .font(font)
            .color(ink)
            .nowrap(),
    )
}
