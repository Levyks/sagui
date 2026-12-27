//! Multi-backend window renderer abstraction (`Software`, `Gdi`, `Direct2D`, `Wgpu`).

use crate::sys::window::Window;
use sagui_core::color::Color;
use sagui_core::render::{Damage, RenderList, TextMeasurer};
use std::sync::Arc;
#[cfg(has_sw)]
use web_time::Instant;

#[cfg(has_renderer)]
use sagui_core::render::FrameRenderer;
use sagui_core::render::{Frame, FrameError};

/// Selects which rendering backend `WinitPlatformHost` uses for windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderBackend {
    /// The browser's Canvas 2D context (`sagui-canvas`), with its fonts and text shaping.
    #[cfg(has_canvas)]
    Canvas,
    /// CPU software renderer (`tiny-skia` + `swash` + `softbuffer`).
    #[cfg(has_sw)]
    Software,
    /// Native Win32 GDI/GDI+ renderer (`tiny-gdi` + ClearType).
    #[cfg(has_gdi)]
    Gdi,
    /// Native Win32 Direct2D + DirectWrite GPU renderer (`sagui-d2d`).
    #[cfg(has_d2d)]
    Direct2D,
    /// GPU-accelerated renderer (`wgpu` — DX12 / Metal / Vulkan).
    #[cfg(has_wgpu)]
    Wgpu,
}

impl RenderBackend {
    /// Returns the default compiled backend.
    ///
    /// Native backends are preferred over the software fallback:
    /// `Direct2D` > `Gdi` > `Wgpu` > `Software`. Software rendering is the
    /// last resort — it is what makes the build portable, not what should
    /// render when the OS offers something hardware-accelerated.
    #[allow(unreachable_code)]
    pub fn default_backend() -> Option<Self> {
        #[cfg(has_canvas)]
        {
            return Some(Self::Canvas);
        }
        #[cfg(has_d2d)]
        {
            return Some(Self::Direct2D);
        }
        #[cfg(has_gdi)]
        {
            return Some(Self::Gdi);
        }
        #[cfg(has_wgpu)]
        {
            return Some(Self::Wgpu);
        }
        #[cfg(has_sw)]
        {
            return Some(Self::Software);
        }
        None
    }

    /// All compiled backends in fallback-priority order
    /// (`Direct2D` > `Gdi` > `Wgpu` > `Software`).
    ///
    /// Used when the app does not pick a backend explicitly: window creation
    /// tries each in turn and sticks with the first that initializes.
    pub fn fallback_chain() -> Vec<Self> {
        [
            #[cfg(has_canvas)]
            Self::Canvas,
            #[cfg(has_d2d)]
            Self::Direct2D,
            #[cfg(has_gdi)]
            Self::Gdi,
            #[cfg(has_wgpu)]
            Self::Wgpu,
            #[cfg(has_sw)]
            Self::Software,
        ]
        .to_vec()
    }

    pub fn name(self) -> &'static str {
        match self {
            #[cfg(has_canvas)]
            Self::Canvas => "canvas",
            #[cfg(has_sw)]
            Self::Software => "sw",
            #[cfg(has_gdi)]
            Self::Gdi => "gdi",
            #[cfg(has_d2d)]
            Self::Direct2D => "d2d",
            #[cfg(has_wgpu)]
            Self::Wgpu => "wgpu",
        }
    }

    /// Creates a `TextMeasurer` matching this backend's font engine.
    pub fn create_text_measurer(
        self,
        font_family: Option<&str>,
        font_bytes: Option<Arc<[u8]>>,
    ) -> Box<dyn TextMeasurer> {
        let _ = (font_family, &font_bytes);
        match self {
            #[cfg(has_canvas)]
            Self::Canvas => Box::new(crate::renderers::canvas::CanvasTextMeasurer::new(
                font_family,
                font_bytes.as_deref(),
            )),
            #[cfg(has_sw)]
            Self::Software => {
                let font = font_bytes
                    .and_then(crate::renderers::sw::FontData::from_arc)
                    .or_else(crate::renderers::sw::load_default_system_font);
                Box::new(crate::renderers::sw::SwashTextMeasurer::new(font))
            }
            #[cfg(has_gdi)]
            Self::Gdi => Box::new(crate::renderers::gdi::GdiTextMeasurer::with_family(
                font_family,
            )),
            #[cfg(has_d2d)]
            Self::Direct2D => Box::new(crate::renderers::d2d::D2dTextMeasurer::with_family(
                font_family,
            )),
            #[cfg(has_wgpu)]
            Self::Wgpu => {
                let font = font_bytes
                    .and_then(sagui_wgpu::FontData::from_arc)
                    .or_else(sagui_wgpu::load_default_system_font);
                Box::new(sagui_wgpu::WgpuTextMeasurer::new(font))
            }
        }
    }
}

// A window has one, so the size of the empty variant does not matter.
#[allow(clippy::large_enum_variant)]
pub(crate) enum WindowRenderer {
    /// No renderer could be made. Every frame fails, which makes the host try
    /// again.
    Lost,
    #[cfg(has_canvas)]
    Canvas {
        renderer: crate::renderers::canvas::CanvasRenderer,
    },
    #[cfg(has_sw)]
    Software {
        renderer: Box<crate::renderers::sw::SoftwareRenderer>,
        #[cfg(not(target_arch = "wasm32"))]
        surface: crate::renderers::sw::softbuffer::Surface<Arc<Window>, Arc<Window>>,
        #[cfg(target_arch = "wasm32")]
        surface: crate::canvas::CanvasSurface,
        last_size: (u32, u32),
        last_scale: f64,
    },
    #[cfg(has_gdi)]
    Gdi {
        renderer: crate::renderers::gdi::GdiRenderer,
        hwnd: isize,
    },
    #[cfg(has_d2d)]
    Direct2D {
        renderer: crate::renderers::d2d::D2dRenderer,
    },
    #[cfg(has_wgpu)]
    Wgpu {
        renderer: Option<Box<sagui_wgpu::WgpuRenderer>>,
        window: Arc<Window>,
        font_bytes: Option<Arc<[u8]>>,
    },
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct RenderFrameTimings {
    pub rasterize_us: f64,
    pub present_us: f64,
}

impl WindowRenderer {
    /// Tries each backend in `chain` until one creates successfully, returning
    /// the winning backend alongside the renderer. Individual backend creation
    /// is failure-soft by design (driver absence, unsupported OS surface,
    /// remote-session edge cases), so iteration order is the degradation path.
    pub(crate) fn create_with_fallback(
        chain: &[RenderBackend],
        window: Arc<Window>,
        width: u32,
        height: u32,
        font_family: Option<String>,
        font_bytes: Option<Arc<[u8]>>,
        language_tag: Option<&str>,
    ) -> Option<(RenderBackend, Self)> {
        for &backend in chain {
            if let Some(renderer) = Self::create(
                backend,
                window.clone(),
                width,
                height,
                font_family.clone(),
                font_bytes.clone(),
                language_tag,
            ) {
                return Some((backend, renderer));
            }
        }
        None
    }

    pub(crate) fn create(
        backend: RenderBackend,
        window: Arc<Window>,
        width: u32,
        height: u32,
        font_family: Option<String>,
        font_bytes: Option<Arc<[u8]>>,
        language_tag: Option<&str>,
    ) -> Option<Self> {
        let _ = (
            &window,
            width,
            height,
            &font_family,
            &font_bytes,
            language_tag,
        );
        #[cfg(all(test, has_gdi, has_sw))]
        if fault::creation_fails(backend) {
            return None;
        }
        match backend {
            #[cfg(has_canvas)]
            RenderBackend::Canvas => {
                use crate::sys::platform::web::WindowExtWebSys;
                let canvas = window.canvas()?;
                let renderer = crate::renderers::canvas::CanvasRenderer::new(canvas, move || {
                    window.request_redraw()
                })?;
                Some(Self::Canvas { renderer })
            }
            #[cfg(has_sw)]
            RenderBackend::Software => {
                #[cfg(not(target_arch = "wasm32"))]
                let surface = {
                    let context = crate::renderers::sw::softbuffer::Context::new(window.clone())
                        .inspect_err(|e| eprintln!("sagui sw context: {e}"))
                        .ok()?;
                    crate::renderers::sw::softbuffer::Surface::new(&context, window)
                        .inspect_err(|e| eprintln!("sagui sw surface: {e}"))
                        .ok()?
                };
                #[cfg(target_arch = "wasm32")]
                let surface = crate::canvas::CanvasSurface::new(&window)?;
                Some(Self::Software {
                    renderer: Box::new(crate::renderers::sw::SoftwareRenderer::with_font_bytes(
                        font_bytes,
                    )),
                    surface,
                    last_size: (0, 0),
                    last_scale: 0.,
                })
            }
            #[cfg(has_gdi)]
            RenderBackend::Gdi => {
                use crate::sys::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                let hwnd = match window.window_handle().ok()?.as_raw() {
                    RawWindowHandle::Win32(h) => h.hwnd.get(),
                    _ => return None,
                };
                Some(Self::Gdi {
                    renderer: crate::renderers::gdi::GdiRenderer::with_default_family(font_family),
                    hwnd,
                })
            }
            #[cfg(has_d2d)]
            RenderBackend::Direct2D => {
                use crate::sys::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                let hwnd = match window.window_handle().ok()?.as_raw() {
                    RawWindowHandle::Win32(h) => h.hwnd.get(),
                    _ => return None,
                };
                let renderer = crate::renderers::d2d::D2dRenderer::with_default_family_and_locale(
                    hwnd,
                    width.max(1),
                    height.max(1),
                    font_family,
                    language_tag.unwrap_or("en-US"),
                )
                .inspect_err(|e| eprintln!("sagui d2d: {e}"))
                .ok()?;
                Some(Self::Direct2D { renderer })
            }
            #[cfg(has_wgpu)]
            RenderBackend::Wgpu => {
                let renderer = sagui_wgpu::WgpuRenderer::new_with_font(
                    window.clone(),
                    width.max(1),
                    height.max(1),
                    font_bytes.clone(),
                )
                .inspect_err(|e| eprintln!("sagui wgpu: {e}"))
                .ok()?;
                Some(Self::Wgpu {
                    renderer: Some(Box::new(renderer)),
                    window,
                    font_bytes,
                })
            }
        }
    }

    /// Whether fonts or the target changed by themselves, so that the next frame
    /// must be laid out and painted from scratch.
    pub(crate) fn take_stale(&mut self) -> bool {
        match self {
            #[cfg(has_canvas)]
            Self::Canvas { renderer } => renderer.take_stale(),
            #[allow(unreachable_patterns)]
            _ => false,
        }
    }

    pub(crate) fn set_language_tag(&mut self, language_tag: Option<&str>) {
        match self {
            #[cfg(has_d2d)]
            Self::Direct2D { renderer } => {
                renderer.set_language_tag(language_tag.unwrap_or("en-US"));
            }
            #[cfg(has_sw)]
            Self::Software { renderer, .. } => renderer.set_language_tag(language_tag),
            #[cfg(has_wgpu)]
            Self::Wgpu {
                renderer: Some(renderer),
                ..
            } => renderer.set_language_tag(language_tag),
            #[allow(unreachable_patterns)]
            _ => {}
        }
        let _ = language_tag;
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_frame(
        &mut self,
        width: u32,
        height: u32,
        scale: f64,
        clear: Color,
        dirty: Option<Damage>,
        list: &RenderList,
        timings: Option<&mut RenderFrameTimings>,
    ) -> Result<(), FrameError> {
        let frame = Frame {
            width,
            height,
            scale,
            clear,
            damage: dirty,
            list,
        };
        let _ = &timings;
        #[cfg(all(test, has_gdi, has_sw))]
        if fault::frame_fails(self) {
            return Err(FrameError::Retry("injected"));
        }
        match self {
            #[cfg(has_canvas)]
            Self::Canvas { renderer } => renderer.render(frame)?,
            #[cfg(has_sw)]
            Self::Software {
                renderer,
                surface,
                last_size,
                last_scale,
            } => {
                let dirty = dirty.filter(|_| *last_size == (width, height) && *last_scale == scale);
                let phase_start = Instant::now();
                renderer.render(frame)?;
                let rasterize_us = phase_start.elapsed().as_secs_f64() * 1e6;
                let phase_start = Instant::now();
                #[cfg(target_arch = "wasm32")]
                {
                    if *last_size != (width, height) {
                        surface.resize(width, height);
                        *last_size = (width, height);
                    }
                    surface.present(renderer.pixmap(), dirty.map(|d| d.snapped(scale)), scale)?;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if let (Some(w), Some(h)) = (
                    std::num::NonZeroU32::new(width),
                    std::num::NonZeroU32::new(height),
                ) {
                    if *last_size != (width, height) {
                        surface
                            .resize(w, h)
                            .map_err(|_| FrameError::Retry("software surface resize"))?;
                        *last_size = (width, height);
                    }
                    {
                        let mut buffer = surface
                            .buffer_mut()
                            .map_err(|_| FrameError::Retry("software buffer acquisition"))?;
                        // Only age 1 definitely contains the last presentation.
                        // Older or newly allocated buffers must receive all pixels.
                        let parts = dirty.filter(|_| buffer.age() == 1).map(|damage| {
                            let parts = damage.snapped(scale);
                            let px = |v: f64, most: u32| {
                                (v * scale).round().clamp(0.0, most as f64) as u32
                            };
                            let mut out = Vec::with_capacity(parts.rects().len());
                            for r in parts.rects() {
                                let (x, y) = (px(r.x0, width), px(r.y0, height));
                                let w = px(r.x1, width).saturating_sub(x);
                                let h = px(r.y1, height).saturating_sub(y);
                                if let (Some(width), Some(height)) =
                                    (std::num::NonZeroU32::new(w), std::num::NonZeroU32::new(h))
                                {
                                    out.push(crate::renderers::sw::softbuffer::Rect {
                                        x,
                                        y,
                                        width,
                                        height,
                                    });
                                }
                            }
                            out
                        });
                        if let Some(parts) = parts.filter(|parts| !parts.is_empty()) {
                            for part in &parts {
                                renderer.copy_rect_to_softbuffer(
                                    &mut buffer,
                                    part.x as usize,
                                    part.y as usize,
                                    part.width.get() as usize,
                                    part.height.get() as usize,
                                    width as usize,
                                );
                            }
                            buffer
                                .present_with_damage(&parts)
                                .map_err(|_| FrameError::Retry("software damaged present"))?;
                        } else {
                            renderer.copy_to_softbuffer(&mut buffer);
                            buffer
                                .present()
                                .map_err(|_| FrameError::Retry("software full present"))?;
                        }
                    }
                }
                *last_scale = scale;
                if let Some(timings) = timings {
                    timings.rasterize_us = rasterize_us;
                    timings.present_us = phase_start.elapsed().as_secs_f64() * 1e6;
                }
            }
            #[cfg(has_gdi)]
            Self::Gdi { renderer, hwnd } => {
                renderer.render(frame)?;
                if !renderer.present_to_hwnd(*hwnd) {
                    return Err(FrameError::Retry("GDI BitBlt"));
                }
            }
            #[cfg(has_d2d)]
            Self::Direct2D { renderer } => {
                renderer.render(frame)?;
            }
            #[cfg(has_wgpu)]
            Self::Wgpu {
                renderer,
                window,
                font_bytes,
            } => {
                if renderer.is_none() {
                    let fresh = sagui_wgpu::WgpuRenderer::new_with_font(
                        window.clone(),
                        width,
                        height,
                        font_bytes.clone(),
                    )
                    .inspect_err(|e| eprintln!("sagui wgpu recovery: {e}"))
                    .map_err(|_| FrameError::Failed("wgpu target recreation"))?;
                    *renderer = Some(Box::new(fresh));
                }
                let result = renderer.as_mut().unwrap().render(frame);
                if matches!(result, Err(FrameError::TargetLost)) {
                    // Release the previous swap chain before creating another for the HWND.
                    *renderer = None;
                }
                result?;
            }
            Self::Lost => return Err(FrameError::Failed("no renderer")),
        }
        Ok(())
    }
}

/// Makes a backend fail on purpose, so that tests can lose a device. Not part
/// of any build but the tests'.
#[cfg(all(test, has_gdi, has_sw))]
pub(crate) mod fault {
    use super::{RenderBackend, WindowRenderer};
    use std::cell::RefCell;

    #[derive(Default)]
    struct Faults {
        creation: Vec<RenderBackend>,
        /// How many more frames of a backend fail.
        frames: Vec<(RenderBackend, u32)>,
    }

    thread_local!(static FAULTS: RefCell<Faults> = RefCell::default());

    pub(crate) fn fail_creation(backend: RenderBackend) {
        FAULTS.with_borrow_mut(|f| f.creation.push(backend));
    }

    /// `u32::MAX` frames is for good.
    pub(crate) fn fail_frames(backend: RenderBackend, frames: u32) {
        FAULTS.with_borrow_mut(|f| f.frames.push((backend, frames)));
    }

    pub(crate) fn clear() {
        FAULTS.take();
    }

    pub(super) fn creation_fails(backend: RenderBackend) -> bool {
        FAULTS.with_borrow(|f| f.creation.contains(&backend))
    }

    pub(super) fn frame_fails(renderer: &WindowRenderer) -> bool {
        let backend = match renderer {
            WindowRenderer::Software { .. } => RenderBackend::Software,
            #[cfg(has_gdi)]
            WindowRenderer::Gdi { .. } => RenderBackend::Gdi,
            #[cfg(has_d2d)]
            WindowRenderer::Direct2D { .. } => RenderBackend::Direct2D,
            #[allow(unreachable_patterns)]
            _ => return false,
        };
        FAULTS.with_borrow_mut(|f| {
            let fault = f.frames.iter_mut().find(|(b, n)| *b == backend && *n > 0);
            fault
                .map(|(_, n)| *n -= u32::from(*n != u32::MAX))
                .is_some()
        })
    }
}
