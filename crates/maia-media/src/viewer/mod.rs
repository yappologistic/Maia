//! The pictures of a folder one after the other, as large as the window: which one is shown,
//! how it is zoomed, what is compared and when the next one comes.
//!
//! The picture that is shown is asked for first and its neighbours after it, so that the next
//! one is there when it is gone to. Nothing here ticks: [`Viewer::next_in`] says when there is
//! something new to draw.

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use maia_base::Wake;

use crate::animation::{self, Animation};
use crate::calendar::Shot;
use crate::camera::{Camera, Fit, Original, Place};
use crate::colours::Colours;
use crate::pixels::Pixels;
use crate::thumbnail::{Thumbnails, Wanted, side_for};

/// How long each picture stays while they change by themselves.
const SLIDE: Duration = Duration::from_secs(4);
/// How long one takes to fade into the next then.
const FADE: Duration = Duration::from_millis(350);
/// How long the name stays after the pointer last moved.
const NAMED: Duration = Duration::from_secs(2);
/// The smallest zoom, and the largest in pixels of the screen for one of the picture.
const SMALLEST_ZOOM: f32 = 0.1;
const LARGEST_PIXEL: f32 = 16.0;

/// A picture as there is one now.
#[derive(Clone, Debug)]
pub enum Sight {
    /// It is being read.
    Loading,
    /// It cannot be shown.
    Failed,
    /// Here it is.
    Ready(Seen),
}

/// A picture to be drawn.
#[derive(Clone, Debug)]
pub struct Seen {
    /// Another number for every other picture: what a texture can be known by.
    pub id: u64,
    /// Its pixels, as many as there are by now. Sharper ones may follow.
    pub pixels: Pixels,
    /// What it was read from.
    pub of: Original,
    /// Its colours, for what is painted around it.
    pub colours: Option<Arc<Colours>>,
}

/// Everything there is to draw.
#[derive(Clone, Debug)]
pub struct Scene {
    /// The picture that was gone to.
    pub current: Sight,
    /// The one before, while it fades, and how much of it is still seen, from 1 to 0.
    pub fading: Option<(Seen, f32)>,
    /// The one it is compared with.
    pub pinned: Option<Sight>,
}

/// How two pictures are compared.
#[derive(Clone, Debug, PartialEq)]
pub enum Compare {
    /// Next to each other, this one on the left.
    Beside(Shot),
    /// Over each other: this one is seen left of the line, which is so far across, from 0 to 1.
    Over(Shot, f32),
}

impl Compare {
    /// The picture that was pinned.
    pub fn pinned(&self) -> &Shot {
        match self {
            Self::Beside(shot) | Self::Over(shot, _) => shot,
        }
    }

    fn pinned_mut(&mut self) -> &mut Shot {
        match self {
            Self::Beside(shot) | Self::Over(shot, _) => shot,
        }
    }
}

/// What is looked at.
#[derive(Debug)]
pub struct Viewer {
    pictures: Vec<Shot>,
    at: usize,
    /// How the picture lies, and the pinned one with it: two of the same size match pixel for
    /// pixel.
    pub camera: Camera,
    compare: Option<Compare>,
    /// When the next picture comes, while they change by themselves.
    slide: Option<Instant>,
    fading: Option<(Shot, Instant)>,
    /// When the pointer last moved or a key was pressed.
    stirred: Instant,
    /// Those removed, the latest last, with where each was.
    removed: Vec<(usize, Shot)>,
    animation: Option<(Shot, Animation)>,
    /// What the frames of one that moves may take in memory.
    budget: usize,
    wake: Wake,
}

impl Viewer {
    /// Opens `pictures` at the place `at`. None without pictures. `budget` is what the frames
    /// of one that moves may take, in bytes.
    pub fn new(
        pictures: Vec<Shot>,
        at: usize,
        now: Instant,
        budget: usize,
        wake: Wake,
    ) -> Option<Self> {
        let last = pictures.len().checked_sub(1)?;
        Some(Self {
            pictures,
            at: at.min(last),
            camera: Camera::default(),
            compare: None,
            slide: None,
            fading: None,
            stirred: now,
            removed: vec![],
            animation: None,
            budget,
            wake,
        })
    }

    /// The pictures, in the order they come.
    pub fn pictures(&self) -> &[Shot] {
        &self.pictures
    }

    /// The place of the picture that is shown.
    pub fn at(&self) -> usize {
        self.at
    }

    /// The picture that is shown. None once all were removed.
    pub fn current(&self) -> Option<&Shot> {
        self.pictures.get(self.at)
    }

    /// Has the pictures before and after the one that is shown read as well, so that they are
    /// there when they are looked at.
    pub fn read_ahead(&mut self, before: Option<Shot>, after: Option<Shot>) {
        let Some(shown) = self.current().cloned() else {
            return;
        };
        self.at = usize::from(before.is_some());
        self.pictures = before.into_iter().chain([shown]).chain(after).collect();
    }

    /// Goes to another picture. It fits the window.
    pub fn go_to(&mut self, to: usize, now: Instant) {
        if to == self.at || to >= self.pictures.len() {
            return;
        }
        self.fading = None;
        self.at = to;
        self.camera = Camera::default();
        if self.slide.is_some() {
            self.slide = Some(now + SLIDE);
        }
    }

    /// Goes so many pictures on, or back, and stops at the ends.
    pub fn step(&mut self, by: isize, now: Instant) {
        let last = self.pictures.len().saturating_sub(1);
        self.go_to(self.at.saturating_add_signed(by).min(last), now);
    }

    /// Lets the pictures change by themselves, or stops that.
    pub fn toggle_slides(&mut self, now: Instant) {
        self.slide = match self.slide {
            Some(_) => None,
            None => Some(now + SLIDE),
        };
    }

    /// Whether the pictures change by themselves.
    pub fn is_sliding(&self) -> bool {
        self.slide.is_some()
    }

    /// The pointer moved or a key was pressed: the name shows again.
    pub fn stir(&mut self, now: Instant) {
        self.stirred = now;
    }

    /// Whether somebody was there lately, so that the name shows.
    pub fn is_stirred(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.stirred) < NAMED
    }

    /// Zooms by `factor` around `point`, which is counted from the middle of `place`. `of` is
    /// the picture.
    pub fn zoom(&mut self, factor: f32, point: [f32; 2], place: &Place, of: Original) {
        let most = LARGEST_PIXEL * Self::actual(place, of);
        let limits = [SMALLEST_ZOOM, most.max(1.0)];
        self.camera.zoom_around(factor, point, limits);
    }

    /// Shows one pixel of the picture for one of the screen.
    pub fn zoom_to_pixels(&mut self, place: &Place, of: Original) {
        self.camera.zoom = Self::actual(place, of);
    }

    /// Changes between a picture that fits and one pixel for one.
    pub fn toggle_zoom(&mut self, place: &Place, of: Original) {
        let fits = (self.camera.zoom - 1.0).abs() < 1e-3;
        self.camera = Camera::default();
        if fits {
            self.zoom_to_pixels(place, of);
        }
    }

    /// The zoom at which pixels match.
    fn actual(place: &Place, of: Original) -> f32 {
        place.scale(of, Fit::Actual) / place.scale(of, Fit::Inside)
    }

    /// What the picture is compared with.
    pub fn compare(&self) -> Option<&Compare> {
        self.compare.as_ref()
    }

    /// Whether two pictures are next to each other.
    pub fn is_beside(&self) -> bool {
        matches!(self.compare, Some(Compare::Beside(_)))
    }

    /// Pins the picture that is shown to the left, to compare others with it, or ends that.
    pub fn toggle_pin(&mut self) {
        self.compare = match self.compare.take() {
            Some(_) => None,
            None => self.current().cloned().map(Compare::Beside),
        };
        self.camera = Camera::default();
    }

    /// Changes between two pictures next to each other and over each other, and pins the one
    /// that is shown when none is.
    pub fn toggle_wipe(&mut self) {
        self.compare = match self.compare.take() {
            Some(Compare::Over(shot, _)) => Some(Compare::Beside(shot)),
            Some(Compare::Beside(shot)) => Some(Compare::Over(shot, 0.5)),
            None => self.current().cloned().map(|shot| Compare::Over(shot, 0.5)),
        };
        self.camera = Camera::default();
    }

    /// Moves the line between two pictures over each other, from 0 to 1.
    pub fn move_line(&mut self, to: f32) {
        if let Some(Compare::Over(_, line)) = &mut self.compare {
            *line = to.clamp(0.0, 1.0);
        }
    }

    /// Takes the picture that is shown out, because it went to the trash.
    pub fn remove(&mut self) -> Option<Shot> {
        self.current()?;
        let shot = self.pictures.remove(self.at);
        self.removed.push((self.at, shot.clone()));
        if self
            .compare
            .as_ref()
            .is_some_and(|compare| compare.pinned().path == shot.path)
        {
            self.compare = None;
        }
        self.at = self.at.min(self.pictures.len().saturating_sub(1));
        self.fading = None;
        self.camera = Camera::default();
        Some(shot)
    }

    /// Puts one that was removed back where it was and shows it. False when it was not one.
    pub fn restore(&mut self, path: &Path, now: Instant) -> bool {
        let Some(index) = self
            .removed
            .iter()
            .rposition(|(_, shot)| *shot.path == *path)
        else {
            return false;
        };
        let (place, shot) = self.removed.remove(index);
        self.at = place.min(self.pictures.len());
        self.pictures.insert(self.at, shot);
        self.fading = None;
        self.camera = Camera::default();
        self.stirred = now;
        true
    }

    /// A picture was changed, by turning it for one: it is shown as it is now.
    pub fn changed(&mut self, path: &Path, modified: Option<SystemTime>) {
        let pinned = self.compare.as_mut().map(Compare::pinned_mut);
        for shot in self.pictures.iter_mut().chain(pinned) {
            if *shot.path == *path {
                shot.modified = modified;
            }
        }
    }

    /// Stops a picture that moves, or lets it go on.
    pub fn toggle_animation(&mut self) {
        if let Some((_, animation)) = &mut self.animation {
            animation.toggle();
        }
    }

    /// What to draw in `place`, and asks for what will be drawn next. The place is that of one
    /// picture: half the window for two next to each other. `view` is what
    /// `thumbnails` knows the viewer by. To be called for every frame.
    pub fn scene(
        &mut self,
        place: &Place,
        now: Instant,
        animated: bool,
        thumbnails: &Thumbnails,
        view: u64,
    ) -> Scene {
        if self.slide.is_some_and(|due| now >= due) {
            self.slide = Some(now + SLIDE);
            let next = (self.at + 1) % self.pictures.len().max(1);
            let last = self.current().cloned().filter(|_| animated);
            self.go_to(next, now);
            self.fading = last.map(|last| (last, now));
        }
        let faded = |(_, since): &(Shot, Instant)| now.saturating_duration_since(*since) >= FADE;
        if self.fading.as_ref().is_some_and(faded) {
            self.fading = None;
        }
        let fits = side_for(place.pixels(1.0));
        let zoomed = side_for(place.pixels(self.camera.zoom));
        thumbnails.show(view, self.wanted(fits, zoomed));
        let sight = |shot: &Shot| {
            let found = thumbnails.get(&shot.path, shot.modified, zoomed);
            match found {
                Some(thumbnail) => Sight::Ready(Seen {
                    id: thumbnail.id,
                    pixels: thumbnail.pixels,
                    of: Original {
                        size: thumbnail.size,
                        is_drawing: is_drawing(&shot.path),
                    },
                    colours: Some(thumbnail.colours),
                }),
                None if thumbnails.failed(&shot.path, shot.modified) => Sight::Failed,
                None => Sight::Loading,
            }
        };
        let mut current = self.current().map_or(Sight::Failed, &sight);
        self.animate(fits, now, &mut current);
        if let Sight::Ready(seen) = &current {
            let scale = place.scale(seen.of, Fit::Inside) * self.camera.zoom;
            let shown = seen.of.size.map(|side| side as f32 * scale);
            self.camera.stay_inside(place, shown);
        }
        let fading = self.fading.as_ref().and_then(|(shot, since)| {
            let Sight::Ready(seen) = sight(shot) else {
                return None;
            };
            let gone = now.saturating_duration_since(*since).as_secs_f32();
            Some((seen, 1.0 - gone / FADE.as_secs_f32()))
        });
        Scene {
            current,
            fading,
            pinned: self.compare.as_ref().map(|compare| sight(compare.pinned())),
        }
    }

    /// The pictures needed now, the most important first: those that are seen, then the next
    /// and the one before.
    fn wanted(&self, fits: u32, zoomed: u32) -> Vec<Wanted> {
        let neighbour = |at: Option<usize>| at.and_then(|at| self.pictures.get(at));
        let pinned = self.compare.as_ref().map(Compare::pinned);
        let fading = self.fading.as_ref().map(|(shot, _)| shot);
        let all = [
            (self.current(), zoomed),
            (pinned, zoomed),
            (fading, fits),
            (neighbour(Some(self.at + 1)), fits),
            (neighbour(self.at.checked_sub(1)), fits),
        ];
        let wanted = |(shot, side): (Option<&Shot>, u32)| {
            let shot = shot?;
            Some(Wanted {
                path: Arc::clone(&shot.path),
                modified: shot.modified,
                side,
            })
        };
        all.into_iter().filter_map(wanted).collect()
    }

    /// Puts the frame of a picture that moves in the place of the still one.
    fn animate(&mut self, side: u32, now: Instant, current: &mut Sight) {
        let Some(shot) = self.pictures.get(self.at) else {
            self.animation = None;
            return;
        };
        let end = shot.path.extension().and_then(|end| end.to_str());
        if !end.is_some_and(animation::may_move) {
            self.animation = None;
            return;
        }
        let plays = |(of, animation): &(Shot, Animation)| of == shot && animation.fits(side);
        if !self.animation.as_ref().is_some_and(plays) {
            let animation = Animation::new(&shot.path, side, self.budget, self.wake.clone());
            self.animation = Some((shot.clone(), animation));
        }
        let frame = self.animation.as_mut();
        if let Some(frame) = frame.and_then(|(_, animation)| animation.frame(now, true)) {
            let colours = match current {
                Sight::Ready(seen) => seen.colours.take(),
                _ => None,
            };
            *current = Sight::Ready(Seen {
                id: frame.id,
                pixels: frame.pixels,
                of: Original {
                    size: frame.size,
                    is_drawing: false,
                },
                colours,
            });
        }
    }

    /// After what time [`Self::scene`] or [`Self::is_stirred`] have something new. None when
    /// nothing moves; what is still read wakes the interface when it is there.
    pub fn next_in(&self, now: Instant) -> Option<Duration> {
        if self.fading.is_some() {
            return Some(Duration::ZERO);
        }
        let slide = self.slide.map(|due| due.saturating_duration_since(now));
        let frame = self
            .animation
            .as_ref()
            .and_then(|(_, animation)| animation.next_in(now));
        let idle = now.saturating_duration_since(self.stirred);
        let name = NAMED.checked_sub(idle);
        [slide, frame, name].into_iter().flatten().min()
    }
}

fn is_drawing(path: &Path) -> bool {
    let end = path.extension().and_then(|end| end.to_str());
    end.is_some_and(crate::picture::is_drawing)
}
