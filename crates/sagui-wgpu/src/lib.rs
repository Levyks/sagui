//! GPU-accelerated 2D renderer backend for `sagui` via `wgpu` (DX12 / Metal / Vulkan).
//!
//! Renders antialiased SDF rounded rectangles, strokes, and `swash`-rasterized
//! `R8Unorm` glyph atlas quads in a single instanced pipeline with scissor-rect batching.

use bytemuck::{Pod, Zeroable};
use rustc_hash::FxHashMap;
use sagui_core::color::Color;
use sagui_core::geometry::{Rect, Size};
use sagui_core::render::{RenderCommand, RenderList, TextMeasurer};
use std::sync::Arc;
use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Format;

pub use wgpu;

const ATLAS_SIZE: u32 = 1024;
const ATLAS_PADDING: u32 = 1;

/// Lightweight handle to raw TTF/OTF font bytes (parsed lazily on demand by `swash`).
#[derive(Clone)]
pub struct FontData {
    bytes: Arc<[u8]>,
    offset: u32,
    key: swash::CacheKey,
}

impl FontData {
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        Self::from_arc(bytes.into())
    }

    pub fn from_arc(bytes: Arc<[u8]>) -> Option<Self> {
        let font = FontRef::from_index(&bytes, 0)?;
        let offset = font.offset;
        let key = font.key;
        Some(Self { bytes, offset, key })
    }

    #[inline]
    pub fn as_ref(&self) -> FontRef<'_> {
        FontRef {
            data: &self.bytes,
            offset: self.offset,
            key: self.key,
        }
    }
}

/// Loads a default system sans-serif UI font (Windows/macOS/Linux).
pub fn load_default_system_font() -> Option<FontData> {
    #[cfg(target_os = "windows")]
    let candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\calibri.ttf",
    ];
    #[cfg(target_os = "macos")]
    let candidates = [
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/Library/Fonts/Arial.ttf",
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidates = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    ];

    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if let Some(font) = FontData::from_bytes(bytes) {
                return Some(font);
            }
        }
    }
    None
}

/// `TextMeasurer` backed by `swash` (matching `sagui-sw` metrics).
#[derive(Clone)]
pub struct WgpuTextMeasurer {
    font: Option<FontData>,
}

impl WgpuTextMeasurer {
    pub fn new(font: Option<FontData>) -> Self {
        Self { font }
    }
}

impl TextMeasurer for WgpuTextMeasurer {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        let Some(font_data) = &self.font else {
            let char_count = text.chars().count() as f64;
            return Size::new(char_count * font_size * 0.56, font_size * 1.25);
        };
        let font = font_data.as_ref();
        let px = font_size as f32;
        let metrics = font.metrics(&[]).scale(px);
        let gm = font.glyph_metrics(&[]).scale(px);
        let charmap = font.charmap();

        let mut width = 0.0f32;
        for ch in text.chars() {
            let gid = charmap.map(ch);
            width += gm.advance_width(gid);
        }
        let line_h = (metrics.ascent + metrics.descent + metrics.leading).max(px * 1.25) as f64;
        Size::new(width as f64, line_h)
    }

    /// The wgpu renderer draws every family/weight with its single loaded font, so the
    /// plain measurement is exact.
    fn measure_text_styled(
        &self,
        text: &str,
        font_size: f64,
        _font: &sagui_core::style::FontSpec,
    ) -> Size {
        self.measure_text(text, font_size)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlobalsUniform {
    viewport: [f32; 2],
    is_srgb_target: f32,
    _pad: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct QuadInstance {
    rect: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    params: [f32; 4],
}

impl QuadInstance {
    fn desc() -> wgpu::VertexBufferLayout<'static> {
        use std::mem::size_of;
        wgpu::VertexBufferLayout {
            array_stride: size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: 16,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: 32,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: 48,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        }
    }
}

#[derive(Clone, Copy)]
struct CachedGlyph {
    uv: [f32; 4],
    left: i32,
    top: i32,
    width: u32,
    height: u32,
}

struct GlyphAtlas {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    entries: FxHashMap<(u16, u16), CachedGlyph>,
    scale_cx: ScaleContext,
}

impl GlyphAtlas {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sagui_glyph_atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sagui_glyph_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sagui_glyph_atlas_bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self {
            texture,
            bind_group,
            cursor_x: ATLAS_PADDING,
            cursor_y: ATLAS_PADDING,
            row_height: 0,
            entries: FxHashMap::default(),
            scale_cx: ScaleContext::new(),
        }
    }

    fn get_or_rasterize(
        &mut self,
        queue: &wgpu::Queue,
        font: FontRef<'_>,
        gid: u16,
        px_size: f32,
    ) -> Option<CachedGlyph> {
        let size_key = px_size.round().clamp(1.0, 512.0) as u16;
        let key = (gid, size_key);
        if let Some(&cached) = self.entries.get(&key) {
            return Some(cached);
        }

        let mut scaler = self
            .scale_cx
            .builder(font)
            .size(size_key as f32)
            .hint(true)
            .build();
        let image = Render::new(&[Source::Outline])
            .format(Format::Alpha)
            .render(&mut scaler, gid)?;

        let gw = image.placement.width;
        let gh = image.placement.height;
        if gw == 0 || gh == 0 {
            let empty = CachedGlyph {
                uv: [0.0; 4],
                left: image.placement.left,
                top: image.placement.top,
                width: 0,
                height: 0,
            };
            self.entries.insert(key, empty);
            return Some(empty);
        }

        if self.cursor_x + gw + ATLAS_PADDING > ATLAS_SIZE {
            self.cursor_x = ATLAS_PADDING;
            self.cursor_y += self.row_height + ATLAS_PADDING;
            self.row_height = 0;
        }
        if self.cursor_y + gh + ATLAS_PADDING > ATLAS_SIZE {
            // Reset atlas if completely full (rare in typical UIs).
            self.entries.clear();
            self.cursor_x = ATLAS_PADDING;
            self.cursor_y = ATLAS_PADDING;
            self.row_height = 0;
        }

        let ax = self.cursor_x;
        let ay = self.cursor_y;
        self.cursor_x += gw + ATLAS_PADDING;
        self.row_height = self.row_height.max(gh);

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &image.data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(gw),
                rows_per_image: Some(gh),
            },
            wgpu::Extent3d {
                width: gw,
                height: gh,
                depth_or_array_layers: 1,
            },
        );

        let inv = 1.0 / ATLAS_SIZE as f32;
        let cached = CachedGlyph {
            uv: [
                ax as f32 * inv,
                ay as f32 * inv,
                (ax + gw) as f32 * inv,
                (ay + gh) as f32 * inv,
            ],
            left: image.placement.left,
            top: image.placement.top,
            width: gw,
            height: gh,
        };
        self.entries.insert(key, cached);
        Some(cached)
    }
}

struct DrawBatch {
    scissor: Option<[u32; 4]>,
    start: u32,
    end: u32,
}

enum RenderTarget {
    Surface {
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
    },
    Offscreen {
        texture: wgpu::Texture,
        width: u32,
        height: u32,
    },
}

/// GPU-accelerated `sagui` renderer backed by `wgpu`.
pub struct WgpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    target: RenderTarget,
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    globals_buf: wgpu::Buffer,
    globals_bg: wgpu::BindGroup,
    instance_buf: wgpu::Buffer,
    instance_cap: usize,
    atlas: GlyphAtlas,
    font: Option<FontData>,
    instances: Vec<QuadInstance>,
    batches: Vec<DrawBatch>,
    clip_stack: Vec<Rect>,
}

impl WgpuRenderer {
    /// Creates a windowed `wgpu` renderer targeting `window` (e.g. `Arc<winit::window::Window>`).
    pub fn new(
        window: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        Self::new_with_font(window, width, height, None)
    }

    /// Creates a windowed `wgpu` renderer with optional custom TTF/OTF font bytes.
    pub fn new_with_font(
        window: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
        font_bytes: Option<Arc<[u8]>>,
    ) -> Result<Self, String> {
        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(window)
            .map_err(|e| format!("wgpu create_surface failed: {e}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .map_err(|e| format!("no compatible wgpu adapter found: {e}"))?;

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("sagui_wgpu_device"),
            required_features: wgpu::Features::empty(),
            required_limits:
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| format!("wgpu request_device failed: {e}"))?;

        let caps = surface.get_capabilities(&adapter);
        // Prefer a non-sRGB BGRA/RGBA format if available, otherwise fall back to caps.formats[0].
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let present_mode = if std::env::var_os("BENCH_STRESS").as_deref() == Some("1".as_ref()) {
            wgpu::PresentMode::AutoNoVsync
        } else {
            wgpu::PresentMode::Fifo
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);

        let mut renderer = Self::from_parts(
            device,
            queue,
            RenderTarget::Surface { surface, config },
            format,
        );
        if let Some(custom) = font_bytes.and_then(FontData::from_arc) {
            renderer.font = Some(custom);
        }
        Ok(renderer)
    }

    /// Creates an offscreen headless `wgpu` renderer (useful for GPU tests without a window).
    pub fn new_headless(width: u32, height: u32) -> Result<Self, String> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
            }))
        })
        .map_err(|e| format!("no wgpu adapter found: {e}"))?;

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("sagui_wgpu_headless"),
            required_features: wgpu::Features::empty(),
            required_limits:
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| format!("wgpu request_device failed: {e}"))?;

        let format = wgpu::TextureFormat::Rgba8Unorm;
        let w = width.max(1);
        let h = height.max(1);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sagui_offscreen_target"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        Ok(Self::from_parts(
            device,
            queue,
            RenderTarget::Offscreen {
                texture,
                width: w,
                height: h,
            },
            format,
        ))
    }

    fn from_parts(
        device: wgpu::Device,
        queue: wgpu::Queue,
        target: RenderTarget,
        format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sagui_quad_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sagui_globals_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let atlas_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sagui_atlas_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sagui_pipeline_layout"),
            bind_group_layouts: &[Some(&globals_layout), Some(&atlas_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sagui_quad_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[QuadInstance::desc()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let globals_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sagui_globals_buf"),
            size: std::mem::size_of::<GlobalsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sagui_globals_bg"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buf.as_entire_binding(),
            }],
        });

        let instance_cap = 1024;
        let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sagui_instance_buf"),
            size: (instance_cap * std::mem::size_of::<QuadInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let atlas = GlyphAtlas::new(&device, &atlas_layout);
        let font = load_default_system_font();

        Self {
            device,
            queue,
            target,
            format,
            pipeline,
            globals_buf,
            globals_bg,
            instance_buf,
            instance_cap,
            atlas,
            font,
            instances: Vec::with_capacity(256),
            batches: Vec::with_capacity(16),
            clip_stack: Vec::new(),
        }
    }

    pub fn text_measurer(&self) -> WgpuTextMeasurer {
        WgpuTextMeasurer::new(self.font.clone())
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if let RenderTarget::Surface { surface, config } = &mut self.target {
            if config.width != w || config.height != h {
                config.width = w;
                config.height = h;
                surface.configure(&self.device, config);
            }
        }
    }

    fn current_scissor(&self, scale: f32, surf_w: u32, surf_h: u32) -> Option<[u32; 4]> {
        let clip = self.clip_stack.last().copied()?;
        let x0 = (clip.x0 as f32 * scale).floor().clamp(0.0, surf_w as f32) as u32;
        let y0 = (clip.y0 as f32 * scale).floor().clamp(0.0, surf_h as f32) as u32;
        let x1 = (clip.x1 as f32 * scale)
            .ceil()
            .clamp(x0 as f32, surf_w as f32) as u32;
        let y1 = (clip.y1 as f32 * scale)
            .ceil()
            .clamp(y0 as f32, surf_h as f32) as u32;
        Some([x0, y0, x1 - x0, y1 - y0])
    }

    fn push_instance(&mut self, inst: QuadInstance, scissor: Option<[u32; 4]>) {
        let idx = self.instances.len() as u32;
        self.instances.push(inst);
        if let Some(last) = self.batches.last_mut() {
            if last.scissor == scissor {
                last.end = idx + 1;
                return;
            }
        }
        self.batches.push(DrawBatch {
            scissor,
            start: idx,
            end: idx + 1,
        });
    }

    fn color_f32(c: Color) -> [f32; 4] {
        [
            c.r as f32 / 255.0,
            c.g as f32 / 255.0,
            c.b as f32 / 255.0,
            c.a as f32 / 255.0,
        ]
    }

    fn clear_wgpu_color(&self, c: Color) -> wgpu::Color {
        let srgb_to_lin = |v: u8| -> f64 {
            let f = v as f64 / 255.0;
            if self.format.is_srgb() {
                if f <= 0.04045 {
                    f / 12.92
                } else {
                    ((f + 0.055) / 1.055).powf(2.4)
                }
            } else {
                f
            }
        };
        wgpu::Color {
            r: srgb_to_lin(c.r),
            g: srgb_to_lin(c.g),
            b: srgb_to_lin(c.b),
            a: c.a as f64 / 255.0,
        }
    }

    fn build_instances(&mut self, width: u32, height: u32, dpi_scale: f64, list: &RenderList) {
        self.instances.clear();
        self.batches.clear();
        self.clip_stack.clear();

        let s = dpi_scale as f32;
        for cmd in list.commands() {
            match cmd {
                RenderCommand::PushClip(rect) => {
                    let next = match self.clip_stack.last().copied() {
                        Some(prev) => prev.intersect(*rect),
                        None => *rect,
                    };
                    self.clip_stack.push(next);
                }
                RenderCommand::PopClip => {
                    self.clip_stack.pop();
                }
                RenderCommand::FillRect { rect, brush } => {
                    let color = brush.primary_color();
                    if color.a == 0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
                        continue;
                    }
                    let sc = self.current_scissor(s, width, height);
                    self.push_instance(
                        QuadInstance {
                            rect: [
                                rect.x0 as f32 * s,
                                rect.y0 as f32 * s,
                                rect.width() as f32 * s,
                                rect.height() as f32 * s,
                            ],
                            uv: [0.0; 4],
                            color: Self::color_f32(color),
                            params: [0.0, 0.0, 0.0, 0.0],
                        },
                        sc,
                    );
                }
                RenderCommand::FillRoundedRect { rect, brush } => {
                    let color = brush.primary_color();
                    let r = rect.rect();
                    if color.a == 0 || r.width() <= 0.0 || r.height() <= 0.0 {
                        continue;
                    }
                    let sc = self.current_scissor(s, width, height);
                    self.push_instance(
                        QuadInstance {
                            rect: [
                                r.x0 as f32 * s,
                                r.y0 as f32 * s,
                                r.width() as f32 * s,
                                r.height() as f32 * s,
                            ],
                            uv: [0.0; 4],
                            color: Self::color_f32(color),
                            params: [rect.radii().top_left as f32 * s, 0.0, 0.0, 0.0],
                        },
                        sc,
                    );
                }
                RenderCommand::StrokeRect {
                    rect,
                    brush,
                    width: sw,
                } => {
                    let color = brush.primary_color();
                    if color.a == 0 || *sw <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
                        continue;
                    }
                    let sc = self.current_scissor(s, width, height);
                    self.push_instance(
                        QuadInstance {
                            rect: [
                                rect.x0 as f32 * s,
                                rect.y0 as f32 * s,
                                rect.width() as f32 * s,
                                rect.height() as f32 * s,
                            ],
                            uv: [0.0; 4],
                            color: Self::color_f32(color),
                            params: [0.0, (*sw as f32 * s).max(1.0), 1.0, 0.0],
                        },
                        sc,
                    );
                }
                RenderCommand::StrokeRoundedRect {
                    rect,
                    brush,
                    width: sw,
                } => {
                    let color = brush.primary_color();
                    let r = rect.rect();
                    if color.a == 0 || *sw <= 0.0 || r.width() <= 0.0 || r.height() <= 0.0 {
                        continue;
                    }
                    let sc = self.current_scissor(s, width, height);
                    self.push_instance(
                        QuadInstance {
                            rect: [
                                r.x0 as f32 * s,
                                r.y0 as f32 * s,
                                r.width() as f32 * s,
                                r.height() as f32 * s,
                            ],
                            uv: [0.0; 4],
                            color: Self::color_f32(color),
                            params: [
                                rect.radii().top_left as f32 * s,
                                (*sw as f32 * s).max(1.0),
                                1.0,
                                0.0,
                            ],
                        },
                        sc,
                    );
                }
                RenderCommand::DrawLine {
                    p0,
                    p1,
                    color,
                    width: lw,
                } => {
                    if color.a == 0 || *lw <= 0.0 {
                        continue;
                    }
                    let px_w = (*lw as f32 * s).max(1.0);
                    let pad = px_w + 2.0;
                    let x0 = p0.x as f32 * s;
                    let y0 = p0.y as f32 * s;
                    let x1 = p1.x as f32 * s;
                    let y1 = p1.y as f32 * s;
                    let min_x = x0.min(x1) - pad;
                    let min_y = y0.min(y1) - pad;
                    let max_x = x0.max(x1) + pad;
                    let max_y = y0.max(y1) + pad;
                    let sc = self.current_scissor(s, width, height);
                    self.push_instance(
                        QuadInstance {
                            rect: [min_x, min_y, max_x - min_x, max_y - min_y],
                            uv: [x0 - min_x, y0 - min_y, 0.0, 0.0],
                            color: Self::color_f32(*color),
                            params: [x1 - min_x, y1 - min_y, 3.0, px_w],
                        },
                        sc,
                    );
                }
                RenderCommand::FillCircle {
                    center,
                    radius,
                    color,
                } => {
                    if color.a == 0 || *radius <= 0.0 {
                        continue;
                    }
                    let r = *radius as f32 * s;
                    let sc = self.current_scissor(s, width, height);
                    self.push_instance(
                        QuadInstance {
                            rect: [
                                center.x as f32 * s - r,
                                center.y as f32 * s - r,
                                r * 2.0,
                                r * 2.0,
                            ],
                            uv: [0.0; 4],
                            color: Self::color_f32(*color),
                            params: [r, 0.0, 0.0, 0.0],
                        },
                        sc,
                    );
                }
                RenderCommand::StrokeCircle {
                    center,
                    radius,
                    color,
                    width: sw,
                } => {
                    if color.a == 0 || *radius <= 0.0 || *sw <= 0.0 {
                        continue;
                    }
                    let r = *radius as f32 * s;
                    let sc = self.current_scissor(s, width, height);
                    self.push_instance(
                        QuadInstance {
                            rect: [
                                center.x as f32 * s - r,
                                center.y as f32 * s - r,
                                r * 2.0,
                                r * 2.0,
                            ],
                            uv: [0.0; 4],
                            color: Self::color_f32(*color),
                            params: [r, (*sw as f32 * s).max(1.0), 1.0, 0.0],
                        },
                        sc,
                    );
                }
                RenderCommand::FillPath { path, brush } => {
                    let color = brush.primary_color();
                    let b = path.bounds();
                    if color.a > 0 && b.width() > 0.0 && b.height() > 0.0 {
                        let sc = self.current_scissor(s, width, height);
                        self.push_instance(
                            QuadInstance {
                                rect: [
                                    b.x0 as f32 * s,
                                    b.y0 as f32 * s,
                                    b.width() as f32 * s,
                                    b.height() as f32 * s,
                                ],
                                uv: [0.0; 4],
                                color: Self::color_f32(color),
                                params: [0.0, 0.0, 0.0, 0.0],
                            },
                            sc,
                        );
                    }
                }
                RenderCommand::StrokePath { path, brush, style } => {
                    let color = brush.primary_color();
                    if color.a > 0 && style.width > 0.0 {
                        let pts = path.flatten_points();
                        let px_w = (style.width as f32 * s).max(1.0);
                        let sc = self.current_scissor(s, width, height);
                        for seg in pts.windows(2) {
                            let (x0, y0) = (seg[0].x as f32 * s, seg[0].y as f32 * s);
                            let (x1, y1) = (seg[1].x as f32 * s, seg[1].y as f32 * s);
                            let pad = px_w + 2.0;
                            let min_x = x0.min(x1) - pad;
                            let min_y = y0.min(y1) - pad;
                            let max_x = x0.max(x1) + pad;
                            let max_y = y0.max(y1) + pad;
                            self.push_instance(
                                QuadInstance {
                                    rect: [min_x, min_y, max_x - min_x, max_y - min_y],
                                    uv: [x0 - min_x, y0 - min_y, 0.0, 0.0],
                                    color: Self::color_f32(color),
                                    params: [x1 - min_x, y1 - min_y, 3.0, px_w],
                                },
                                sc,
                            );
                        }
                    }
                }
                RenderCommand::DrawImage { rect, image } => {
                    // Render image pixels via coarse 1x1 or scaled quads for tiny icons, or solid placeholder
                    // if huge; keeps single-pipeline zero-texture-rebind overhead for now.
                    if image.width > 0
                        && image.height > 0
                        && image.width <= 32
                        && image.height <= 32
                    {
                        let cw = (rect.width() as f32 * s) / image.width as f32;
                        let ch = (rect.height() as f32 * s) / image.height as f32;
                        let sc = self.current_scissor(s, width, height);
                        for py in 0..image.height {
                            for px in 0..image.width {
                                let idx = ((py * image.width + px) * 4) as usize;
                                if idx + 3 < image.rgba.len() && image.rgba[idx + 3] > 0 {
                                    let c = Color::rgba(
                                        image.rgba[idx],
                                        image.rgba[idx + 1],
                                        image.rgba[idx + 2],
                                        image.rgba[idx + 3],
                                    );
                                    self.push_instance(
                                        QuadInstance {
                                            rect: [
                                                rect.x0 as f32 * s + px as f32 * cw,
                                                rect.y0 as f32 * s + py as f32 * ch,
                                                cw + 0.5,
                                                ch + 0.5,
                                            ],
                                            uv: [0.0; 4],
                                            color: Self::color_f32(c),
                                            params: [0.0; 4],
                                        },
                                        sc,
                                    );
                                }
                            }
                        }
                    }
                }
                RenderCommand::DrawText {
                    text,
                    origin,
                    font_size,
                    font: _,
                    color,
                } => {
                    if text.is_empty() || color.a == 0 {
                        continue;
                    }
                    let Some(font_data) = self.font.clone() else {
                        continue;
                    };
                    let font = font_data.as_ref();
                    let px_size = (*font_size as f32 * s).max(1.0);
                    let metrics = font.metrics(&[]).scale(px_size);
                    let gm = font.glyph_metrics(&[]).scale(px_size);
                    let charmap = font.charmap();
                    let baseline_y = origin.y as f32 * s + metrics.ascent;
                    let mut pen_x = origin.x as f32 * s;
                    let sc = self.current_scissor(s, width, height);
                    let col = Self::color_f32(*color);

                    for ch in text.chars() {
                        let gid = charmap.map(ch);
                        if let Some(glyph) =
                            self.atlas.get_or_rasterize(&self.queue, font, gid, px_size)
                        {
                            if glyph.width > 0 && glyph.height > 0 {
                                let gx = pen_x.round() + glyph.left as f32;
                                let gy = baseline_y.round() - glyph.top as f32;
                                self.push_instance(
                                    QuadInstance {
                                        rect: [gx, gy, glyph.width as f32, glyph.height as f32],
                                        uv: glyph.uv,
                                        color: col,
                                        params: [0.0, 0.0, 2.0, 0.0],
                                    },
                                    sc,
                                );
                            }
                        }
                        pen_x += gm.advance_width(gid);
                    }
                }
                RenderCommand::PushTransform(_) | RenderCommand::PopTransform => {}
            }
        }
    }

    /// Renders `list` on the GPU and presents the swapchain frame (or completes the offscreen pass).
    pub fn render_and_present(
        &mut self,
        width: u32,
        height: u32,
        dpi_scale: f64,
        clear: Color,
        list: &RenderList,
    ) {
        let w = width.max(1);
        let h = height.max(1);
        self.resize(w, h);
        self.build_instances(w, h, dpi_scale, list);

        let globals = GlobalsUniform {
            viewport: [w as f32, h as f32],
            is_srgb_target: if self.format.is_srgb() { 1.0 } else { 0.0 },
            _pad: 0.0,
        };
        self.queue
            .write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&globals));

        if self.instances.len() > self.instance_cap {
            self.instance_cap = self.instances.len().next_power_of_two();
            self.instance_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sagui_instance_buf"),
                size: (self.instance_cap * std::mem::size_of::<QuadInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !self.instances.is_empty() {
            self.queue
                .write_buffer(&self.instance_buf, 0, bytemuck::cast_slice(&self.instances));
        }

        let clear_color = self.clear_wgpu_color(clear);

        match &mut self.target {
            RenderTarget::Surface { surface, config } => {
                let frame = match surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(frame)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
                    wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                        surface.configure(&self.device, config);
                        return;
                    }
                    _ => return,
                };
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let mut encoder =
                    self.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("sagui_encoder"),
                        });
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("sagui_pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(clear_color),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        occlusion_query_set: None,
                        timestamp_writes: None,
                        multiview_mask: None,
                    });
                    pass.set_pipeline(&self.pipeline);
                    pass.set_bind_group(0, &self.globals_bg, &[]);
                    pass.set_bind_group(1, &self.atlas.bind_group, &[]);
                    pass.set_vertex_buffer(0, self.instance_buf.slice(..));
                    for batch in &self.batches {
                        if let Some([sx, sy, sw, sh]) = batch.scissor {
                            if sw == 0 || sh == 0 {
                                continue;
                            }
                            pass.set_scissor_rect(sx, sy, sw, sh);
                        } else {
                            pass.set_scissor_rect(0, 0, w, h);
                        }
                        pass.draw(0..6, batch.start..batch.end);
                    }
                }
                self.queue.submit(Some(encoder.finish()));
                frame.present();
            }
            RenderTarget::Offscreen {
                texture,
                width: ow,
                height: oh,
            } => {
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                let mut encoder =
                    self.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("sagui_offscreen_encoder"),
                        });
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("sagui_offscreen_pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(clear_color),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        occlusion_query_set: None,
                        timestamp_writes: None,
                        multiview_mask: None,
                    });
                    pass.set_pipeline(&self.pipeline);
                    pass.set_bind_group(0, &self.globals_bg, &[]);
                    pass.set_bind_group(1, &self.atlas.bind_group, &[]);
                    pass.set_vertex_buffer(0, self.instance_buf.slice(..));
                    for batch in &self.batches {
                        if let Some([sx, sy, sw, sh]) = batch.scissor {
                            if sw == 0 || sh == 0 {
                                continue;
                            }
                            pass.set_scissor_rect(sx, sy, sw, sh);
                        } else {
                            pass.set_scissor_rect(0, 0, *ow, *oh);
                        }
                        pass.draw(0..6, batch.start..batch.end);
                    }
                }
                self.queue.submit(Some(encoder.finish()));
                let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sagui_core::color::Brush;
    use sagui_core::geometry::{Point, RoundedRect};

    #[test]
    fn headless_wgpu_pipeline_compiles_and_renders_shapes_and_glyphs() {
        let mut renderer = WgpuRenderer::new_headless(200, 120)
            .expect("wgpu headless adapter/device should initialize");
        let mut list = RenderList::new();
        list.push(RenderCommand::FillRoundedRect {
            rect: RoundedRect::from_rect(Rect::new(10.0, 10.0, 180.0, 60.0), 8.0),
            brush: Brush::Solid(Color::rgb(37, 99, 235)),
        });
        list.push(RenderCommand::StrokeRoundedRect {
            rect: RoundedRect::from_rect(Rect::new(10.0, 10.0, 180.0, 60.0), 8.0),
            brush: Brush::Solid(Color::rgb(255, 255, 255)),
            width: 1.5,
        });
        list.push(RenderCommand::PushClip(Rect::new(12.0, 12.0, 178.0, 58.0)));
        list.push(RenderCommand::DrawText {
            text: "Hello wgpu!".to_string(),
            origin: Point::new(20.0, 26.0),
            font_size: 14.0,
            font: Default::default(),
            color: Color::WHITE,
        });
        list.push(RenderCommand::PopClip);

        renderer.render_and_present(200, 120, 1.0, Color::rgb(245, 245, 245), &list);
        assert!(
            renderer.instances.len() >= 2,
            "expected shape + glyph instances"
        );
        assert!(
            renderer.batches.len() >= 2,
            "expected scissor-clipped batch split"
        );
    }
}
