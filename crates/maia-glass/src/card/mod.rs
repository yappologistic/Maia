//! Glass painted by the graphics card.
//!
//! For each piece the ground is made smaller, blurred twice, and made smaller and blurred once
//! more for what is far around. That happens before the piece is drawn, in pictures of its own.
//! Then one program looks at all of them for every pixel of the piece.
//!
//! Anything of this may fail: a program that the card does not take, a picture there is no memory
//! for, a place whose ground Rune cannot give. What must hold then is that glass that was asked for
//! is painted, in the plain colour it falls back to. [`Card::begin`] says whether the programs are
//! there, and [`Card::paint`] draws a piece plain wherever the rest did not come about.

mod numbers;
#[cfg(test)]
mod tests;

use rune::color::srgb_encode;
use rune::compose::DeviceKey;
use rune::gpu::health::{ScopeErrors, with_error_scopes};
use rune::gpu::{
    AddressMode, BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout,
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType, BlendState,
    Buffer, BufferBinding, BufferBindingType, BufferDescriptor, BufferSize, BufferUsages, Color,
    ColorTargetState, ColorWrites, CommandEncoder, Device, Extent3d, FilterMode, FragmentState,
    LoadOp, MultisampleState, Operations, PipelineCompilationOptions, PipelineLayout,
    PipelineLayoutDescriptor, PrimitiveState, PrimitiveTopology, Queue, RenderPass,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor,
    Sampler, SamplerBindingType, SamplerDescriptor, ShaderModule, ShaderModuleDescriptor,
    ShaderSource, ShaderStages, StoreOp, TextureDescriptor, TextureDimension, TextureFormat,
    TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, TextureViewDimension,
    VertexState,
};
use rune::render::{CLIP_WGSL, EffectSite};

use crate::cpu::Piece;
use crate::cpu::soft::{margin, remains, step_for};
use crate::model::Material;
use crate::paint::Placed;
use crate::scroll_edge::Veil;
use numbers::{Numbers, PIECE, Place, STEP, Small, of_piece};

/// The small pictures hold more than a screen can show, and smooth slopes.
const FORMAT: TextureFormat = TextureFormat::Rgba16Float;
/// The numbers of one step begin this many bytes after those of the one before.
const STRIDE: u32 = 256;
/// Steps of one piece at most.
const STEPS: usize = 8;

/// What the card needs to draw glass: made once for a device.
struct Tools {
    steps_layout: BindGroupLayout,
    glass_layout: BindGroupLayout,
    sampler: Sampler,
    shrink: RenderPipeline,
    shrink_again: RenderPipeline,
    blur: RenderPipeline,
    glass: ShaderModule,
    glass_pipeline: PipelineLayout,
    /// The last program for each kind of picture that was drawn to.
    drawn: Vec<(TextureFormat, RenderPipeline)>,
    /// Stands for the ground where there is none to look at.
    nothing: Picture,
}

/// A small picture, which may be larger than what is in use of it.
struct Picture {
    size: [u32; 2],
    view: TextureView,
}

/// What one piece of glass keeps from one frame to the next.
#[derive(Default)]
struct Kept {
    /// For which slot of this frame it is.
    index: Option<u32>,
    steps: Option<Buffer>,
    numbers: Option<Buffer>,
    /// Four pictures: blurred a little, a lot, and between the two ways; and the smallest two.
    small: Option<[Picture; 4]>,
    far: Option<[Picture; 2]>,
    group: Option<BindGroup>,
    format: Option<TextureFormat>,
}

/// How a piece was drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Painted {
    Glass,
    /// In the colour it falls back to.
    Plain,
    /// It has no such colour, or can not be seen.
    Nothing,
}

/// The programs: what softens the ground, and what draws a piece.
const SOURCES: [&str; 2] = [include_str!("soften.wgsl"), include_str!("glass.wgsl")];

/// Draws glass with the graphics card.
pub(crate) struct Card {
    device: Option<DeviceKey>,
    tools: Option<Tools>,
    /// Why this device cannot draw glass. It is not tried again.
    failed: Option<String>,
    kept: Vec<Kept>,
    used: usize,
    /// The longest side a picture can have on this device.
    most: u32,
    sources: [&'static str; 2],
}

impl Default for Card {
    fn default() -> Self {
        Self::with(SOURCES)
    }
}

fn program(device: &Device, label: &str, source: &str) -> ShaderModule {
    device.create_shader_module(ShaderModuleDescriptor {
        label: Some(label),
        source: ShaderSource::Wgsl(format!("{CLIP_WGSL}\n{source}").into()),
    })
}

fn programs(device: &Device, [soften, glass]: [&str; 2]) -> [ShaderModule; 2] {
    rune::gpu::register_wgsl_compiler();
    [
        program(device, "glass steps", soften),
        program(device, "glass", glass),
    ]
}

fn pipeline(
    device: &Device,
    layout: &PipelineLayout,
    module: &ShaderModule,
    [vertex, fragment]: [&str; 2],
    format: TextureFormat,
    blend: Option<BlendState>,
) -> RenderPipeline {
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(fragment),
        layout: Some(layout),
        vertex: VertexState {
            module,
            entry_point: Some(vertex),
            compilation_options: PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: PrimitiveState {
            topology: if blend.is_some() {
                PrimitiveTopology::TriangleStrip
            } else {
                PrimitiveTopology::TriangleList
            },
            ..Default::default()
        },
        depth_stencil: None,
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: PipelineCompilationOptions::default(),
            targets: &[Some(ColorTargetState {
                format,
                blend,
                write_mask: ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn layout(device: &Device, label: &str, moving: bool, pictures: &[u32]) -> BindGroupLayout {
    let entry = |binding, ty| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::VERTEX_FRAGMENT,
        ty,
        count: None,
    };
    let mut entries = vec![
        entry(
            0,
            BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: moving,
                min_binding_size: None,
            },
        ),
        entry(2, BindingType::Sampler(SamplerBindingType::Filtering)),
    ];
    entries.extend(pictures.iter().map(|binding| {
        entry(
            *binding,
            BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: true },
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
        )
    }));
    entries.sort_by_key(|entry| entry.binding);
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

impl Tools {
    fn new(device: &Device, [soften, glass]: [ShaderModule; 2]) -> Self {
        let steps_layout = layout(device, "glass steps", true, &[1, 3]);
        let glass_layout = layout(device, "glass", false, &[1, 3, 4, 5]);
        let of = |layout: &BindGroupLayout| {
            device.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("glass"),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            })
        };
        let steps = of(&steps_layout);
        let step = |name| pipeline(device, &steps, &soften, ["whole", name], FORMAT, None);
        Self {
            shrink: step("shrink"),
            shrink_again: step("shrink_again"),
            blur: step("blur"),
            glass,
            glass_pipeline: of(&glass_layout),
            sampler: device.create_sampler(&SamplerDescriptor {
                label: Some("glass"),
                address_mode_u: AddressMode::ClampToEdge,
                address_mode_v: AddressMode::ClampToEdge,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            }),
            steps_layout,
            glass_layout,
            drawn: Vec::new(),
            nothing: Picture::new(device, [1, 1]),
        }
    }

    /// Adds the program that draws pieces to pictures of `format`.
    fn add(&mut self, device: &Device, format: TextureFormat) {
        if self.drawn.iter().any(|(of, _)| *of == format) {
            return;
        }
        let made = pipeline(
            device,
            &self.glass_pipeline,
            &self.glass,
            ["placed", "glass"],
            format,
            Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        self.drawn.push((format, made));
    }
}

impl Tools {
    /// What the program that draws a piece reads: its numbers, its ground, and the blurred ones.
    fn group(
        &self,
        device: &Device,
        numbers: &Buffer,
        ground: &TextureView,
        [middle, wide, far]: [&TextureView; 3],
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("glass"),
            layout: &self.glass_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: numbers.as_entire_binding(),
                },
                seen(1, ground),
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&self.sampler),
                },
                seen(3, middle),
                seen(4, wide),
                seen(5, far),
            ],
        })
    }
}

impl Picture {
    fn new(device: &Device, [width, height]: [u32; 2]) -> Self {
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("glass"),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        Self {
            size: [width, height],
            view: texture.create_view(&TextureViewDescriptor::default()),
        }
    }
}

/// What of `errors` there is, in words.
fn told(errors: ScopeErrors) -> Option<String> {
    let ScopeErrors {
        memory,
        internal,
        validation,
    } = errors;
    let first = validation.or(internal).or(memory)?;
    Some(first.to_string())
}

/// Sees to pictures with room for `size`: those that are there, unless they are too small or far
/// too large. Nothing is kept where there is no memory for them, or where a side would be longer
/// than `most`, which is what the card can do.
fn room<const N: usize>(
    kept: &mut Option<[Picture; N]>,
    device: &Device,
    size: [u32; 2],
    most: u32,
) -> Option<()> {
    let fits = kept
        .as_ref()
        .and_then(|all| all.first())
        .is_some_and(|one| {
            let mut sides = one.size.iter().zip(size);
            sides.all(|(has, asked)| *has >= asked && *has <= asked * 2 + 64)
        });
    if !fits {
        if size.iter().any(|side| *side > most) {
            *kept = None;
            return None;
        }
        // Some more than asked, so that a piece that grows does not need new ones every frame
        let size = size.map(|side| (side + side / 8).next_multiple_of(32).min(most));
        *kept = None;
        let (made, errors) = with_error_scopes(device, || {
            std::array::from_fn(|_| Picture::new(device, size))
        });
        if told(errors).is_none() {
            *kept = Some(made);
        }
    }
    kept.is_some().then_some(())
}

fn buffer(device: &Device, size: u64) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some("glass"),
        size,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is brought into the range first"
)]
fn cells(count: f32) -> u32 {
    count.ceil().clamp(1.0, 65536.0) as u32
}

#[expect(clippy::cast_precision_loss, reason = "a picture is not that large")]
fn px(count: usize) -> f32 {
    count as f32
}

/// A colour that is light, as the screen counts it.
fn encoded([r, g, b, a]: [f32; 4]) -> [f32; 4] {
    let [r, g, b] = [r, g, b].map(srgb_encode);
    [r, g, b, a]
}

/// One step: what it reads, what it makes, and its numbers.
struct Step<'a> {
    with: &'a RenderPipeline,
    from: &'a TextureView,
    to: &'a TextureView,
    size: [u32; 2],
    numbers: Numbers<STEP>,
}

impl Card {
    const fn with(sources: [&'static str; 2]) -> Self {
        Self {
            device: None,
            tools: None,
            failed: None,
            kept: Vec::new(),
            used: 0,
            most: 0,
            sources,
        }
    }

    /// Before the first piece of a frame, which is drawn in `format`. Says whether glass can be
    /// drawn on this device at all.
    pub(crate) fn begin(&mut self, device: &Device, key: DeviceKey, format: TextureFormat) -> bool {
        if self.device != Some(key) {
            self.clear();
            self.device = Some(key);
            self.most = device.limits().max_texture_dimension_2d;
        }
        self.used = 0;
        self.ready(device, format)
    }

    /// Why this device draws glass plain, if it does.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// Makes the programs for pictures of `format`, unless they are there or were refused before.
    fn ready(&mut self, device: &Device, format: TextureFormat) -> bool {
        if self.failed.is_some() {
            return false;
        }
        let there = |tools: &Tools| tools.drawn.iter().any(|(of, _)| *of == format);
        if self.tools.as_ref().is_some_and(there) {
            return true;
        }
        if self.tools.is_none() {
            // A program that is refused says why, and what is made of it only that it was refused
            let (programs, errors) = with_error_scopes(device, || programs(device, self.sources));
            self.failed = told(errors);
            if self.failed.is_none() {
                let (tools, errors) = with_error_scopes(device, || Tools::new(device, programs));
                self.failed = told(errors);
                self.tools = Some(tools);
            }
        }
        if self.failed.is_none()
            && let Some(tools) = &mut self.tools
        {
            let ((), errors) = with_error_scopes(device, || tools.add(device, format));
            self.failed = told(errors);
        }
        if self.failed.is_some() {
            self.tools = None;
        }
        self.failed.is_none()
    }

    /// Blurs the ground of the piece at `site`, before it is drawn.
    pub(crate) fn soften(
        &mut self,
        (device, queue): (&Device, &Queue),
        encoder: &mut CommandEncoder,
        site: &EffectSite<'_>,
        placed: &Placed,
    ) -> Option<()> {
        let backdrop = site.backdrop?;
        if !self.ready(device, site.format) {
            return None;
        }
        let tools = self.tools.as_ref()?;
        if self.kept.len() <= self.used {
            self.kept.push(Kept::default());
        }
        let kept = self.kept.get_mut(self.used)?;
        self.used += 1;
        // What it holds is for an earlier frame until all of this one is there
        kept.index = None;

        let Placed { piece, behind, .. } = *placed;
        let blur = &piece.material.blur;
        let wide = |points: f32| {
            let sigma = points * piece.scale;
            if sigma.is_finite() {
                sigma.clamp(0.0, 2048.0)
            } else {
                0.0
            }
        };
        let (middle, more, far) = (wide(blur.middle), wide(blur.wide), wide(blur.far));
        let step = step_for(middle * piece.material.coarse());
        let place = Place::of(site, placed);
        let [left, top, right, foot] = place.known;
        let at = place.at;
        // The cells begin where the piece does, so that it does not flicker when it moves
        let cell = px(step);
        let begin = |known: f32, at: f32| at - ((at - known) / cell).floor() * cell;
        let [at_x, at_y] = at;
        let grid = [begin(left, at_x), begin(top, at_y)];
        let [grid_x, grid_y] = grid;
        let size = [
            cells((right - grid_x) / cell),
            cells((foot - grid_y) / cell),
        ];
        #[expect(clippy::cast_precision_loss, reason = "65536 at most")]
        let used = size.map(|side| side as f32);
        let mut small = Small {
            step: cell,
            grid,
            size: used,
            far_step: 0.0,
            beyond: 0.0,
            far_size: [1.0; 2],
        };
        let fars = far / cell;
        let times = step_for(fars);
        let mut far_size = [1; 2];
        if far > 0.0 {
            let beyond = margin(remains(fars, times));
            small.far_step = px(times);
            small.beyond = px(beyond);
            far_size = used.map(|side| cells((side / px(times)).ceil() + 2.0 * px(beyond)));
            #[expect(clippy::cast_precision_loss, reason = "65536 at most")]
            let as_numbers = far_size.map(|side| side as f32);
            small.far_size = as_numbers;
        }
        room(&mut kept.small, device, size, self.most)?;
        room(&mut kept.far, device, far_size, self.most)?;
        let [soft, softer, between, spare] = kept.small.as_ref()?;
        let [far_soft, far_between] = kept.far.as_ref()?;
        let numbers = |read: [f32; 2], way: [f32; 2], sigma: f32| {
            let mut numbers = Numbers::new();
            numbers.put(&read);
            numbers.put(&way);
            numbers.put(&[sigma, px(times), cell, small.beyond]);
            numbers.put(&place.known);
            numbers.put(&grid);
            numbers.put(&[behind, f32::from(u8::from(place.linear_light))]);
            numbers
        };
        let (across, down) = ([1.0, 0.0], [0.0, 1.0]);
        let mut steps = Vec::with_capacity(STEPS);
        let mut add = |with, from, to, size, numbers| {
            steps.push(Step {
                with,
                from,
                to,
                size,
                numbers,
            });
        };
        let [soft, softer] = [&soft.view, &softer.view];
        let [between, spare] = [&between.view, &spare.view];
        add(
            &tools.shrink,
            backdrop,
            spare,
            size,
            numbers(used, across, 0.0),
        );
        let mut blurred = |sigma: f32, to| {
            let sigma = remains(sigma, step);
            add(
                &tools.blur,
                spare,
                between,
                size,
                numbers(used, across, sigma),
            );
            add(&tools.blur, between, to, size, numbers(used, down, sigma));
        };
        blurred(middle, soft);
        if more > middle {
            blurred(more, softer);
        }
        if far > 0.0 {
            let sigma = remains(fars, times);
            let (one, other) = (&far_soft.view, &far_between.view);
            let read = small.far_size;
            add(
                &tools.shrink_again,
                spare,
                one,
                far_size,
                numbers(used, across, 0.0),
            );
            add(
                &tools.blur,
                one,
                other,
                far_size,
                numbers(read, across, sigma),
            );
            add(
                &tools.blur,
                other,
                one,
                far_size,
                numbers(read, down, sigma),
            );
        }

        let room = u64::from(STRIDE) * STEPS as u64;
        let buffer_of_steps = kept.steps.get_or_insert_with(|| buffer(device, room));
        let mut bytes = Vec::with_capacity(steps.len() * STRIDE as usize);
        for (at, step) in steps.iter().enumerate() {
            bytes.resize(at * STRIDE as usize, 0);
            bytes.extend(step.numbers.bytes());
        }
        queue.write_buffer(buffer_of_steps, 0, &bytes);
        for (offset, step) in (0..).step_by(STRIDE as usize).zip(&steps) {
            run(
                tools,
                device,
                encoder,
                (buffer_of_steps, offset),
                step,
                backdrop,
            );
        }

        let all: Vec<u8> = of_piece(&piece, &place, &small).bytes().collect();
        let buffer_of_piece = kept
            .numbers
            .get_or_insert_with(|| buffer(device, PIECE as u64 * 4));
        queue.write_buffer(buffer_of_piece, 0, &all);
        let others = [
            soft,
            if more > middle { softer } else { soft },
            &far_soft.view,
        ];
        kept.group = Some(tools.group(device, buffer_of_piece, backdrop, others));
        kept.format = Some(site.format);
        kept.index = Some(site.index);
        Some(())
    }

    /// Draws the piece at `site`: as glass where [`Self::soften`] could do its part, else plain.
    pub(crate) fn paint(
        &mut self,
        tools: (&Device, &Queue),
        pass: &mut RenderPass<'_>,
        site: &EffectSite<'_>,
        placed: &Placed,
    ) -> Painted {
        if self.draw(pass, site).is_some() {
            Painted::Glass
        } else if self.plain(tools, pass, site, placed).is_some() {
            Painted::Plain
        } else {
            Painted::Nothing
        }
    }

    /// Draws the piece at `site`, whose ground was blurred before.
    fn draw(&self, pass: &mut RenderPass<'_>, site: &EffectSite<'_>) -> Option<()> {
        let tools = self.tools.as_ref()?;
        let here = |kept: &&Kept| kept.index == Some(site.index);
        let kept = self.kept.iter().take(self.used).find(here)?;
        let format = |(format, _): &&(TextureFormat, _)| Some(*format) == kept.format;
        let (_, drawn) = tools.drawn.iter().find(format)?;
        pass.set_pipeline(drawn);
        pass.set_bind_group(0, kept.group.as_ref()?, &[]);
        pass.draw(0..4, 0..1);
        Some(())
    }

    /// Draws the piece at `site` as the plain colour it falls back to, where its ground is not to be
    /// had. A piece that fades away with what it lies in has none, for one.
    fn plain(
        &mut self,
        (device, queue): (&Device, &Queue),
        pass: &mut RenderPass<'_>,
        site: &EffectSite<'_>,
        placed: &Placed,
    ) -> Option<()> {
        if !self.ready(device, site.format) {
            return None;
        }
        let tools = self.tools.as_ref()?;
        let fallen = site.instance.effect_fallback_rect()?;
        let place = Place::of(site, placed);
        // Rune has its colours as it mixes them: as the screen counts, or as light
        let counted = |color| {
            if place.linear_light {
                encoded(color)
            } else {
                color
            }
        };
        let piece = Piece {
            material: Material {
                // Past the end of a bar there is nothing of it
                veil: placed.piece.material.veil.map(Veil::whole),
                ..Material::plain(counted(fallen.fill), counted(fallen.border))
            },
            ..placed.piece
        };
        let all: Vec<u8> = of_piece(&piece, &place, &Small::NONE).bytes().collect();
        let numbers = buffer(device, PIECE as u64 * 4);
        queue.write_buffer(&numbers, 0, &all);
        let group = tools.group(
            device,
            &numbers,
            &tools.nothing.view,
            [&tools.nothing.view; 3],
        );
        let (_, drawn) = tools.drawn.iter().find(|(of, _)| *of == site.format)?;
        pass.set_pipeline(drawn);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..4, 0..1);
        Some(())
    }

    /// Gives back what the frame just drawn did not need.
    pub(crate) fn finish(&mut self) {
        self.kept.truncate(self.used);
    }

    /// Gives back the pictures. The programs stay, which take longest to make.
    pub(crate) fn rest(&mut self) -> bool {
        let had = !self.kept.is_empty();
        self.kept.clear();
        self.used = 0;
        had
    }

    /// Gives back everything that was made on the device.
    pub(crate) fn clear(&mut self) {
        *self = Self::with(self.sources);
    }
}

fn seen(binding: u32, view: &TextureView) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: BindingResource::TextureView(view),
    }
}

fn run(
    tools: &Tools,
    device: &Device,
    encoder: &mut CommandEncoder,
    (buffer, offset): (&Buffer, u32),
    step: &Step<'_>,
    ground: &TextureView,
) {
    let group = device.create_bind_group(&BindGroupDescriptor {
        label: Some("glass step"),
        layout: &tools.steps_layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer,
                    offset: 0,
                    size: BufferSize::new(STEP as u64 * 4),
                }),
            },
            seen(1, step.from),
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Sampler(&tools.sampler),
            },
            seen(3, ground),
        ],
    });
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some("glass step"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: step.to,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(Color::default()),
                store: StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let [width, height] = step.size;
    #[expect(clippy::cast_precision_loss, reason = "65536 at most")]
    pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
    pass.set_scissor_rect(0, 0, width, height);
    pass.set_pipeline(step.with);
    pass.set_bind_group(0, &group, &[offset]);
    pass.draw(0..3, 0..1);
}
