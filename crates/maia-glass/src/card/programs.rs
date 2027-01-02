//! The programs for the graphics card, and the thread they are made on.
//!
//! macOS translates a program it has never seen in up to half a second. Nobody may wait for that,
//! so it is done beside the thread that draws, and glass is a plain colour until it is done. macOS
//! keeps the result: the next start has the programs within the few milliseconds of [`PATIENCE`].

use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use rune::gpu::health::{ScopeErrors, with_error_scopes};
use rune::gpu::{
    AddressMode, BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout,
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType, BlendState,
    Buffer, BufferBindingType, ColorTargetState, ColorWrites, Device, FilterMode, FragmentState,
    MultisampleState, PipelineCompilationOptions, PipelineLayout, PipelineLayoutDescriptor,
    PrimitiveState, PrimitiveTopology, RenderPipeline, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderModule, ShaderModuleDescriptor, ShaderSource,
    ShaderStages, TextureFormat, TextureSampleType, TextureView, TextureViewDimension, VertexState,
};
use rune::render::CLIP_WGSL;

use super::{FORMAT, Picture, seen};

/// What softens the ground, and what draws a piece.
pub(super) const SOURCES: [&str; 2] = [include_str!("soften.wgsl"), include_str!("glass.wgsl")];

/// How long the first frame with glass waits for the programs, so that glass does not begin as a
/// plain colour each time Maia is started. Pictures and tests wait as long as it takes, to come out
/// the same every time.
pub(super) const PATIENCE: Duration = if cfg!(any(test, feature = "everywhere")) {
    Duration::from_mins(2)
} else {
    Duration::from_millis(40)
};

/// After this long the card is taken for one that will never have them, so that no window goes on
/// asking for frames.
const LONGEST: Duration = Duration::from_secs(20);

/// Something that is made on a thread of its own.
enum Work<T> {
    /// Since when.
    Going(Receiver<Result<T, String>>, Instant),
    Done(T),
    /// Why it cannot be had.
    Failed(String),
}

impl<T: Send + 'static> Work<T> {
    fn begin(job: impl FnOnce() -> Result<T, String> + Send + 'static) -> Self {
        let (sender, going) = channel();
        let begun = thread::Builder::new()
            .name("glass programs".into())
            .spawn(move || sender.send(job()));
        match begun {
            Ok(_) => Self::Going(going, Instant::now()),
            Err(error) => Self::Failed(format!("no thread for it: {error}")),
        }
    }

    /// Takes what is done, and waits for it until `end` at most.
    fn look(&mut self, end: Option<Instant>) {
        let Self::Going(going, since) = self else {
            return;
        };
        let left = end.map(|end| end.saturating_duration_since(Instant::now()));
        let got = match left.filter(|left| !left.is_zero()) {
            Some(left) => going.recv_timeout(left).map_err(|error| match error {
                RecvTimeoutError::Timeout => TryRecvError::Empty,
                RecvTimeoutError::Disconnected => TryRecvError::Disconnected,
            }),
            None => going.try_recv(),
        };
        *self = match got {
            Ok(Ok(done)) => Self::Done(done),
            Ok(Err(why)) => Self::Failed(why),
            Err(TryRecvError::Empty) if since.elapsed() < LONGEST => return,
            Err(TryRecvError::Empty) => Self::Failed(format!("it is not done after {LONGEST:?}")),
            Err(TryRecvError::Disconnected) => Self::Failed("its thread ended early".into()),
        };
    }

    fn done(&self) -> Option<&T> {
        if let Self::Done(done) = self {
            Some(done)
        } else {
            None
        }
    }

    fn failed(&self) -> Option<&str> {
        if let Self::Failed(why) = self {
            Some(why)
        } else {
            None
        }
    }
}

/// The programs that soften the ground.
pub(super) struct Steps {
    pub shrink: RenderPipeline,
    pub shrink_again: RenderPipeline,
    pub blur: RenderPipeline,
}

/// What the card needs to draw glass: made once for a device.
pub(super) struct Tools {
    device: Device,
    source: &'static str,
    pub steps_layout: BindGroupLayout,
    glass_layout: BindGroupLayout,
    pub sampler: Sampler,
    glass_pipeline: PipelineLayout,
    steps: Work<Steps>,
    /// The last program for each kind of picture that was drawn to.
    drawn: Vec<(TextureFormat, Work<RenderPipeline>)>,
    /// Stands for the ground where there is none to look at.
    pub nothing: Picture,
}

fn program(device: &Device, label: &str, source: &str) -> ShaderModule {
    rune::gpu::register_wgsl_compiler();
    device.create_shader_module(ShaderModuleDescriptor {
        label: Some(label),
        source: ShaderSource::Wgsl(format!("{CLIP_WGSL}\n{source}").into()),
    })
}

/// Makes a program with `make` out of `source`, or says why the card does not take it.
fn made<T>(
    device: &Device,
    (label, source): (&str, &str),
    make: impl FnOnce(&ShaderModule) -> T,
) -> Result<T, String> {
    // A program that is refused says why, and what is made of it only that it was refused
    let (module, errors) = with_error_scopes(device, || program(device, label, source));
    if let Some(why) = told(errors) {
        return Err(why);
    }
    let (made, errors) = with_error_scopes(device, || make(&module));
    told(errors).map_or(Ok(made), Err)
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

fn pipeline_layout(device: &Device, layout: &BindGroupLayout) -> PipelineLayout {
    device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("glass"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    })
}

impl Tools {
    /// Begins to make the programs out of `sources`. What is returned is there at once.
    pub(super) fn new(device: &Device, [soften, glass]: [&'static str; 2]) -> Result<Self, String> {
        let (mut tools, errors) = with_error_scopes(device, || Self::around(device, glass));
        if let Some(why) = told(errors) {
            return Err(why);
        }
        let (on, layout) = (device.clone(), pipeline_layout(device, &tools.steps_layout));
        tools.steps = Work::begin(move || {
            made(&on, ("glass steps", soften), |module| {
                let step = |name| pipeline(&on, &layout, module, ["whole", name], FORMAT, None);
                Steps {
                    shrink: step("shrink"),
                    shrink_again: step("shrink_again"),
                    blur: step("blur"),
                }
            })
        });
        Ok(tools)
    }

    /// Everything but the programs.
    fn around(device: &Device, source: &'static str) -> Self {
        let steps_layout = layout(device, "glass steps", true, &[1, 3]);
        let glass_layout = layout(device, "glass", false, &[1, 3, 4, 5]);
        Self {
            device: device.clone(),
            source,
            glass_pipeline: pipeline_layout(device, &glass_layout),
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
            steps: Work::Failed(String::new()),
            drawn: Vec::new(),
            nothing: Picture::new(device, [1, 1]),
        }
    }

    /// Whether the programs that draw to pictures of `format` are there, or why they will never
    /// be. Waits for them until `end` at most.
    pub(super) fn ready(
        &mut self,
        format: TextureFormat,
        end: Option<Instant>,
    ) -> Result<bool, String> {
        if !self.drawn.iter().any(|(of, _)| *of == format) {
            let (device, source) = (self.device.clone(), self.source);
            let layout = self.glass_pipeline.clone();
            let work = Work::begin(move || {
                made(&device, ("glass", source), |module| {
                    let blend = Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING);
                    pipeline(&device, &layout, module, ["placed", "glass"], format, blend)
                })
            });
            self.drawn.push((format, work));
        }
        self.steps.look(end);
        for (of, work) in &mut self.drawn {
            work.look(end.filter(|_| *of == format));
        }
        let drawn = self.drawn.iter().find(|(of, _)| *of == format);
        let drawn = drawn.map(|(_, work)| work);
        let failed = drawn.and_then(Work::failed).or(self.steps.failed());
        if let Some(why) = failed {
            return Err(why.into());
        }
        Ok(self.steps.done().is_some() && drawn.is_some_and(|work| work.done().is_some()))
    }

    /// Whether nothing is being made any more.
    pub(super) fn all_done(&self) -> bool {
        self.steps.done().is_some() && self.drawn.iter().all(|(_, work)| work.done().is_some())
    }

    /// The programs that soften the ground, once they are there.
    pub(super) fn steps(&self) -> Option<&Steps> {
        self.steps.done()
    }

    /// The program that draws to pictures of `format`, once it is there.
    pub(super) fn drawn(&self, format: TextureFormat) -> Option<&RenderPipeline> {
        let (_, work) = self.drawn.iter().find(|(of, _)| *of == format)?;
        work.done()
    }

    /// What the program that draws a piece reads: its numbers, its ground, and the blurred ones.
    pub(super) fn group(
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

/// What of `errors` there is, in words.
pub(super) fn told(errors: ScopeErrors) -> Option<String> {
    let ScopeErrors {
        memory,
        internal,
        validation,
    } = errors;
    let first = validation.or(internal).or(memory)?;
    Some(first.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_arrives_once_it_is_done_and_says_why_it_failed() {
        let (go, wait) = channel::<()>();
        let mut work = Work::begin(move || {
            wait.recv().map_err(|error| error.to_string())?;
            Ok(7)
        });
        work.look(None);
        work.look(Some(Instant::now() + Duration::from_millis(5)));
        assert_eq!((work.done(), work.failed()), (None, None));
        go.send(()).unwrap();
        let end = Instant::now() + Duration::from_mins(1);
        work.look(Some(end));
        assert_eq!(work.done(), Some(&7));

        let mut work = Work::<()>::begin(|| Err("no".into()));
        work.look(Some(end));
        assert_eq!(work.failed(), Some("no"));
        // A thread that ends without a word is no reason to wait for ever
        let (sender, going) = channel();
        drop(sender);
        let mut work = Work::<()>::Going(going, Instant::now());
        work.look(None);
        assert!(work.failed().is_some());
    }

    /// A card that hangs is given up, and a window that waits for it comes to rest.
    #[test]
    fn work_that_never_ends_has_failed_after_a_while() {
        let (_sender, going) = channel();
        let Some(since) = Instant::now().checked_sub(LONGEST) else {
            return;
        };
        let mut work = Work::<()>::Going(going, since);
        work.look(None);
        let why = work.failed().unwrap();
        assert!(why.contains("20s"), "{why}");
    }
}
