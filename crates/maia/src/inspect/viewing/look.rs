//! What the viewer looks like.

use std::time::Instant;

use maia_base::{bin, say};
use maia_media::camera::{Place as Frame, wheel_factor};
use maia_media::thumbnail::{Wanted, side_for};
use maia_media::viewer::{Compare, Seen, Sight, Viewer};
use maia_theme::{around_pictures, over_pictures};
use maia_ui::{IconButton, Look, dot, empty, icons, line, spinner, style};
use rune::{Color, Cursor, Drag, El, Phase, PointerEvent, SurfaceFit, Tx, WheelEvent};

use super::{Deed, Viewing};
use crate::app::App;
use crate::inspect::canvas;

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
        let look = &viewing.look;
        let now = Instant::now();
        let density = self.engines.pictures.density();
        let mut viewer = viewing.viewer.borrow_mut();
        let is_beside = matches!(viewer.compare(), Some(Compare::Beside(_)));
        let half = if is_beside {
            [(size[0] - 1.0) / 2.0, size[1]]
        } else {
            size
        };
        let frame = Frame {
            size: half,
            pixel_ratio: density,
        };
        let thumbnails = &self.engines.pictures.thumbnails;
        let scene = viewer.scene(&frame, now, !look.still, thumbnails, viewing.serial);
        let camera = viewer.camera;
        let textures = &self.engines.pictures.textures;
        if let Sight::Ready(seen) = &scene.current {
            viewing.drawn.set(Some((frame, seen.of)));
        }
        let lies = |seen: &Seen| canvas::picture(look, textures, seen, &frame, &camera);
        let shown = |sight: &Sight| match sight {
            Sight::Ready(seen) => lies(seen),
            Sight::Loading => middle(half).child(spinner(look, 22.0, look.colors.quiet)),
            Sight::Failed => middle(half).child(empty(
                look,
                &icons::IMAGE,
                "This picture cannot be shown",
                "It is damaged, or of a kind Maia does not know.",
                None,
            )),
        };
        let fading = scene.fading.as_ref().map(|(seen, strength)| {
            let whole = maia_media::camera::Camera::default();
            canvas::picture(look, textures, seen, &frame, &whole).opacity(*strength)
        });
        let glow = match (&scene.current, viewer.compare()) {
            (Sight::Ready(seen), None) => seen
                .colours
                .as_ref()
                .and_then(|colours| canvas::glow(textures, seen, colours, size)),
            _ => None,
        };
        let part = |key: &str, x: f32, wide: f32| {
            rune::el()
                .key(key)
                .pin(Some(x), Some(0.0), None, None)
                .size(wide, size[1])
                .clip_soft(0.0)
        };
        let mut stage = rune::el()
            .key("viewer/stage")
            .size(size[0], size[1])
            .children(glow);
        stage = match (viewer.compare(), &scene.pinned) {
            (Some(Compare::Beside(_)), Some(pinned)) => stage
                .child(part("pinned", 0.0, half[0]).child(shown(pinned)))
                .child(
                    part("current", half[0] + 1.0, half[0])
                        .child(shown(&scene.current))
                        .children(fading),
                )
                .child(
                    rune::el()
                        .pin(Some(half[0]), Some(0.0), None, None)
                        .size(1.0, size[1])
                        .fill(look.colors.line),
                ),
            (Some(Compare::Over(_, at)), Some(pinned)) => {
                let x = (size[0] * at).round();
                stage
                    .child(part("current", 0.0, size[0]).child(shown(&scene.current)))
                    .child(
                        part("pinned", 0.0, x)
                            .fill(around_pictures())
                            .child(shown(pinned)),
                    )
            }
            _ => stage.child(
                part("current", 0.0, size[0])
                    .child(shown(&scene.current))
                    .children(fading),
            ),
        };
        let line = match (viewer.compare(), &scene.current) {
            (Some(Compare::Over(_, at)), Sight::Ready(seen)) => {
                // It is as long as what it divides.
                let [_, top, _, high] = canvas::rect(&frame, &camera, seen.of);
                let end = (top + high).min(size[1]);
                Some(wipe_line(look, size, size[0] * at, [top.max(0.0), end]))
            }
            _ => None,
        };
        let is_seen = viewing.near.is_some() || viewer.is_stirred(now);
        let over = self.controls(viewing, &viewer, size);
        Some(
            rune::el()
                .key("viewer")
                .role("dialog")
                .label("Pictures")
                .pin(Some(0.0), Some(0.0), None, None)
                .size(size[0], size[1])
                .fill(around_pictures())
                .modal(false, App::close_viewer)
                .child(stage_answers(stage, size))
                .children(names(look, &viewer, size, half))
                .children(line)
                .child(
                    rune::el()
                        .key("viewer/over")
                        .pin(Some(0.0), Some(0.0), None, None)
                        .size(size[0], size[1])
                        .opacity(if is_seen { 1.0 } else { 0.0 })
                        .children(over),
                ),
        )
    }

    /// What lies over the picture as long as somebody is there.
    fn controls(&self, viewing: &Viewing, viewer: &Viewer, size: [f32; 2]) -> Vec<El> {
        let look = &viewing.look;
        let is_roomy = size[0] >= ROOMY;
        let count = viewer.pictures().len();
        let mut all = vec![self.name_of_picture(viewing, viewer, size[0])];
        let button = |icon: &'static rune::Icon, what: &str, keys: &str, deed: Deed| {
            IconButton::new(look, format!("viewer/{deed:?}"), icon, what)
                .keys(vec![keys.to_owned()])
                .size(32.0)
                .ink(look.colors.ink)
                .on_press(move |app: &mut App, tx: &mut Tx| app.do_in_viewer(deed, tx))
        };
        let more = IconButton::new(look, "viewer/more", &icons::ELLIPSIS, "More")
            .size(32.0)
            .ink(look.colors.ink)
            .on_press(|app: &mut App, tx: &mut Tx| app.viewer_menu(tx));
        let mut buttons = Vec::new();
        if is_roomy {
            let (slides, says) = if viewer.is_sliding() {
                (&icons::PAUSE, "Stop the slideshow")
            } else {
                (&icons::PLAY, "Start a slideshow")
            };
            let beside = matches!(viewer.compare(), Some(Compare::Beside(_)));
            let over = matches!(viewer.compare(), Some(Compare::Over(..)));
            buttons.extend([
                button(slides, says, "Space", Deed::Slides).el(),
                button(&icons::COLUMNS_2, "Compare beside", "C", Deed::Beside)
                    .on(beside)
                    .el(),
                button(&icons::LAYERS, "Compare over", "W", Deed::Over)
                    .on(over)
                    .el(),
                button(&icons::TAG, "Tags", "T", Deed::Tags).el(),
                button(&icons::ROTATE_CCW, "Turn left", "L", Deed::Left).el(),
                button(&icons::ROTATE_CW, "Turn right", "R", Deed::Right).el(),
                button(
                    &icons::TRASH_2,
                    concat!("Move to ", bin!()),
                    "Del",
                    Deed::Trash,
                )
                .el(),
            ]);
        }
        buttons.push(more.el());
        buttons.push(button(&icons::X, "Close", "Esc", Deed::Close).el());
        all.push(
            pill(look)
                .key("viewer/buttons")
                .pin(None, Some(PAD), Some(PAD), None)
                .px(4.0)
                .py(4.0)
                .gap(2.0)
                .children(buttons),
        );
        if count < 2 || size[0] < SIDES {
            return all;
        }
        let side = |deed: Deed, icon, what: &str, keys: &str, is_off: bool| {
            let at = if deed == Deed::Back {
                [Some(PAD), None]
            } else {
                [None, Some(PAD)]
            };
            let key = format!("viewer/side/{deed:?}");
            pill(look)
                .key(key)
                .pin(at[0], Some((size[1] - 40.0) / 2.0), at[1], None)
                .px(4.0)
                .py(4.0)
                .child(button(icon, what, keys, deed).off(is_off).el())
        };
        let at = viewer.at();
        all.push(side(
            Deed::Back,
            &icons::CHEVRON_LEFT,
            "Previous picture",
            "←",
            at == 0,
        ));
        all.push(side(
            Deed::On,
            &icons::CHEVRON_RIGHT,
            "Next picture",
            "→",
            at + 1 == count,
        ));
        all.push(self.strip(viewing, viewer, size));
        all
    }

    /// The name of the picture, its tags, and which of how many it is.
    fn name_of_picture(&self, viewing: &Viewing, viewer: &Viewer, wide: f32) -> El {
        let look = &viewing.look;
        let c = &look.colors;
        let shot = viewer.current();
        let name = shot.map(|shot| self.name_of_path(&shot.path));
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
        pill(look)
            .key("viewer/name")
            .pin(Some(PAD), Some(PAD), None, None)
            .h(40.0)
            .px(14.0)
            .gap(8.0)
            .max_w((wide - taken).max(120.0))
            .role("status")
            .child(
                line(name.unwrap_or_default(), style::TEXT, c.ink)
                    .truncate()
                    .min_w(0.0)
                    .shrink(),
            )
            .children(dots)
            .children(mark)
            .child(line(which, style::META, c.quiet))
    }

    /// The small pictures at the foot, larger where the pointer is.
    fn strip(&self, viewing: &Viewing, viewer: &Viewer, size: [f32; 2]) -> El {
        let look = &viewing.look;
        let pictures = &self.engines.pictures;
        let shots = viewer.pictures();
        let room = (size[0] - 2.0 * EDGE).max(SMALL);
        let most = ((room / (SMALL + APART)) as usize).max(1);
        let many = most.min(shots.len());
        let first = viewer.at().saturating_sub(many / 2).min(shots.len() - many);
        let wide = many as f32 * (SMALL + APART) - APART;
        let near = viewing.near.map(|x| x - (size[0] - wide) / 2.0);
        // Each grows by how close it is, and pushes those beside it away from the pointer.
        let sides: Vec<f32> = (0..many)
            .map(|at| {
                let middle = at as f32 * (SMALL + APART) + SMALL / 2.0;
                let close = near.map_or(0.0, |near| (1.0 - (near - middle).abs() / REACH).max(0.0));
                SMALL + GROWS * close * close
            })
            .collect();
        let before = near.map_or(0.0, |near| {
            let share = (near / wide).clamp(0.0, 1.0);
            let grown: f32 = sides.iter().map(|side| side - SMALL).sum();
            grown * share
        });
        let side = side_for((SMALL + GROWS) * pictures.density());
        let wanted = shots.iter().skip(first).take(many).map(|shot| Wanted {
            path: shot.path.clone(),
            modified: shot.modified,
            side,
        });
        pictures.thumbnails.show(viewing.strip, wanted.collect());
        let mut x = (size[0] - wide) / 2.0 - before;
        let mut tiles = Vec::with_capacity(many);
        for (at, (shot, tile)) in shots.iter().skip(first).zip(&sides).enumerate() {
            let index = first + at;
            let is_current = index == viewer.at();
            let thumbnail = pictures.thumbnails.get(&shot.path, shot.modified, side);
            let face = rune::el()
                .size(*tile, *tile)
                .radius(look.corner(style::TINY))
                .clip_rounded(look.corner(style::TINY))
                .fill(look.colors.field);
            let face = match thumbnail {
                Some(small) => face.pixels_fit(
                    &pictures.textures.of(small.id, &small.pixels),
                    SurfaceFit::Fill,
                ),
                None => face,
            };
            let ring = is_current.then(|| {
                rune::el()
                    .pin(Some(0.0), Some(0.0), None, None)
                    .size(*tile, *tile)
                    .radius(look.corner(style::TINY))
                    .border(2.0, look.colors.ink)
            });
            let tile_el = rune::el()
                .key(format!("viewer/small/{index}"))
                .pin(Some(x), None, None, Some(PAD + 4.0))
                .size(*tile, *tile)
                .radius(look.corner(style::TINY))
                .opacity(if is_current { 1.0 } else { 0.66 })
                .role("button")
                .label(self.name_of_path(&shot.path))
                .checked(is_current)
                .on_press(move |app: &mut App, tx: &mut Tx| app.look_at_picture(index, tx))
                .child(face)
                .children(ring);
            tiles.push(tile_el);
            x += tile + APART;
        }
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
                app.stir_viewer();
                if let Some(viewing) = &mut app.inspect.viewing {
                    viewing.near = Some(at.x);
                    tx.instant();
                }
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

/// The picture as something that is zoomed with the wheel and moved with the pointer.
fn stage_answers(stage: El, size: [f32; 2]) -> El {
    // Beside each other the middle of the half that the pointer is over counts.
    let from_middle = move |viewer: &Viewer, x: f32, y: f32| {
        let is_beside = matches!(viewer.compare(), Some(Compare::Beside(_)));
        let half = size[0] / 2.0;
        let x = if is_beside {
            x % half - half / 2.0
        } else {
            x - half
        };
        [x, y - size[1] / 2.0]
    };
    stage
        .on_pointer_move_local(|app: &mut App, _: PointerEvent, _: &mut Tx| {
            app.stir_viewer();
            if let Some(viewing) = &mut app.inspect.viewing {
                viewing.near = None;
            }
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
            let Some(viewing) = &mut app.inspect.viewing else {
                return;
            };
            let camera = &mut viewing.viewer.get_mut().camera;
            if drag.phase == Phase::Down {
                drag.data_xy = camera.offset;
            } else {
                let [x, y] = drag.data_xy;
                camera.offset = [x + drag.dx, y + drag.dy];
                tx.instant();
            }
        })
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
    let is_beside = matches!(viewer.compare(), Some(Compare::Beside(_)));
    let below = HIGH + 6.0;
    let name = |shot: &maia_media::calendar::Shot| {
        let name = shot.path.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    };
    let wide = if is_beside { half[0] } else { size[0] / 2.0 };
    let tag = |key: &str, x: f32, words: String| {
        rune::row()
            .key(key.to_owned())
            .pin(Some(x), None, None, Some(below))
            .w(wide)
            .center()
            .child(
                pill(look).px(12.0).h(28.0).max_w(wide - 24.0).child(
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

/// A small dark ground for what lies over a picture.
fn pill(look: &Look) -> El {
    rune::row()
        .items_center()
        .radius(look.corner(style::CONTROL + 4.0))
        .fill(over_pictures().alpha(0.86))
        .border(1.0, Color::WHITE.alpha(0.08))
}

fn middle(size: [f32; 2]) -> El {
    rune::col().size(size[0], size[1]).center()
}
