//! The graphics card draws what the processor draws.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::compose::DeviceKey;
use rune::gpu::{
    CommandEncoderDescriptor, Extent3d, LoadOp, Operations, Origin3d, RenderPassColorAttachment,
    RenderPassDescriptor, StoreOp, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
    TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor,
};
use rune::render::{EffectSite, Gpu, Instance, Kind, Offscreen};
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{App, AppSpec, Color, Cx, El, Env, Runtime, el};

use super::numbers::{Place, Small, of_piece};
use super::{Begun, Card, Painted};
use crate::cpu::Piece;
use crate::glass::State;
use crate::model::{Look, LookKind};
use crate::paint::Placed;
use crate::scroll_edge::Side;
use crate::scroll_edge::tests::bar;
use crate::sys::{ON_CARD, has_card};
use crate::tests::{Dice, Picture, REST, handed_over, laid, piece};
use crate::{Environment, Glass, Painting};

/// A card to draw with, or nothing where a machine has none.
fn card() -> Option<(Gpu, DeviceKey)> {
    if !ON_CARD {
        println!("not tested, as this system never draws glass with its card");
        return None;
    }
    match Gpu::try_new(Gpu::instance(), None) {
        Ok(gpu) => Some((gpu, DeviceKey::next())),
        Err(error) => {
            assert!(!has_card(), "there is no graphics card: {error}");
            println!("not tested, as there is no graphics card: {error}");
            None
        }
    }
}

/// The ground with the piece drawn over it by the card: blue, green, red, opacity.
fn drawn(
    on: &(Gpu, DeviceKey),
    card: &mut Card,
    piece: Piece,
    at: [i32; 2],
    ground: &Picture,
) -> Vec<u8> {
    let instance = Instance {
        clip: [0.0, 0.0, ground.width as f32, ground.height as f32],
        ..Instance::end_layer()
    };
    let placed = Placed {
        piece,
        at,
        behind: 0.5,
    };
    let (picture, painted) = drawn_as(on, card, &instance, &placed, ground);
    assert_eq!(painted, Painted::Glass);
    picture
}

/// The same for a piece as `instance` has it, and how it was painted.
fn drawn_as(
    (gpu, key): &(Gpu, DeviceKey),
    card: &mut Card,
    instance: &Instance,
    placed: &Placed,
    ground: &Picture,
) -> (Vec<u8>, Painted) {
    let size = [ground.width as u32, ground.height as u32];
    let [width, height] = size;
    let extent = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let make = |usage| {
        let texture = gpu.device.create_texture(&TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Bgra8Unorm,
            usage: usage | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            &ground.pixels,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            extent,
        );
        texture
    };
    let behind = make(TextureUsages::TEXTURE_BINDING);
    let view = behind.create_view(&TextureViewDescriptor::default());
    let target = make(TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC);
    let target = Offscreen::from_texture(target).with_readback(&gpu.device);
    let site = EffectSite {
        index: 0,
        instance,
        mark: 0,
        data: [0.0; 4],
        scale: placed.piece.scale,
        opacity: 1.0,
        slant: 0.0,
        format: TextureFormat::Bgra8Unorm,
        origin: [0.0; 2],
        size,
        scissor: [0, 0, width, height],
        in_layer: false,
        srgb_blend: true,
        backdrop: Some(&view),
        fade_stops: [0.0; 2],
    };
    let mut encoder = gpu
        .device
        .create_command_encoder(&CommandEncoderDescriptor::default());
    let formats = [TextureFormat::Bgra8Unorm; 2];
    assert_eq!(card.begin(&gpu.device, *key, formats), Begun::Ready);
    let tools = (&gpu.device, &gpu.queue);
    card.soften(tools, &mut encoder, &site, placed, 1.0);
    let painted = {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &target.view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        card.paint(tools, &mut pass, &site, placed, 1.0)
    };
    target.copy(&mut encoder);
    gpu.queue.submit([encoder.finish()]);
    (target.read(&gpu.device), painted)
}

/// How far two pictures are apart where the piece is: on average, at 99 of 100 places, and at most.
fn apart(one: &[u8], other: &[u8], width: usize, piece: Piece, at: [i32; 2]) -> (f32, u8, u8) {
    let inside = |index: usize| {
        let (x, y) = ((index / 4 % width) as i32, (index / 4 / width) as i32);
        (at[0]..at[0] + piece.width as i32).contains(&x)
            && (at[1]..at[1] + piece.height as i32).contains(&y)
    };
    let both = one.iter().zip(other).enumerate();
    let mut all: Vec<u8> = both
        .filter(|(index, _)| index % 4 != 3 && inside(*index))
        .map(|(_, (a, b))| a.abs_diff(*b))
        .collect();
    let sum: u32 = all.iter().map(|d| u32::from(*d)).sum();
    all.sort_unstable();
    let mean = sum as f32 / all.len() as f32;
    (mean, all[all.len() * 99 / 100], all[all.len() - 1])
}

/// Stripes, text-like dots, and slow colours.
fn ground(kind: usize) -> Picture {
    Picture::new(520, 380, move |x, y| match kind {
        0 => [
            (x * 255 / 520) as u8,
            (y * 255 / 380) as u8,
            ((x + y) * 255 / 900) as u8,
        ],
        1 if (y / 6) % 3 == 0 && (x / 4) % 5 != 0 => [30, 30, 34],
        1 => [250, 250, 250],
        _ if x > 260 => [235, 120, 40],
        _ => [20, 40, 90],
    })
}

#[test]
fn the_card_and_the_processor_draw_the_same() {
    let Some(gpu) = card() else { return };
    println!("drawn with {:?}", gpu.0.adapter.get_info());
    let mut card = Card::default();
    let mut wrong = Vec::new();
    let tint = [0.0, 0.48, 1.0];
    for dark in [false, true] {
        for kind in [LookKind::Regular, LookKind::Clear, LookKind::Tinted(tint)] {
            for (size, radius, at) in [
                ([320, 240], 41.0, [60, 50]),
                ([160, 72], 36.0, [180, 150]),
                ([72, 72], 36.0, [224, 120]),
                ([300, 200], 0.0, [-40, 250]),
            ] {
                for paper in 0..3 {
                    let look = Look {
                        kind,
                        dark,
                        dusk: dark,
                        state: State::Rest,
                        ..REST
                    };
                    let piece = Piece {
                        smooth: size == [320, 240],
                        ..piece(look, size, radius, 2.0)
                    };
                    let ground = ground(paper);
                    let one = laid(piece, at, &ground);
                    let other = drawn(&gpu, &mut card, piece, at, &ground);
                    let (mean, most, worst) = apart(&one, &other, ground.width, piece, at);
                    println!(
                        "{kind:?} dark {dark} {size:?} ground {paper}: {mean:.2} {most} {worst}"
                    );
                    // Past the end of the ground each blur goes on with the last pixels in its way,
                    // which shows with much contrast
                    let (means, mosts, worsts) = if radius > 0.0 {
                        (1.0, 3, 8)
                    } else {
                        (1.5, 20, 36)
                    };
                    if mean > means || most > mosts || worst > worsts {
                        wrong.push((kind, dark, size, paper, mean, most, worst));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Maia is drawn at 70 to 200 % on screens that count one to two pixels a point, so that a menu,
/// a button or a sidebar may have any of these sizes.
#[test]
fn the_card_and_the_processor_agree_at_every_size() {
    let Some(gpu) = card() else { return };
    let mut card = Card::default();
    let mut dice = Dice(0x6d61_6961);
    let mut wrong = Vec::new();
    for scale in [0.7, 0.8, 0.9, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0] {
        for (least, most, round) in [(18, 64, true), (70, 190, false)] {
            let mut side = |more: usize| {
                let points = least + dice.whole(most - least) + more;
                ((points as f32 * scale) as usize).min(380)
            };
            let size = [side(20), side(0)];
            let dark = dice.whole(2) == 0;
            let (radius, paper) = (if round { 99.0 } else { 12.0 }, dice.whole(3));
            let look = Look {
                dark,
                dusk: dark,
                ..REST
            };
            let piece = Piece {
                smooth: !round,
                ..piece(look, size, radius * scale, scale)
            };
            let at = [dice.whole(40) as i32, dice.whole(20) as i32];
            let ground = ground(paper);
            let one = laid(piece, at, &ground);
            let other = drawn(&gpu, &mut card, piece, at, &ground);
            let (mean, most, worst) = apart(&one, &other, ground.width, piece, at);
            let what =
                format!("{scale} {size:?} at {at:?} dark {dark} {paper}: {mean:.2} {most} {worst}");
            println!("{what}");
            if mean > 1.0 || most > 3 || worst > 8 {
                wrong.push(what);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Also where a few rows or columns are all that is left of a piece in the window.
#[test]
fn the_card_and_the_processor_agree_at_each_side_of_the_window() {
    let Some(gpu) = card() else { return };
    let mut card = Card::default();
    let (wide, high) = (300, 200);
    let picture = Picture::new(wide, high, |_, _| [200, 90, 30]);
    for size in [[200, 72], [360, 340]] {
        let piece = piece(REST, size, 30.0, 2.0);
        for left in [1, 5] {
            let [w, h] = size.map(|side| left - side as i32);
            let (right, foot) = (wide as i32 - left, high as i32 - left);
            for at in [[w, 20], [20, h], [right, 20], [20, foot]] {
                let one = laid(piece, at, &picture);
                let other = drawn(&gpu, &mut card, piece, at, &picture);
                let (mean, most, worst) = apart(&one, &other, wide, piece, at);
                println!("{size:?} at {at:?}: {mean:.2} {most} {worst}");
                assert!(worst <= 4, "{size:?} at {at:?} differs by {worst}");
            }
        }
    }
}

#[test]
fn the_card_and_the_processor_agree_on_less_transparency_and_more_contrast() {
    let Some(gpu) = card() else { return };
    let mut card = Card::default();
    for (flat, strong) in [(true, false), (false, true), (true, true)] {
        for (size, dark) in [([120.0, 36.0], false), ([200.0, 160.0], true)] {
            for paper in 0..3 {
                let look = Look {
                    flat,
                    strong,
                    dark,
                    dusk: dark,
                    ..REST
                };
                let Placed { piece, at, .. } = handed_over(look, size);
                let picture = ground(paper);
                let one = laid(piece, at, &picture);
                let other = drawn(&gpu, &mut card, piece, at, &picture);
                let (mean, most, worst) = apart(&one, &other, picture.width, piece, at);
                println!("flat {flat} strong {strong} {size:?} {paper}: {mean:.2} {most} {worst}");
                assert!(mean <= 0.5 && most <= 2 && worst <= 4);
            }
        }
    }
}

#[test]
fn the_card_and_the_processor_veil_the_same() {
    let Some(gpu) = card() else { return };
    let mut card = Card::default();
    for hard in [false, true] {
        for side in [Side::Top, Side::Bottom] {
            for ground in [[255; 3], [30, 30, 30], [200, 220, 240]] {
                for paper in 0..3 {
                    let Placed { piece, at, .. } = bar(ground, side, hard, 52.0, 40.0);
                    let picture = self::ground(paper);
                    let one = laid(piece, at, &picture);
                    let other = drawn(&gpu, &mut card, piece, at, &picture);
                    let (mean, most, worst) = apart(&one, &other, picture.width, piece, at);
                    println!("{side:?} hard {hard} {ground:?} {paper}: {mean:.2} {most} {worst}");
                    assert!(mean <= 0.5 && most <= 2 && worst <= 4);
                }
            }
        }
    }
}

/// A window with one piece of glass for each kind, over a ground of two colours. The last of them
/// lies in something that is half faded, where Rune gives no ground.
fn window(dark: bool) -> El {
    let around = Environment {
        dark,
        ..Environment::default()
    };
    let piece = |glass: Glass, x: f32| {
        glass
            .without_shadow()
            .on(el(), around)
            .absolute(x, 20.0)
            .size(60.0, 60.0)
    };
    let blue = color([0, 122, 255]);
    let (left, right) = (color([200, 40, 60]), color([40, 160, 90]));
    el().size(SIZE.0, SIZE.1)
        .child(el().absolute(0.0, 0.0).size(SIZE.0, 50.0).fill(left))
        .child(el().absolute(0.0, 50.0).size(SIZE.0, 50.0).fill(right))
        .child(piece(Glass::regular(), 10.0))
        .child(piece(Glass::clear(), 90.0))
        .child(piece(Glass::tinted(blue), 170.0))
        .child(
            el().absolute(240.0, 0.0)
                .size(80.0, 100.0)
                .opacity(0.5)
                .rotate(3.0)
                .child(piece(Glass::regular(), 10.0)),
        )
}

fn color(bytes: [u8; 3]) -> Color {
    let [r, g, b] = bytes.map(|c| rune::color::srgb_decode(f32::from(c) / 255.0));
    Color { r, g, b, a: 1.0 }
}

const SIZE: (f32, f32) = (320.0, 100.0);

/// That window in a program that nobody sees.
fn program(card: Card, dark: bool) -> Option<HeadlessStepper<bool>> {
    let (gpu, _) = self::card()?;
    let spec = AppSpec::new(
        "glass",
        SIZE,
        if dark { || true } else { || false },
        |dark: &bool, _: &mut Cx<bool>| window(*dark),
    );
    let config = HeadlessStepperConfig::default().scale(2.0).dark(dark);
    let app = App::new(spec).effect_compositor(Painting::with(card));
    Some(
        app.headless_stepper_with_gpu(Arc::new(gpu), config)
            .unwrap(),
    )
}

/// What the card shows in the middle of the upper half of each piece, and beside it.
fn shown(card: Card, dark: bool) -> Option<[([u8; 4], [u8; 4]); 4]> {
    let mut stepper = program(card, dark)?;
    let (frame, _) = stepper.step_and_read_rgba().unwrap();
    let at = |x: u32, y: u32| frame.pixel(x, y).unwrap();
    Some([80, 240, 400, 560].map(|x| (at(x, 80), at(x, 20))))
}

fn far(one: [u8; 4], other: [u8; 4]) -> u8 {
    let parts = one.iter().zip(other);
    parts.map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0)
}

#[test]
fn the_card_takes_the_programs_and_says_why_it_takes_no_others() {
    let Some((gpu, key)) = card() else { return };
    for format in [
        TextureFormat::Bgra8Unorm,
        TextureFormat::Bgra8UnormSrgb,
        TextureFormat::Rgba16Float,
    ] {
        let mut card = Card::default();
        let begun = Instant::now();
        let took = card.begin(&gpu.device, key, [format; 2]);
        println!("the programs for {format:?} took {:?}", begun.elapsed());
        assert_eq!(took, Begun::Ready, "{format:?}: {:?}", card.failed());
    }
    let mut card = Card::with(["fn", "fn"]);
    let begun = card.begin(&gpu.device, key, [TextureFormat::Bgra8Unorm; 2]);
    assert_eq!(begun, Begun::Refused);
    let why = card.failed().unwrap();
    println!("{why}");
    assert_ne!(why, "");
}

#[test]
fn a_window_shows_glass_wherever_it_was_asked_for() {
    for dark in [false, true] {
        let Some(shown) = shown(Card::default(), dark) else {
            return;
        };
        println!("{shown:?}");
        for (index, (glass, ground)) in shown.into_iter().enumerate() {
            let plain = if dark { 20 } else { 242 };
            if index < 2 {
                assert!(
                    far(glass, [plain, plain, plain, 255]) > 2,
                    "piece {index} is plain: {glass:?}"
                );
            }
            assert!(
                far(glass, ground) > 8,
                "piece {index} is not painted: {glass:?}"
            );
        }
    }
}

/// A window never waits for its programs: it begins with the plain colour, and glass fades over
/// that once it can be had, without going back or jumping.
#[test]
fn glass_fades_over_the_plain_colour_once_the_programs_are_there() {
    let card = Card {
        patience: Duration::ZERO,
        ..Card::default()
    };
    let Some(mut stepper) = program(card, true) else {
        return;
    };
    let end = Instant::now() + Duration::from_mins(2);
    let mut seen = Vec::new();
    // As long as it is plain, and then for more frames than the fade takes
    let mut more = 20;
    while more > 0 {
        assert!(Instant::now() < end, "it never turned to glass");
        let (frame, _) = stepper.step_and_read_rgba().unwrap();
        let [red, ..] = frame.pixel(80, 80).unwrap();
        seen.push(red);
        if red == 20 {
            std::thread::sleep(Duration::from_millis(5));
        } else {
            more -= 1;
        }
    }
    seen.dedup();
    println!("{seen:?}");
    assert_eq!(seen.first(), Some(&20));
    assert!(seen.is_sorted(), "{seen:?}");
    assert!(seen.len() > 5, "it jumped: {seen:?}");
}

/// A picture of a kind that `begin` was not told of: no frame waits for its program, and the next
/// one knows that it is missing.
#[test]
fn a_kind_of_picture_nobody_spoke_of_is_not_waited_for() {
    let Some((gpu, key)) = card() else { return };
    let mut card = Card::default();
    let (known, other) = (TextureFormat::Bgra8Unorm, TextureFormat::Rgba16Float);
    assert_eq!(card.begin(&gpu.device, key, [known; 2]), Begun::Ready);
    assert!(!card.missed());
    assert!(!card.ready(&gpu.device, other, None));
    assert!(card.missed());
    // The frame after it is plain or has glass, and there is an end to it
    let end = Instant::now() + Duration::from_mins(2);
    while card.begin(&gpu.device, key, [known; 2]) != Begun::Ready {
        assert!(Instant::now() < end && card.failed().is_none());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!card.missed() && card.ready(&gpu.device, other, None));
}

#[test]
fn glass_is_plain_where_the_card_refuses_a_program() {
    let broken = "@fragment fn glass() -> nothing {";
    let [soften, glass] = super::programs::SOURCES;
    for sources in [[broken, glass], [soften, broken]] {
        for dark in [false, true] {
            let Some(shown) = shown(Card::with(sources), dark) else {
                return;
            };
            println!("{shown:?}");
            let plain = if dark {
                [20, 20, 20, 255]
            } else {
                [242, 242, 242, 255]
            };
            let [regular, clear, tinted, faded] = shown.map(|(glass, _)| glass);
            assert!(far(regular, plain) <= 1, "{regular:?}");
            assert!(far(clear, plain) <= 1, "{clear:?}");
            assert!(far(tinted, [0, 122, 255, 255]) <= 1, "{tinted:?}");
            assert!(far(faded, shown[3].1) > 8, "{faded:?}");
        }
    }
}

/// What Rune is asked to draw for a piece of this size at this place.
fn asked(at: f32, size: f32) -> (Instance, Placed) {
    let view = |(at, size): &(f32, f32), _: &mut Cx<(f32, f32)>| {
        let glass = Glass::regular().corners([8.0; 4]).without_shadow();
        let piece = glass.on(el(), Environment::default());
        el().size(260.0, 190.0)
            .child(piece.absolute(*at, *at).size(*size, *size))
    };
    let mut runtime = Runtime::new((at, size), view, (260.0, 190.0), Env::new(false, 2.0));
    runtime.frame(0.0);
    let mut all = runtime.instances.iter().copied();
    let instance = all.find(|one| one.kind() == Some(Kind::Effect)).unwrap();
    (instance, Placed::of(&instance, [0.0; 2]).unwrap())
}

#[test]
fn glass_is_plain_at_its_new_place_where_there_is_no_room_for_its_pictures() {
    let Some(on) = card() else { return };
    let ground = ground(0);
    let mut card = Card::default();
    let (instance, placed) = asked(10.0, 40.0);
    let little = Picture::new(128, 128, |_, _| [90; 3]);
    let (_, painted) = drawn_as(&on, &mut card, &instance, &placed, &little);
    assert_eq!(painted, Painted::Glass);

    // The next frame has it somewhere else, over more ground than the card has room for
    card.most = 16;
    let (instance, placed) = asked(60.0, 120.0);
    let (picture, painted) = drawn_as(&on, &mut card, &instance, &placed, &ground);
    assert_eq!(painted, Painted::Plain);
    let at = |x: usize, y: usize| picture[(y * ground.width + x) * 4..][..3].to_vec();
    assert_eq!(at(240, 240), [242; 3]);
    let old = (30 * ground.width + 30) * 4;
    assert_eq!(at(30, 30), ground.pixels[old..old + 3]);
}

#[test]
fn the_card_is_told_as_much_as_it_reads() {
    let piece = piece(REST, [64, 64], 32.0, 2.0);
    let place = Place {
        at: [0.0; 2],
        known: [0.0; 4],
        opacity: 1.0,
        behind: 0.0,
        linear_light: false,
        clip: [0.0; 4],
        fade: [0; 4],
        origin: [0.0; 2],
        target: [1.0; 2],
    };
    let small = Small {
        step: 1.0,
        grid: [0.0; 2],
        size: [1.0; 2],
        far_step: 0.0,
        beyond: 0.0,
        far_size: [1.0; 2],
    };
    assert!(of_piece(&piece, &place, &small).is_full());
}
