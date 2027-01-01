//! What the viewer looks like.

use std::time::Instant;

use maia_base::names::shown;
use maia_base::{bin, say};
use maia_media::camera::{Camera, Place as Frame, wheel_factor};
use maia_media::thumbnail::{Wanted, side_for};
use maia_media::viewer::{Compare, Scene, Sight, Viewer};
use maia_theme::{around_pictures, over_pictures};
use maia_ui::{IconButton, Look, Pane, dot, icons, line, spinner, style};
use rune::{Color, Cursor, Drag, El, Pixels, PointerEvent, SurfaceFit, Tx, WheelEvent};

use super::{Deed, Pointer, Viewing};
use crate::app::App;
use crate::frame::Rect;
use crate::inspect::canvas;
use crate::inspect::textures::Textures;

/// From what width there is room for a button for everything.
const ROOMY: f32 = 620.0;
/// From what width there are buttons at the sides, and the row of small pictures.
const SIDES: f32 = 300.0;
/// The small pictures: their side, how much larger one gets under the pointer, how far that
/// reaches, and the room between them.
const SMALL: f32 = 40.0;
const GROWS: f32 = 26.0;
const REACH: f32 = 110.0;
const APART: f32 = 5.0;
/// The room at the sides of the row.
const EDGE: f32 = 64.0;
const PAD: f32 = 12.0;
/// The height of the row, in which the pointer calls it.
const HIGH: f32 = SMALL + GROWS + PAD + 8.0;

impl App {
    /// The viewer over a window of this size, when it is open.
    pub(crate) fn viewer(&self, size: [f32; 2]) -> Option<El> {
        let viewing = self.inspect.viewing.as_ref()?;
        let pictures = &self.engines.pictures;
        let now = Instant::now();
        let mut viewer = viewing.viewer.borrow_mut();
        let half = if viewer.is_beside() {
            [(size[0] - 1.0) / 2.0, size[1]]
        } else {
            size
        };
        let place = Frame {
            size: half,
            pixel_ratio: pictures.density(),
        };
        let moves = !viewing.look.still;
        let scene = viewer.scene(&place, now, moves, &pictures.thumbnails, viewing.serial);
        if let Sight::Ready(seen) = &scene.current {
            viewing.drawn.set(Some((place, seen.of)));
        }
        let stage = Stage {
            look: &viewing.look,
            textures: &pictures.textures,
            size,
            place,
            camera: viewer.camera,
        };
        let is_seen = viewing.pointer.holds(&viewer, now);
        let whole = |key: &str| {
            rune::el()
                .key(key)
                .pin(Some(0.0), Some(0.0), None, None)
                .size(size[0], size[1])
        };
        let over = whole("viewer/over")
            .opacity(if is_seen { 1.0 } else { 0.0 })
            .children(self.controls(viewing, &viewer, size));
        Some(
            whole("viewer")
                .role("dialog")
                .label("Pictures")
                .fill(around_pictures())
                .modal(false, App::close_viewer)
                .child(stage_answers(
                    stage.pictures(&scene, viewer.compare()),
                    size,
                ))
                .children(names(&viewing.look, &viewer, size, half))
                .children(stage.divider(&scene, viewer.compare()))
                .child(over),
        )
    }

    /// Where something can be said while the viewer is open: above the row of small pictures.
    pub(crate) fn viewer_room(&self, (wide, high): (f32, f32)) -> Option<Rect> {
        self.is_viewing().then_some(Rect {
            x: 0.0,
            y: 0.0,
            w: wide,
            h: high - HIGH,
        })
    }

    /// What lies over the picture as long as somebody is there.
    fn controls(&self, viewing: &Viewing, viewer: &Viewer, size: [f32; 2]) -> Vec<El> {
        let look = &viewing.look;
        let mut all = vec![
            self.name_of_picture(viewing, viewer, size[0]),
            buttons(look, viewer, size[0] >= ROOMY),
        ];
        let (at, count) = (viewer.at(), viewer.pictures().len());
        if count < 2 || size[0] < SIDES {
            return all;
        }
        let back = button(
            look,
            &icons::CHEVRON_LEFT,
            "Previous picture",
            "←",
            Deed::Back,
        );
        let on = button(look, &icons::CHEVRON_RIGHT, "Next picture", "→", Deed::On);
        let top = Some((size[1] - 40.0) / 2.0);
        all.extend([
            buttons_pill(look)
                .key("viewer/side/Back")
                .pin(Some(PAD), top, None, None)
                .child(back.off(at == 0).el()),
            buttons_pill(look)
                .key("viewer/side/On")
                .pin(None, top, Some(PAD), None)
                .child(on.off(at + 1 == count).el()),
            self.strip(viewing, viewer, size),
        ]);
        all
    }

    /// The name of the picture, its tags, and which of how many it is. Two that are compared have
    /// their names at their feet.
    fn name_of_picture(&self, viewing: &Viewing, viewer: &Viewer, wide: f32) -> El {
        let look = &viewing.look;
        let c = &look.colors;
        let shot = viewer.current();
        let name = shot.filter(|_| viewer.compare().is_none());
        let name = name.map(|shot| self.name_of_path(&shot.path));
        let tags = shot.and_then(|shot| self.engines.tags.of(&shot.path));
        let dots = maia_fs::tags::ordered(&tags.unwrap_or_default())
            .iter()
            .filter_map(|tag| crate::list::label_color(look, tag))
            .map(|color| dot(color, 8.0))
            .collect::<Vec<_>>();
        let which = format!(
            "{} / {}",
            say::number(viewer.at() as u64 + 1),
            say::number(viewer.pictures().len() as u64)
        );
        let mark = viewer
            .is_sliding()
            .then(|| rune::icon(&icons::PLAY, 13.0).color(c.accent_text));
        let taken = if wide >= ROOMY { 380.0 } else { 110.0 };
        pill(look, 40.0)
            .key("viewer/name")
            .pin(Some(PAD), Some(PAD), None, None)
            .h(40.0)
            .px(14.0)
            .gap(8.0)
            .max_w((wide - taken).max(120.0))
            .role("status")
            .children(name.map(|name| {
                line(name, style::TEXT, c.ink)
                    .truncate()
                    .min_w(0.0)
                    .shrink()
            }))
            .children(dots)
            .children(mark)
            .child(line(which, style::META, c.quiet))
    }

    /// The small pictures at the foot, larger where the pointer is.
    fn strip(&self, viewing: &Viewing, viewer: &Viewer, size: [f32; 2]) -> El {
        let pictures = &self.engines.pictures;
        let shots = viewer.pictures();
        let room = (size[0] - 2.0 * EDGE).max(SMALL);
        let most = ((room / (SMALL + APART)) as usize).max(1);
        let many = most.min(shots.len());
        let first = viewer.at().saturating_sub(many / 2).min(shots.len() - many);
        let near = viewing.pointer.across_row();
        let row = Spread::new(size[0], many, near);
        let side = side_for((SMALL + GROWS) * pictures.density());
        let wanted = shots.iter().skip(first).take(many).map(|shot| Wanted {
            path: shot.path.clone(),
            modified: shot.modified,
            side,
        });
        pictures.thumbnails.show(viewing.strip, wanted.collect());
        let tiles = shots.iter().enumerate().skip(first).zip(row.places());
        let tiles = tiles.map(|((index, shot), place)| {
            let small = pictures.thumbnails.get(&shot.path, shot.modified, side);
            let face = small.map(|small| pictures.textures.of(small.id, &small.pixels));
            tile(&viewing.look, face.as_ref(), place, index == viewer.at())
                .key(format!("viewer/small/{index}"))
                .label(self.name_of_path(&shot.path))
                .on_press(move |app: &mut App, tx: &mut Tx| app.look_at_picture(index, tx))
        });
        // They lie on the picture, so they are there only for the pointer that looks for them.
        let shade = rune::el()
            .pin(Some(0.0), None, None, Some(0.0))
            .size(size[0], HIGH)
            .fill(around_pictures().alpha(0.6));
        rune::el()
            .key("viewer/strip")
            .pin(Some(0.0), None, None, Some(0.0))
            .size(size[0], HIGH)
            .role("group")
            .label("All pictures")
            .on_pointer_move_local(|app: &mut App, at: PointerEvent, tx: &mut Tx| {
                app.point_in_viewer(Pointer::Row(at.x));
                tx.instant();
            })
            // What cannot be seen is not under the pointer either, so this stays.
            .child(
                rune::el()
                    .size(size[0], HIGH)
                    .opacity(if near.is_some() { 1.0 } else { 0.0 })
                    .child(shade)
                    .children(tiles),
            )
    }

    /// Goes to one of the small pictures.
    fn look_at_picture(&mut self, at: usize, tx: &mut Tx) {
        if let Some(viewing) = &mut self.inspect.viewing {
            viewing.viewer.get_mut().go_to(at, Instant::now());
        }
        tx.instant();
    }
}

/// Where pictures are looked at, and how.
struct Stage<'a> {
    look: &'a Look,
    textures: &'a Textures,
    /// The size of the window.
    size: [f32; 2],
    /// The place of one picture: the window, or half of it.
    place: Frame,
    camera: Camera,
}

impl Stage<'_> {
    /// The picture, or the two that are compared, on what glows behind them.
    fn pictures(&self, scene: &Scene, compare: Option<&Compare>) -> El {
        let [wide, high] = self.size;
        let half = self.place.size[0];
        let part = |key: &str, x: f32, wide: f32| {
            rune::el()
                .key(key)
                .pin(Some(x), Some(0.0), None, None)
                .size(wide, high)
                .clip_soft(0.0)
        };
        let fading = scene.fading.as_ref().map(|(seen, strength)| {
            let whole = Camera::default();
            canvas::picture(self.look, self.textures, seen, &self.place, &whole).opacity(*strength)
        });
        let current = self.picture(&scene.current);
        let stage = rune::el().key("viewer/stage").size(wide, high);
        match (compare, &scene.pinned) {
            (Some(Compare::Beside(_)), Some(pinned)) => stage
                .child(part("pinned", 0.0, half).child(self.picture(pinned)))
                .child(
                    part("current", half + 1.0, half)
                        .child(current)
                        .children(fading),
                )
                .child(
                    rune::el()
                        .pin(Some(half), Some(0.0), None, None)
                        .size(1.0, high)
                        .fill(self.look.colors.line),
                ),
            (Some(Compare::Over(_, at)), Some(pinned)) => stage
                .child(part("current", 0.0, wide).child(current))
                .child(
                    part("pinned", 0.0, (wide * at).round())
                        .fill(around_pictures())
                        .child(self.picture(pinned)),
                ),
            _ => {
                let glow = match &scene.current {
                    Sight::Ready(seen) if compare.is_none() => {
                        canvas::glow(self.textures, seen, self.size)
                    }
                    _ => None,
                };
                stage
                    .children(glow)
                    .child(part("current", 0.0, wide).child(current).children(fading))
            }
        }
    }

    /// One picture in its place, or what there is instead.
    fn picture(&self, sight: &Sight) -> El {
        let look = self.look;
        let [wide, high] = self.place.size;
        let middle = rune::col().size(wide, high).center();
        match sight {
            Sight::Ready(seen) => {
                canvas::picture(look, self.textures, seen, &self.place, &self.camera)
            }
            Sight::Loading => middle.child(spinner(look, 22.0, look.colors.quiet)),
            Sight::Failed => middle.child(canvas::failed(look)),
        }
    }

    /// The line between two pictures over each other. It is as long as what it divides.
    fn divider(&self, scene: &Scene, compare: Option<&Compare>) -> Option<El> {
        let (Some(Compare::Over(_, at)), Sight::Ready(seen)) = (compare, &scene.current) else {
            return None;
        };
        let [_, top, _, high] = canvas::rect(&self.place, &self.camera, seen.of);
        let end = (top + high).min(self.size[1]);
        let x = self.size[0] * at;
        Some(wipe_line(self.look, self.size, x, [top.max(0.0), end]))
    }
}

/// How the small pictures lie: each grows by how close the pointer is, and pushes those beside it
/// away from there.
struct Spread {
    left: f32,
    sides: Vec<f32>,
}

impl Spread {
    /// Of `many` pictures in the middle of a row `across` wide, with the pointer at `near`.
    fn new(across: f32, many: usize, near: Option<f32>) -> Self {
        let wide = many as f32 * (SMALL + APART) - APART;
        let left = (across - wide) / 2.0;
        let Some(near) = near.map(|x| x - left) else {
            let sides = vec![SMALL; many];
            return Self { left, sides };
        };
        let sides: Vec<f32> = (0..many)
            .map(|at| {
                let middle = at as f32 * (SMALL + APART) + SMALL / 2.0;
                let close = (1.0 - (near - middle).abs() / REACH).max(0.0);
                SMALL + GROWS * close * close
            })
            .collect();
        let grown: f32 = sides.iter().map(|side| side - SMALL).sum();
        let left = left - grown * (near / wide).clamp(0.0, 1.0);
        Self { left, sides }
    }

    /// Where each begins, and its side.
    fn places(&self) -> impl Iterator<Item = [f32; 2]> {
        self.sides.iter().scan(self.left, |next, &side| {
            let x = *next;
            *next += side + APART;
            Some([x, side])
        })
    }
}

/// One of the small pictures.
fn tile(look: &Look, face: Option<&Pixels>, [x, side]: [f32; 2], is_current: bool) -> El {
    let corner = look.corner(style::TINY);
    let ground = rune::el()
        .size(side, side)
        .radius(corner)
        .clip_rounded(corner)
        .fill(look.colors.field);
    let face = match face {
        Some(face) => ground.pixels_fit(face, SurfaceFit::Fill),
        None => ground,
    };
    let ring = is_current.then(|| {
        rune::el()
            .pin(Some(0.0), Some(0.0), None, None)
            .size(side, side)
            .radius(corner)
            .border(2.0, look.colors.ink)
    });
    rune::el()
        .pin(Some(x), None, None, Some(PAD + 4.0))
        .size(side, side)
        .radius(corner)
        .opacity(if is_current { 1.0 } else { 0.66 })
        .role("button")
        .checked(is_current)
        .child(face)
        .children(ring)
}

fn button<'a>(
    look: &'a Look,
    icon: &'static rune::Icon,
    what: &str,
    keys: &str,
    deed: Deed,
) -> IconButton<'a> {
    IconButton::new(look, format!("viewer/{deed:?}"), icon, what)
        .keys(vec![keys.to_owned()])
        .size(32.0)
        .ink(look.colors.ink)
        .on_press(move |app: &mut App, tx: &mut Tx| app.do_in_viewer(deed, tx))
}

/// The buttons at the top. Where there is little room, all but the last two are in the menu.
fn buttons(look: &Look, viewer: &Viewer, is_roomy: bool) -> El {
    let button = |icon, what, keys, deed| button(look, icon, what, keys, deed);
    let mut all = Vec::new();
    if is_roomy {
        let (slides, says) = if viewer.is_sliding() {
            (&icons::PAUSE, "Stop the slideshow")
        } else {
            (&icons::PLAY, "Start a slideshow")
        };
        let is_over = matches!(viewer.compare(), Some(Compare::Over(..)));
        all.extend([
            button(slides, says, "Space", Deed::Slides),
            button(&icons::COLUMNS_2, "Compare beside", "C", Deed::Beside).on(viewer.is_beside()),
            button(&icons::LAYERS, "Compare over", "W", Deed::Over).on(is_over),
            button(&icons::TAG, "Tags", "T", Deed::Tags),
            button(&icons::ROTATE_CCW, "Turn left", "L", Deed::Left),
            button(&icons::ROTATE_CW, "Turn right", "R", Deed::Right),
            button(
                &icons::TRASH_2,
                concat!("Move to ", bin!()),
                "Del",
                Deed::Trash,
            ),
        ]);
    }
    let more = IconButton::new(look, "viewer/more", &icons::ELLIPSIS, "More")
        .size(32.0)
        .ink(look.colors.ink)
        .on_press(|app: &mut App, tx: &mut Tx| app.viewer_menu(tx));
    all.extend([more, button(&icons::X, "Close", "Esc", Deed::Close)]);
    buttons_pill(look)
        .key("viewer/buttons")
        .pin(None, Some(PAD), Some(PAD), None)
        .gap(2.0)
        .children(all.into_iter().map(IconButton::el))
}

/// The picture as something that is zoomed with the wheel and moved with the pointer.
fn stage_answers(stage: El, size: [f32; 2]) -> El {
    // Beside each other the middle of the half that the pointer is over counts.
    let from_middle = move |viewer: &Viewer, x: f32, y: f32| {
        let half = size[0] / 2.0;
        let x = if viewer.is_beside() {
            x % half - half / 2.0
        } else {
            x - half
        };
        [x, y - size[1] / 2.0]
    };
    stage
        .on_pointer_move_local(move |app: &mut App, at: PointerEvent, _: &mut Tx| {
            app.point_in_viewer(pointer_at([at.x, at.y], size));
        })
        .on_wheel(move |app: &mut App, wheel: WheelEvent, tx: &mut Tx| {
            let wheel = app.wheel_way(wheel);
            if let Some(viewing) = &mut app.inspect.viewing {
                let point = from_middle(viewing.viewer.get_mut(), wheel.x, wheel.y);
                viewing.zoom(wheel_factor(wheel.dy), point);
                tx.instant();
            }
            true
        })
        .on_double_press(|app: &mut App, _: &mut Tx| {
            if let Some(viewing) = &mut app.inspect.viewing {
                viewing.toggle_zoom();
            }
        })
        .on_secondary_press(|app: &mut App, _, tx: &mut Tx| app.viewer_menu(tx))
        .on_drag(|app: &mut App, drag: &mut Drag, tx: &mut Tx| {
            if let Some(viewing) = &mut app.inspect.viewing {
                canvas::drag(&mut viewing.viewer.get_mut().camera, drag, tx);
            }
        })
}

/// What the pointer is on at this place of the window. The row of small pictures does not get it
/// by itself as long as it is not seen.
fn pointer_at([x, y]: [f32; 2], size: [f32; 2]) -> Pointer {
    if y >= size[1] - HIGH {
        Pointer::Row(x)
    } else {
        Pointer::Picture
    }
}

/// The line between two pictures over each other, which can be moved.
fn wipe_line(look: &Look, size: [f32; 2], x: f32, [top, end]: [f32; 2]) -> El {
    let across = size[0];
    let high = (end - top).max(28.0);
    let handle = rune::row()
        .size(28.0, 28.0)
        .center()
        .radius(14.0)
        .fill(Color::WHITE)
        .child(rune::icon(&icons::CHEVRON_LEFT, 12.0).color(around_pictures()))
        .child(rune::icon(&icons::CHEVRON_RIGHT, 12.0).color(around_pictures()));
    rune::row()
        .key("viewer/line")
        .pin(Some(x - 14.0), Some(top), None, None)
        .size(28.0, high)
        .center()
        .role("slider")
        .label("Line between the pictures")
        .range_value(f64::from(x / across * 100.0), 0.0, 100.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, look.colors.accent)
        .cursor(Cursor::ResizeColumn)
        .on_pointer_move_local(move |app: &mut App, at: PointerEvent, _: &mut Tx| {
            app.point_in_viewer(pointer_at([x - 14.0 + at.x, top + at.y], size));
        })
        .on_drag(move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
            if let Some(viewing) = &mut app.inspect.viewing {
                viewing
                    .viewer
                    .get_mut()
                    .move_line(drag.window_point()[0] / across);
                tx.instant();
            }
        })
        .child(
            rune::el()
                .pin(Some(13.0), Some(0.0), None, None)
                .size(2.0, high)
                .fill(Color::WHITE),
        )
        .child(handle)
}

/// The names of two pictures that are compared, at the foot of each.
fn names(look: &Look, viewer: &Viewer, size: [f32; 2], half: [f32; 2]) -> Vec<El> {
    let Some(pinned) = viewer.compare().map(Compare::pinned) else {
        return Vec::new();
    };
    let below = HIGH + 6.0;
    let name = |shot: &maia_media::calendar::Shot| {
        let name = shot.path.file_name().unwrap_or_default();
        shown(name)
    };
    let wide = if viewer.is_beside() {
        half[0]
    } else {
        size[0] / 2.0
    };
    let tag = |key: &str, x: f32, words: String| {
        rune::row()
            .key(key.to_owned())
            .pin(Some(x), None, None, Some(below))
            .w(wide)
            .center()
            .child(
                pill(look, 28.0).px(12.0).h(28.0).max_w(wide - 24.0).child(
                    line(words, style::META, look.colors.ink)
                        .truncate()
                        .min_w(0.0)
                        .shrink(),
                ),
            )
    };
    let current = viewer.current().map(name).unwrap_or_default();
    vec![
        tag("viewer/left", 0.0, name(pinned)),
        tag("viewer/right", size[0] - wide, current),
    ]
}

/// The ground of buttons. It has the pointer also where that rests on one of them.
fn buttons_pill(look: &Look) -> El {
    pill(look, 40.0)
        .px(4.0)
        .py(4.0)
        .on_hover_change(|app: &mut App, is_here: bool, _: &mut Tx| {
            let on = |viewing: &Viewing| viewing.pointer == Pointer::Button;
            if is_here {
                app.point_in_viewer(Pointer::Button);
            } else if app.inspect.viewing.as_ref().is_some_and(on) {
                app.point_in_viewer(Pointer::Picture);
            }
        })
}

/// A small dark ground, `high` points high, for what lies over a picture.
fn pill(look: &Look, high: f32) -> El {
    if look.is_mac() {
        // On glass, and round at the ends, as buttons over content are there.
        return look.glass_ground(rune::row().items_center(), Pane::Bar, high / 2.0);
    }
    rune::row()
        .items_center()
        .radius(look.corner(style::CONTROL + 4.0))
        .fill(over_pictures().alpha(0.86))
        .border(1.0, Color::WHITE.alpha(0.08))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_pictures_grow_at_the_pointer_and_make_room() {
        let places = |near| Spread::new(1000.0, 5, near).places().collect::<Vec<_>>();
        let still = places(None);
        assert_eq!(still[0], [390.0, SMALL]);
        assert_eq!(still[4], [570.0, SMALL]);
        let near = places(Some(500.0));
        assert_eq!(near[2][1], SMALL + GROWS, "the one under the pointer");
        assert!(near[1][1] > near[0][1] && near[0][1] > SMALL);
        let middle = |[x, side]: [f32; 2]| x + side / 2.0;
        assert!((middle(near[2]) - 500.0).abs() < 0.01, "it stays there");
        for pair in near.windows(2) {
            assert!((pair[1][0] - pair[0][0] - pair[0][1] - APART).abs() < 0.01);
        }
    }
}
