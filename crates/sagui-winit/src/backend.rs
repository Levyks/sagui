//! Multi-backend window renderer abstraction (`Software`, `Gdi`, `Direct2D`, `Wgpu`).

use sagui_core::color::Color;
use sagui_core::geometry::Rect;
use sagui_core::render::{RenderList, TextMeasurer};
use std::sync::Arc;
#[cfg(feature = "sw")]
use web_time::Instant;
use winit::window::Window;

#[cfg(any(
    feature = "sw",
    all(feature = "gdi", windows),
    all(feature = "d2d", windows),
    feature = "wgpu",
    all(feature = "canvas", target_arch = "wasm32"),
))]
use sagui_core::render::FrameRenderer;
use sagui_core::render::{Frame, FrameError};

/// Selects which rendering backend `WinitPlatformHost` uses for windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderBackend {
    /// The browser's Canvas 2D context (`sagui-canvas`), with its fonts and text shaping.
    #[cfg(all(feature = "canvas", target_arch = "wasm32"))]
    Canvas,
    /// CPU software renderer (`tiny-skia` + `swash` + `softbuffer`).
    #[cfg(feature = "sw")]
    Software,
    /// Native Win32 GDI/GDI+ renderer (`tiny-gdi` + ClearType).
    #[cfg(all(feature = "gdi", windows))]
    Gdi,
    /// Native Win32 Direct2D + DirectWrite GPU renderer (`sagui-d2d`).
    #[cfg(all(feature = "d2d", windows))]
    Direct2D,
    /// GPU-accelerated renderer (`wgpu` — DX12 / Metal / Vulkan).
    #[cfg(feature = "wgpu")]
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
        #[cfg(all(feature = "canvas", target_arch = "wasm32"))]
        {
            return Some(Self::Canvas);
        }
        #[cfg(all(feature = "d2d", windows))]
        {
            return Some(Self::Direct2D);
        }
        #[cfg(all(feature = "gdi", windows))]
        {
            return Some(Self::Gdi);
        }
        #[cfg(feature = "wgpu")]
        {
            return Some(Self::Wgpu);
        }
        #[cfg(feature = "sw")]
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
            #[cfg(all(feature = "canvas", target_arch = "wasm32"))]
            Self::Canvas,
            #[cfg(all(feature = "d2d", windows))]
            Self::Direct2D,
            #[cfg(all(feature = "gdi", windows))]
            Self::Gdi,
            #[cfg(feature = "wgpu")]
            Self::Wgpu,
            #[cfg(feature = "sw")]
            Self::Software,
        ]
        .to_vec()
    }

    pub fn name(self) -> &'static str {
        match self {
            #[cfg(all(feature = "canvas", target_arch = "wasm32"))]
            Self::Canvas => "canvas",
            #[cfg(feature = "sw")]
            Self::Software => "sw",
            #[cfg(all(feature = "gdi", windows))]
            Self::Gdi => "gdi",
            #[cfg(all(feature = "d2d", windows))]
            Self::Direct2D => "d2d",
            #[cfg(feature = "wgpu")]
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
            #[cfg(all(feature = "canvas", target_arch = "wasm32"))]
            Self::Canvas => Box::new(sagui_canvas::CanvasTextMeasurer::new(
                font_family,
                font_bytes.as_deref(),
            )),
            #[cfg(feature = "sw")]
            Self::Software => {
                let font = font_bytes
                    .and_then(sagui_sw::FontData::from_arc)
                    .or_else(sagui_sw::load_default_system_font);
                Box::new(sagui_sw::SwashTextMeasurer::new(font))
            }
            #[cfg(all(feature = "gdi", windows))]
            Self::Gdi => Box::new(sagui_gdi::GdiTextMeasurer::with_family(font_family)),
            #[cfg(all(feature = "d2d", windows))]
            Self::Direct2D => Box::new(sagui_d2d::D2dTextMeasurer::with_family(font_family)),
            #[cfg(feature = "wgpu")]
            Self::Wgpu => {
                let font = font_bytes
                    .and_then(sagui_wgpu::FontData::from_arc)
                    .or_else(sagui_wgpu::load_default_system_font);
                Box::new(sagui_wgpu::WgpuTextMeasurer::new(font))
            }
        }
    }
}

pub(crate) enum WindowRenderer {
    /// No renderer could be made. Every frame fails, which makes the host try
    /// again.
    Lost,
    #[cfg(all(feature = "canvas", target_arch = "wasm32"))]
    Canvas {
        renderer: sagui_canvas::CanvasRenderer,
    },
    #[cfg(feature = "sw")]
    Software {
        renderer: Box<sagui_sw::SoftwareRenderer>,
        #[cfg(not(target_arch = "wasm32"))]
        surface: sagui_sw::softbuffer::Surface<Arc<Window>, Arc<Window>>,
        #[cfg(target_arch = "wasm32")]
        surface: crate::canvas::CanvasSurface,
        last_size: (u32, u32),
        last_scale: f64,
    },
    #[cfg(all(feature = "gdi", windows))]
    Gdi {
        renderer: sagui_gdi::GdiRenderer,
        hwnd: isize,
    },
    #[cfg(all(feature = "d2d", windows))]
    Direct2D { renderer: sagui_d2d::D2dRenderer },
    #[cfg(feature = "wgpu")]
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
        #[cfg(all(test, windows, feature = "sw", feature = "gdi"))]
        if fault::creation_fails(backend) {
            return None;
        }
        match backend {
            #[cfg(all(feature = "canvas", target_arch = "wasm32"))]
            RenderBackend::Canvas => {
                use winit::platform::web::WindowExtWebSys;
                let canvas = window.canvas()?;
                let renderer =
                    sagui_canvas::CanvasRenderer::new(canvas, move || window.request_redraw())?;
                Some(Self::Canvas { renderer })
            }
            #[cfg(feature = "sw")]
            RenderBackend::Software => {
                #[cfg(not(target_arch = "wasm32"))]
                let surface = {
                    let context = sagui_sw::softbuffer::Context::new(window.clone())
                        .inspect_err(|e| eprintln!("sagui sw context: {e}"))
                        .ok()?;
                    sagui_sw::softbuffer::Surface::new(&context, window)
                        .inspect_err(|e| eprintln!("sagui sw surface: {e}"))
                        .ok()?
                };
                #[cfg(target_arch = "wasm32")]
                let surface = crate::canvas::CanvasSurface::new(&window)?;
                Some(Self::Software {
                    renderer: Box::new(sagui_sw::SoftwareRenderer::with_font_bytes(font_bytes)),
                    surface,
                    last_size: (0, 0),
                    last_scale: 0.,
                })
            }
            #[cfg(all(feature = "gdi", windows))]
            RenderBackend::Gdi => {
                use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                let hwnd = match window.window_handle().ok()?.as_raw() {
                    RawWindowHandle::Win32(h) => h.hwnd.get(),
                    _ => return None,
                };
                Some(Self::Gdi {
                    renderer: sagui_gdi::GdiRenderer::with_default_family(font_family),
                    hwnd,
                })
            }
            #[cfg(all(feature = "d2d", windows))]
            RenderBackend::Direct2D => {
                use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                let hwnd = match window.window_handle().ok()?.as_raw() {
                    RawWindowHandle::Win32(h) => h.hwnd.get(),
                    _ => return None,
                };
                let renderer = sagui_d2d::D2dRenderer::with_default_family_and_locale(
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
            #[cfg(feature = "wgpu")]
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
            #[cfg(all(feature = "canvas", target_arch = "wasm32"))]
            Self::Canvas { renderer } => renderer.take_stale(),
            #[allow(unreachable_patterns)]
            _ => false,
        }
    }

    pub(crate) fn set_language_tag(&mut self, language_tag: Option<&str>) {
        match self {
            #[cfg(all(feature = "d2d", windows))]
            Self::Direct2D { renderer } => {
                renderer.set_language_tag(language_tag.unwrap_or("en-US"));
            }
            #[cfg(feature = "sw")]
            Self::Software { renderer, .. } => renderer.set_language_tag(language_tag),
            #[cfg(feature = "wgpu")]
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
        dirty: Option<Rect>,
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
        #[cfg(all(test, windows, feature = "sw", feature = "gdi"))]
        if fault::frame_fails(self) {
            return Err(FrameError::Retry("injected"));
        }
        match self {
            #[cfg(all(feature = "canvas", target_arch = "wasm32"))]
            Self::Canvas { renderer } => renderer.render(frame)?,
            #[cfg(feature = "sw")]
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
                    surface.present(
                        renderer.pixmap(),
                        dirty.map(|rect| rect.scale_from_origin(scale)),
                    )?;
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
                        let damage = dirty.filter(|_| buffer.age() == 1).and_then(|rect| {
                            let x0 = (rect.x0 * scale).floor().clamp(0.0, width as f64) as u32;
                            let y0 = (rect.y0 * scale).floor().clamp(0.0, height as f64) as u32;
                            let x1 = (rect.x1 * scale).ceil().clamp(0.0, width as f64) as u32;
                            let y1 = (rect.y1 * scale).ceil().clamp(0.0, height as f64) as u32;
                            let w = x1.saturating_sub(x0);
                            let h = y1.saturating_sub(y0);
                            Some((
                                sagui_sw::softbuffer::Rect {
                                    x: x0,
                                    y: y0,
                                    width: std::num::NonZeroU32::new(w)?,
                                    height: std::num::NonZeroU32::new(h)?,
                                },
                                w as usize,
                                h as usize,
                            ))
                        });
                        if let Some((damage, copy_w, copy_h)) = damage {
                            renderer.copy_rect_to_softbuffer(
                                &mut buffer,
                                damage.x as usize,
                                damage.y as usize,
                                copy_w,
                                copy_h,
                                width as usize,
                            );
                            buffer
                                .present_with_damage(&[damage])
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
            #[cfg(all(feature = "gdi", windows))]
            Self::Gdi { renderer, hwnd } => {
                renderer.render(frame)?;
                if !renderer.present_to_hwnd(*hwnd) {
                    return Err(FrameError::Retry("GDI BitBlt"));
                }
            }
            #[cfg(all(feature = "d2d", windows))]
            Self::Direct2D { renderer } => {
                renderer.render(frame)?;
            }
            #[cfg(feature = "wgpu")]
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
#[cfg(all(test, windows, feature = "sw", feature = "gdi"))]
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
            #[cfg(feature = "gdi")]
            WindowRenderer::Gdi { .. } => RenderBackend::Gdi,
            #[cfg(feature = "d2d")]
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
