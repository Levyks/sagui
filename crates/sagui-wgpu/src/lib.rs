//! GPU-accelerated 2D renderer backend for `sagui` via `wgpu` (DX12 / Metal / Vulkan).
//!
//! Renders antialiased SDF rounded rectangles, strokes, and `swash`-rasterized
//! `R8Unorm` glyph atlas quads in a single instanced pipeline with scissor-rect batching.

mod instance;

use bytemuck::{Pod, Zeroable};
use rustc_hash::FxHashMap;
use sagui_core::color::Color;
use sagui_core::geometry::Rect;
use sagui_core::render::{Frame, FrameError, FrameRenderer, ImageData, RenderCommand, RenderList};
use std::sync::{Arc, Weak};
use swash::scale::ScaleContext;
use swash::zeno::{Angle, Transform as GlyphTransform};

pub use wgpu;

const ATLAS_SIZE: u32 = 1024;
/// The page for colour emoji, 4 bytes a texel, made when the first one shows.
const COLOUR_ATLAS_SIZE: u32 = 512;
/// Colour glyphs are kept no larger than this, and stretched past it.
const COLOUR_GLYPH_PX: u16 = 256;
const ATLAS_PADDING: u32 = 1;

pub use sagui_core::render::text_service::{
    FontData, Glyph, SwashTextMeasurer as WgpuTextMeasurer, bundle_font, load_default_system_font,
};
use sagui_core::render::text_service::{
    ITALIC_SKEW_DEGREES, char_advance, color_glyph, glyph_rows, outline_glyph,
};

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
    entries: FxHashMap<(u64, u16, u16), CachedGlyph>,
    scale_cx: ScaleContext,
    /// Holds RGBA colour glyphs, else coverage.
    color: bool,
}

impl GlyphAtlas {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, color: bool) -> Self {
        let (extent, format) = if color {
            (COLOUR_ATLAS_SIZE, wgpu::TextureFormat::Rgba8Unorm)
        } else {
            (ATLAS_SIZE, wgpu::TextureFormat::R8Unorm)
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sagui_glyph_atlas"),
            size: wgpu::Extent3d {
                width: extent,
                height: extent,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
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
            color,
        }
    }

    fn get_or_rasterize(
        &mut self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        queue: &wgpu::Queue,
        drawn: Glyph<'_>,
        px_size: f32,
    ) -> Option<CachedGlyph> {
        let size_key = px_size.round().clamp(1.0, 512.0) as u16;
        let (font, gid) = (drawn.face.as_ref(), drawn.id);
        let key = (font.key.value(), gid, drawn.cache_size(px_size));
        if let Some(&cached) = self.entries.get(&key) {
            return Some(cached);
        }

        // A colour glyph past the largest size is kept at that size.
        let (size_key, stretch) = if self.color {
            let kept = size_key.min(COLOUR_GLYPH_PX);
            (kept, f32::from(size_key) / f32::from(kept))
        } else {
            (size_key, 1.0)
        };
        let mut image = if self.color {
            color_glyph(&mut self.scale_cx, drawn.face, gid, f32::from(size_key))?
        } else {
            let mut scaler = self
                .scale_cx
                .builder(font)
                .normalized_coords(drawn.face.coords())
                .size(size_key as f32)
                .hint(true)
                .build();
            let slant = drawn.slant.then(|| {
                let angle = Angle::from_degrees(ITALIC_SKEW_DEGREES);
                GlyphTransform::skew(angle, Angle::ZERO)
            });
            outline_glyph(&mut scaler, gid, slant, drawn.strength(f32::from(size_key)))?
        };
        if self.color {
            // Premultiplied, as images are, so that filtering does not bleed.
            for pixel in image.data.as_chunks_mut::<4>().0 {
                let alpha = u16::from(pixel[3]);
                for c in &mut pixel[..3] {
                    *c = ((u16::from(*c) * alpha + 127) / 255) as u8;
                }
            }
        }
        let extent = if self.color {
            COLOUR_ATLAS_SIZE
        } else {
            ATLAS_SIZE
        };
        let stretched = |length: f32| (length * stretch).round();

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

        if gw > extent - 2 * ATLAS_PADDING || gh > extent - 2 * ATLAS_PADDING {
            return None;
        }
        if self.cursor_x + gw + ATLAS_PADDING > extent {
            self.cursor_x = ATLAS_PADDING;
            self.cursor_y += self.row_height + ATLAS_PADDING;
            self.row_height = 0;
        }
        if self.cursor_y + gh + ATLAS_PADDING > extent {
            // Earlier batches keep their original page alive through their
            // bind group. Never reuse the texels of a still-pending draw.
            *self = Self::new(device, layout, self.color);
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
                bytes_per_row: Some(if self.color { 4 * gw } else { gw }),
                rows_per_image: Some(gh),
            },
            wgpu::Extent3d {
                width: gw,
                height: gh,
                depth_or_array_layers: 1,
            },
        );

        let inv = 1.0 / extent as f32;
        let cached = CachedGlyph {
            uv: [
                ax as f32 * inv,
                ay as f32 * inv,
                (ax + gw) as f32 * inv,
                (ay + gh) as f32 * inv,
            ],
            left: stretched(image.placement.left as f32) as i32,
            top: stretched(image.placement.top as f32) as i32,
            width: stretched(gw as f32) as u32,
            height: stretched(gh as f32) as u32,
        };
        self.entries.insert(key, cached);
        Some(cached)
    }
}

struct ImageBinding {
    source: Weak<[u8]>,
    group: wgpu::BindGroup,
}

struct DrawBatch {
    group: wgpu::BindGroup,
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
    colour_atlas: Option<GlyphAtlas>,
    texture_layout: wgpu::BindGroupLayout,
    images: FxHashMap<(usize, u32, u32), ImageBinding>,
    text: WgpuTextMeasurer,
    instances: Vec<QuadInstance>,
    batches: Vec<DrawBatch>,
    clip_stack: Vec<Rect>,
}

/// A window which surfaces of several instances can be made for, one after the
/// other.
enum SharedTarget {
    Window(Arc<dyn wgpu::DisplayAndWindowHandle>),
    /// Anything else, which only the first instance can be asked about.
    Once(std::cell::RefCell<Option<wgpu::SurfaceTarget<'static>>>),
}

impl SharedTarget {
    fn new(target: wgpu::SurfaceTarget<'static>) -> Self {
        match target {
            wgpu::SurfaceTarget::DisplayAndWindow(window) => Self::Window(window.into()),
            other => Self::Once(Some(other).into()),
        }
    }

    fn get(&self) -> Result<wgpu::SurfaceTarget<'static>, String> {
        match self {
            Self::Window(window) => Ok(window.clone().into()),
            Self::Once(target) => target
                .borrow_mut()
                .take()
                .ok_or_else(|| "no surface for this target".to_owned()),
        }
    }
}

fn device(adapter: &wgpu::Adapter, label: &str) -> Result<(wgpu::Device, wgpu::Queue), String> {
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some(label),
        required_features: wgpu::Features::empty(),
        required_limits:
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        trace: wgpu::Trace::Off,
    }))
    .map_err(|e| format!("wgpu request_device failed: {e}"))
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
        let target = SharedTarget::new(window.into());
        let (surface, adapter, device, queue) = instance::connect(|instance| {
            let surface = instance
                .create_surface(target.get()?)
                .map_err(|e| format!("wgpu create_surface failed: {e}"))?;
            let adapter =
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                }))
                .map_err(|e| format!("no compatible wgpu adapter found: {e}"))?;
            let (device, queue) = device(&adapter, "sagui_wgpu_device")?;
            Ok((surface, adapter, device, queue))
        })?;

        let caps = surface.get_capabilities(&adapter);
        // Prefer a non-sRGB BGRA/RGBA format if available, otherwise fall back to caps.formats[0].
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or("wgpu surface has no supported format")?;

        Self::validate_extent(&device, width, height).map_err(|e| e.to_string())?;
        let present_mode = wgpu::PresentMode::Fifo;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode,
            alpha_mode: *caps
                .alpha_modes
                .first()
                .ok_or("wgpu surface has no alpha mode")?,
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
            renderer.text = WgpuTextMeasurer::new(Some(custom));
        }
        Ok(renderer)
    }

    /// Creates an offscreen headless `wgpu` renderer (useful for GPU tests without a window).
    pub fn new_headless(width: u32, height: u32) -> Result<Self, String> {
        let (device, queue) = instance::connect(|instance| {
            let request = |force_fallback_adapter| {
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter,
                }))
            };
            let adapter = request(false)
                .or_else(|_| request(true))
                .map_err(|e| format!("no wgpu adapter found: {e}"))?;
            device(&adapter, "sagui_wgpu_headless")
        })?;

        let format = wgpu::TextureFormat::Rgba8Unorm;
        let w = width.max(1);
        let h = height.max(1);
        Self::validate_extent(&device, w, h).map_err(|e| e.to_string())?;
        let texture = Self::offscreen(&device, w, h, format);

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

        let atlas = GlyphAtlas::new(&device, &atlas_layout, false);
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
            colour_atlas: None,
            texture_layout: atlas_layout,
            images: FxHashMap::default(),
            text: WgpuTextMeasurer::new(font),
            instances: Vec::with_capacity(256),
            batches: Vec::with_capacity(16),
            clip_stack: Vec::new(),
        }
    }

    /// The language of the text, which picks the Han forms of characters the
    /// font lacks. The measurers from [`text_measurer`](Self::text_measurer)
    /// share it.
    pub fn set_language_tag(&mut self, language_tag: Option<&str>) {
        sagui_core::render::TextMeasurer::set_language_tag(&mut self.text, language_tag);
    }

    pub fn text_measurer(&self) -> WgpuTextMeasurer {
        self.text.clone()
    }

    fn validate_extent(device: &wgpu::Device, w: u32, h: u32) -> Result<(), FrameError> {
        if w.max(h) > device.limits().max_texture_dimension_2d {
            return Err(FrameError::Unsupported(
                "extent exceeds adapter texture limit",
            ));
        }
        Ok(())
    }

    fn offscreen(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sagui_offscreen_target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), FrameError> {
        let (w, h) = (width.max(1), height.max(1));
        Self::validate_extent(&self.device, w, h)?;
        match &mut self.target {
            RenderTarget::Surface { surface, config }
                if (config.width, config.height) != (w, h) =>
            {
                config.width = w;
                config.height = h;
                surface.configure(&self.device, config);
            }
            RenderTarget::Offscreen {
                texture,
                width,
                height,
            } if (*width, *height) != (w, h) => {
                *texture = Self::offscreen(&self.device, w, h, self.format);
                *width = w;
                *height = h;
            }
            _ => {}
        }
        Ok(())
    }

    fn image_group(&mut self, image: &ImageData) -> Result<wgpu::BindGroup, FrameError> {
        Self::validate_extent(&self.device, image.width, image.height)?;
        let key = (image.rgba.as_ptr() as usize, image.width, image.height);
        if let Some(cached) = self.images.get(&key) {
            return Ok(cached.group.clone());
        }
        let size = wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sagui_image"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        // Interpolate premultiplied texels to prevent hidden RGB bleeding
        // through scaled transparent edges. The shader restores straight alpha.
        let mut pixels = image
            .pixels()
            .ok_or(FrameError::Invalid("RGBA length"))?
            .to_vec();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            let alpha = pixel[3] as u16;
            for c in &mut pixel[..3] {
                *c = (((*c as u16) * alpha + 127) / 255) as u8;
            }
        }
        self.queue.write_texture(
            texture.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * image.width),
                rows_per_image: Some(image.height),
            },
            size,
        );
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let view = texture.create_view(&Default::default());
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sagui_image_binding"),
            layout: &self.texture_layout,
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
        if self.images.len() >= 128 {
            self.images.clear();
        }
        self.images.insert(
            key,
            ImageBinding {
                source: Arc::downgrade(&image.rgba),
                group: group.clone(),
            },
        );
        Ok(group)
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
        self.push_textured(inst, scissor, self.atlas.bind_group.clone());
    }

    fn push_textured(
        &mut self,
        inst: QuadInstance,
        scissor: Option<[u32; 4]>,
        group: wgpu::BindGroup,
    ) {
        let idx = self.instances.len() as u32;
        self.instances.push(inst);
        if let Some(last) = self.batches.last_mut()
            && last.scissor == scissor
            && last.group == group
        {
            last.end = idx + 1;
            return;
        }
        self.batches.push(DrawBatch {
            group,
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
            r: srgb_to_lin(c.r) * f64::from(c.a) / 255.,
            g: srgb_to_lin(c.g) * f64::from(c.a) / 255.,
            b: srgb_to_lin(c.b) * f64::from(c.a) / 255.,
            a: c.a as f64 / 255.0,
        }
    }

    fn build_instances(
        &mut self,
        width: u32,
        height: u32,
        dpi_scale: f64,
        list: &RenderList,
    ) -> Result<(), FrameError> {
        self.images
            .retain(|_, image| image.source.strong_count() != 0);
        self.instances.clear();
        self.batches.clear();
        self.clip_stack.clear();

        let s = dpi_scale as f32;
        for cmd in list.commands() {
            let lowered = cmd.raster_fallback(width, height, dpi_scale);
            let cmd = lowered.as_ref().unwrap_or(cmd);
            // handles every RenderCommand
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
                    // The SDF stroke sits inside the quad. Extend the outer
                    // radius by half a stroke to center it on the requested circle.
                    let r = *radius as f32 * s + (*sw as f32 * s).max(1.0) * 0.5;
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
                RenderCommand::FillPath { .. } | RenderCommand::StrokePath { .. } => {
                    unreachable!("vector fallback must lower path commands")
                }
                RenderCommand::DrawImage { rect, image } => {
                    if image.width == 0
                        || image.height == 0
                        || rect.width() <= 0.
                        || rect.height() <= 0.
                    {
                        continue;
                    }
                    let sc = self.current_scissor(s, width, height);
                    let group = self.image_group(image)?;
                    self.push_textured(
                        QuadInstance {
                            rect: [
                                rect.x0 as f32 * s,
                                rect.y0 as f32 * s,
                                rect.width() as f32 * s,
                                rect.height() as f32 * s,
                            ],
                            uv: [0., 0., 1., 1.],
                            color: [1.; 4],
                            params: [0., 0., 4., 0.],
                        },
                        sc,
                        group,
                    );
                }
                RenderCommand::DrawText {
                    text,
                    origin,
                    font_size,
                    font: spec,
                    color,
                } => {
                    if text.is_empty() || color.a == 0 {
                        continue;
                    }
                    let Some(font_data) = self.text.resolve(spec).cloned() else {
                        let clip = self.current_scissor(s, width, height);
                        let adv = char_advance(*font_size) * dpi_scale;
                        let cell = ((adv / 6.).floor() as f32).max(1.);
                        let y = (origin.y * dpi_scale + (font_size * dpi_scale).max(7.) * 0.14)
                            .round() as f32;
                        for (i, ch) in text.chars().enumerate() {
                            let x = (origin.x * dpi_scale + i as f64 * adv).round() as f32;
                            if x > width as f32 {
                                break;
                            }
                            for (row, mask) in glyph_rows(ch).into_iter().enumerate() {
                                // One pixel to the right for every five up.
                                let lean = if spec.italic {
                                    ((6 - row) as f32 * cell / 5.).floor()
                                } else {
                                    0.
                                };
                                for col in 0..5 {
                                    if mask & (1 << (4 - col)) != 0 {
                                        self.push_instance(
                                            QuadInstance {
                                                rect: [
                                                    x + lean + col as f32 * cell,
                                                    y + row as f32 * cell,
                                                    cell,
                                                    cell,
                                                ],
                                                uv: [0.; 4],
                                                color: Self::color_f32(*color),
                                                params: [0.; 4],
                                            },
                                            clip,
                                        );
                                    }
                                }
                            }
                        }
                        continue;
                    };
                    let font = font_data.as_ref();
                    let px_size = (*font_size as f32 * s).max(1.0);
                    let metrics = font.metrics(font_data.coords()).scale(px_size);
                    // The line gap goes over the line, as `TextMeasurer::baseline` says.
                    let baseline_y = origin.y as f32 * s + metrics.ascent + metrics.leading;
                    let mut pen_x = origin.x * dpi_scale;
                    let sc = self.current_scissor(s, width, height);
                    let col = Self::color_f32(*color);

                    // A copy of the service, as each quad borrows the renderer.
                    let service = self.text.clone();
                    for drawn in service.glyphs(spec, &font_data, text, *font_size) {
                        let atlas = if drawn.color {
                            self.colour_atlas.get_or_insert_with(|| {
                                GlyphAtlas::new(&self.device, &self.texture_layout, true)
                            })
                        } else {
                            &mut self.atlas
                        };
                        if let Some(glyph) = atlas.get_or_rasterize(
                            &self.device,
                            &self.texture_layout,
                            &self.queue,
                            drawn,
                            px_size,
                        ) && glyph.width > 0
                            && glyph.height > 0
                        {
                            let group = atlas.bind_group.clone();
                            let pen = pen_x + drawn.offset * dpi_scale;
                            let gx = pen.round() as f32 + glyph.left as f32;
                            let gy = baseline_y.round() - glyph.top as f32;
                            // A colour glyph is drawn as an image is, faded by
                            // the alpha of the text.
                            let (color, kind) = if drawn.color {
                                ([1., 1., 1., col[3]], 4.0)
                            } else {
                                (col, 2.0)
                            };
                            self.push_textured(
                                QuadInstance {
                                    rect: [gx, gy, glyph.width as f32, glyph.height as f32],
                                    uv: glyph.uv,
                                    color,
                                    params: [0.0, 0.0, kind, 0.0],
                                },
                                sc,
                                group,
                            );
                        }
                        pen_x += drawn.advance * dpi_scale;
                    }
                }
                _ => debug_assert!(false, "a new RenderCommand is not handled here"),
            }
        }
        Ok(())
    }

    /// Renders `list` on the GPU and presents the swapchain frame (or completes the offscreen pass).
    pub fn render_and_present(
        &mut self,
        width: u32,
        height: u32,
        dpi_scale: f64,
        clear: Color,
        list: &RenderList,
    ) -> Result<(), FrameError> {
        Frame {
            width,
            height,
            scale: dpi_scale,
            clear,
            damage: None,
            list,
        }
        .validate()?;
        let (w, h) = (width, height);
        self.resize(w, h)?;
        self.build_instances(w, h, dpi_scale, list)?;

        let globals = GlobalsUniform {
            viewport: [w as f32, h as f32],
            is_srgb_target: if self.format.is_srgb() { 1.0 } else { 0.0 },
            _pad: 0.0,
        };
        self.queue
            .write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&globals));

        if self.instances.len() > self.instance_cap {
            let capacity = self.instances.len().next_power_of_two();
            if capacity as u64
                > self.device.limits().max_buffer_size / std::mem::size_of::<QuadInstance>() as u64
            {
                return Err(FrameError::Unsupported(
                    "instance count exceeds adapter limit",
                ));
            }
            self.instance_cap = capacity;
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

        let mut suboptimal = false;
        let frame = match &mut self.target {
            RenderTarget::Surface { surface, config } => match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame) => Some(frame),
                wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                    suboptimal = true;
                    Some(frame)
                }
                wgpu::CurrentSurfaceTexture::Outdated => {
                    surface.configure(&self.device, config);
                    return Err(FrameError::Retry("wgpu surface reconfigured"));
                }
                wgpu::CurrentSurfaceTexture::Lost => return Err(FrameError::TargetLost),
                wgpu::CurrentSurfaceTexture::Timeout => {
                    return Err(FrameError::Retry("wgpu texture timeout"));
                }
                wgpu::CurrentSurfaceTexture::Occluded => return Err(FrameError::Occluded),
                wgpu::CurrentSurfaceTexture::Validation => {
                    return Err(FrameError::Failed("wgpu texture validation"));
                }
            },
            RenderTarget::Offscreen { .. } => None,
        };
        let texture = match (&frame, &self.target) {
            (Some(frame), _) => &frame.texture,
            (_, RenderTarget::Offscreen { texture, .. }) => texture,
            _ => unreachable!(),
        };
        let view = texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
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
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.set_vertex_buffer(0, self.instance_buf.slice(..));
            for batch in &self.batches {
                let [x, y, sw, sh] = batch.scissor.unwrap_or([0, 0, w, h]);
                if sw == 0 || sh == 0 {
                    continue;
                }
                pass.set_bind_group(1, &batch.group, &[]);
                pass.set_scissor_rect(x, y, sw, sh);
                pass.draw(0..6, batch.start..batch.end);
            }
        }
        self.queue.submit(Some(encoder.finish()));
        if let Some(frame) = frame {
            frame.present();
            if suboptimal && let RenderTarget::Surface { surface, config } = &self.target {
                surface.configure(&self.device, config);
            }
        }
        Ok(())
    }

    /// Read the offscreen target into tightly packed premultiplied RGBA8 pixels.
    /// This is a synchronization point and is never used by normal window rendering.
    pub fn readback(&self) -> Result<Vec<u8>, FrameError> {
        let RenderTarget::Offscreen {
            texture,
            width,
            height,
        } = &self.target
        else {
            return Err(FrameError::Unsupported(
                "readback requires an offscreen target",
            ));
        };
        let row = width * 4;
        let stride = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let size = u64::from(stride) * u64::from(*height);
        if size > self.device.limits().max_buffer_size {
            return Err(FrameError::Unsupported("readback too large"));
        }
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sagui_snapshot"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(*height),
                },
            },
            texture.size(),
        );
        self.queue.submit(Some(encoder.finish()));
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|_| FrameError::Failed("device poll"))?;
        rx.recv()
            .map_err(|_| FrameError::Failed("readback disconnected"))?
            .map_err(|_| FrameError::Failed("buffer map"))?;
        let data = buffer.get_mapped_range(..);
        let mut rgba = Vec::with_capacity((row as usize) * (*height as usize));
        for line in data.chunks_exact(stride as usize) {
            rgba.extend_from_slice(&line[..row as usize]);
        }
        drop(data);
        buffer.unmap();
        Ok(rgba)
    }
}

impl FrameRenderer for WgpuRenderer {
    fn render(&mut self, frame: Frame<'_>) -> Result<(), FrameError> {
        self.render_and_present(
            frame.width,
            frame.height,
            frame.scale,
            frame.clear,
            frame.list,
        )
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

        renderer
            .render_and_present(200, 120, 1.0, Color::rgb(245, 245, 245), &list)
            .unwrap();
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

#[cfg(test)]
mod conformance {
    use super::*;
    use sagui_core::render::ImageData;
    #[test]
    fn images_do_not_disappear_above_icon_size() {
        let mut gpu = WgpuRenderer::new_headless(8, 8).unwrap();
        for (w, h) in [(32, 32), (33, 32), (32, 33), (640, 480)] {
            let mut scene = RenderList::new();
            scene.push(RenderCommand::DrawImage {
                rect: Rect::new(0., 0., 8., 8.),
                image: ImageData::from_rgba(w, h, [255, 0, 0, 255].repeat((w * h) as usize)),
            });
            gpu.render_and_present(8, 8, 1., Color::BLACK, &scene)
                .unwrap();
            assert_eq!(gpu.readback().unwrap(), [255, 0, 0, 255].repeat(64));
            assert_eq!(
                gpu.instances.len(),
                1,
                "expected one textured quad for {w}x{h} image"
            );
        }
    }
    #[test]
    fn mid_frame_atlas_rollover_keeps_previous_glyph_and_preserves_image_order() {
        let mut gpu = WgpuRenderer::new_headless(127, 65).unwrap();
        let mut scene = RenderList::new();
        scene.push(RenderCommand::DrawText {
            text: "A".into(),
            origin: sagui_core::geometry::Point::new(0., 0.),
            font_size: 40.,
            font: Default::default(),
            color: Color::WHITE,
        });
        gpu.render_and_present(127, 65, 1., Color::BLACK, &scene)
            .unwrap();
        let reference = gpu.readback().unwrap();
        assert!(reference.as_chunks::<4>().0.iter().any(|p| p[0] > 100));
        // A remains cached. Force the next new glyph to roll over.
        gpu.atlas.cursor_y = ATLAS_SIZE;
        scene.push(RenderCommand::DrawImage {
            rect: Rect::new(50., 0., 127., 65.),
            image: ImageData::from_rgba(64, 65, [230, 0, 0, 255].repeat(64 * 65)),
        });
        scene.push(RenderCommand::DrawText {
            text: "B".into(),
            origin: sagui_core::geometry::Point::new(60., 0.),
            font_size: 40.,
            font: Default::default(),
            color: Color::WHITE,
        });
        gpu.render_and_present(127, 65, 1., Color::BLACK, &scene)
            .unwrap();
        let actual = gpu.readback().unwrap();
        assert_eq!(gpu.batches.len(), 3);
        assert_ne!(gpu.batches[0].group, gpu.batches[2].group);
        for y in 0..65 {
            let x = y * 127 * 4;
            assert_eq!(&reference[x..x + 50 * 4], &actual[x..x + 50 * 4]);
        }
        assert!(
            actual
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .any(|(i, p)| i % 127 > 50 && p[1] > 100)
        );
        assert_eq!(&actual[(127 * 65 - 1) * 4..], &[230, 0, 0, 255]);
    }
    /// The atlas must tell a slanted glyph from an upright one of the same
    /// face and size, whichever is drawn first.
    #[test]
    fn italic_and_normal_glyphs_stay_apart_in_the_atlas() {
        let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\arial.ttf") else {
            return;
        };
        let face = FontData::from_bytes(bytes).unwrap();
        let spec = sagui_core::style::FontSpec::default();
        let draw = |gpu: &mut WgpuRenderer, italic: bool| {
            gpu.text = WgpuTextMeasurer::new(Some(face.clone()));
            let mut scene = RenderList::new();
            scene.push(RenderCommand::DrawText {
                text: "Hill".into(),
                origin: sagui_core::geometry::Point::new(4., 0.),
                font_size: 32.,
                font: if italic {
                    spec.clone().italic()
                } else {
                    spec.clone()
                },
                color: Color::WHITE,
            });
            gpu.render_and_present(96, 48, 1., Color::BLACK, &scene)
                .unwrap();
            gpu.readback().unwrap()
        };
        let new = || WgpuRenderer::new_headless(96, 48).unwrap();
        // A software GPU rounds a glyph differently at another place in the atlas.
        let same = |a: &[u8], b: &[u8]| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 2);
        let (normal, italic) = (draw(&mut new(), false), draw(&mut new(), true));
        assert!(!same(&normal, &italic));
        let mut gpu = new();
        assert!(same(&draw(&mut gpu, false), &normal) && same(&draw(&mut gpu, true), &italic));
        let mut gpu = new();
        assert!(same(&draw(&mut gpu, true), &italic) && same(&draw(&mut gpu, false), &normal));
    }
    #[test]
    fn a_borrowed_character_is_drawn_and_thickened_for_bold() {
        if !std::path::Path::new(r"C:\Windows\Fonts\msyh.ttc").exists() {
            eprintln!("skipped: no Chinese font on this machine");
            return;
        }
        let mut gpu = WgpuRenderer::new_headless(96, 48).unwrap();
        let mut draw = |text: &str, font: sagui_core::style::FontSpec| {
            let mut scene = RenderList::new();
            scene.push(RenderCommand::DrawText {
                text: text.into(),
                origin: sagui_core::geometry::Point::new(4., 0.),
                font_size: 32.,
                font,
                color: Color::WHITE,
            });
            gpu.render_and_present(96, 48, 1., Color::BLACK, &scene)
                .unwrap();
            gpu.readback().unwrap()
        };
        let regular = sagui_core::style::FontSpec::default();
        let ink = |pixels: &[u8]| pixels.chunks(4).map(|p| u64::from(p[0])).sum::<u64>();
        let plain = draw("设", regular.clone());
        assert!(plain != draw("置", regular.clone()), "two boxes");
        let mut heavy = regular.clone();
        heavy.weight = sagui_core::style::FontWeight::Bold;
        let bold = draw("设", heavy);
        assert!(ink(&bold) > ink(&plain) * 21 / 20);
        // The atlas keeps both.
        assert!(plain == draw("设", regular));
    }
    #[test]
    fn offscreen_target_follows_frame_size() {
        let mut gpu = WgpuRenderer::new_headless(8, 8).unwrap();
        gpu.render_and_present(19, 23, 1., Color::BLACK, &RenderList::new())
            .unwrap();
        let RenderTarget::Offscreen { texture, .. } = &gpu.target else {
            unreachable!()
        };
        assert_eq!((texture.width(), texture.height()), (19, 23));
    }
}

/// Making an instance loads the drivers of every API it is asked about, and
/// AMD's OpenGL driver hangs or faults when a later thread ends.
#[cfg(all(test, windows))]
#[test]
fn a_direct3d_12_machine_loads_no_opengl_driver() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(name: *const u8) -> *const std::ffi::c_void;
    }
    let _renderer = WgpuRenderer::new_headless(8, 8).unwrap();
    // The system's opengl32.dll is linked in. These are what it loads to serve.
    for driver in [c"atio6axx.dll", c"atioglxx.dll", c"nvoglv64.dll"] {
        // SAFETY: the name is a terminated string and the handle is only compared.
        let loaded = unsafe { GetModuleHandleA(driver.as_ptr().cast()) };
        assert!(loaded.is_null(), "{driver:?} was loaded");
    }
}

#[cfg(test)]
mod colour_emoji {
    use super::*;
    use sagui_core::geometry::Point;

    // Only the flavour with outlines is used here.
    #[allow(dead_code)]
    mod test_font {
        include!("../../sagui-core/src/render/text_service/test_font.rs");
    }

    fn scene(text: &str, size: f64, color: Color) -> RenderList {
        let mut scene = RenderList::new();
        scene.push(RenderCommand::DrawText {
            text: text.into(),
            origin: Point::new(2., 2.),
            font_size: size,
            font: Default::default(),
            color,
        });
        scene
    }

    fn font() -> Option<FontData> {
        FontData::from_bytes(test_font::colr_font())
    }

    /// The pixels of one colour, give or take the rounding of blending.
    fn count(pixels: &[u8], rgb: [u8; 3]) -> usize {
        let near = |p: &&[u8]| p.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 2);
        let (pixels, _) = pixels.as_chunks::<4>();
        pixels.iter().map(|p| &p[..3]).filter(near).count()
    }

    fn draw(gpu: &mut WgpuRenderer, text: &str, size: f64, color: Color) -> Vec<u8> {
        gpu.render_and_present(128, 48, 1., Color::WHITE, &scene(text, size, color))
            .unwrap();
        gpu.readback().unwrap()
    }

    #[test]
    fn an_emoji_is_drawn_in_colour_beside_text() {
        let Ok(mut gpu) = WgpuRenderer::new_headless(128, 48) else {
            eprintln!("skipped: no GPU adapter");
            return;
        };
        gpu.text = WgpuTextMeasurer::new(font());
        let pixels = draw(&mut gpu, "👍🏽❤", 20., Color::BLACK);
        assert!(count(&pixels, [255, 0, 0]) > 300);
        assert_eq!(count(&pixels, [0, 0, 255]), 0);
        // The heart in text presentation takes the text colour, so one emoji
        // is red.
        assert!(count(&pixels, [255, 0, 0]) < 700);
        let faded = draw(&mut gpu, "👍🏽", 20., Color::rgba(0, 0, 0, 51));
        assert!(count(&faded, [255, 204, 204]) > 300);
        assert_eq!(count(&faded, [255, 0, 0]), 0);
        // Past the size of the glyphs in the atlas they are stretched.
        let large = draw(&mut gpu, "😀", 400., Color::BLACK);
        assert!(count(&large, [255, 200, 0]) > 1000);
    }
}
