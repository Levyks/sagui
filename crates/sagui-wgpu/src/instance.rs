//! Which graphics API to use, and the process's one instance of each.
//!
//! Making an instance loads the drivers of every API it is asked about, and a
//! driver stays in the process to run code whenever a thread ends. So one API
//! is asked at a time, the preferred first: on Windows, a machine with
//! Direct3D 12 never loads the OpenGL or Vulkan drivers. `WGPU_BACKEND`
//! replaces the order. OpenGL is not built on Windows.

use wgpu::Backends;

#[cfg(windows)]
const ORDER: &[Backends] = &[Backends::DX12, Backends::VULKAN];
#[cfg(target_vendor = "apple")]
const ORDER: &[Backends] = &[Backends::METAL];
/// The browser picks between WebGPU and WebGL itself.
#[cfg(target_arch = "wasm32")]
const ORDER: &[Backends] = &[Backends::all()];
#[cfg(not(any(windows, target_vendor = "apple", target_arch = "wasm32")))]
const ORDER: &[Backends] = &[Backends::VULKAN, Backends::GL];

fn new_instance(backends: Backends) -> wgpu::Instance {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends;
    // A swap chain made for the window itself keeps covering what GDI draws
    // there after it is gone, so the software renderer which takes over would
    // not be seen. One on a composition visual goes away with its surface.
    descriptor.backend_options.dx12.presentation_system =
        wgpu::Dx12SwapchainKind::DxgiFromVisual.with_env();
    wgpu::Instance::new(descriptor)
}

/// Calls `open` with the instance of each API in turn until one succeeds.
pub(crate) fn connect<T>(
    mut open: impl FnMut(&wgpu::Instance) -> Result<T, String>,
) -> Result<T, String> {
    let built = wgpu::Instance::enabled_backend_features();
    let mut error = String::new();
    for backends in order(Backends::from_env(), built)? {
        match cache::with(backends, &mut open) {
            Ok(value) => return Ok(value),
            Err(failed) => error = failed,
        }
    }
    Err(error)
}

/// An instance which has served is kept until the process ends: dropping one
/// unloads drivers, which not all of them survive. It is replaced only when it
/// stops serving, as after its adapter is gone.
#[cfg(not(target_arch = "wasm32"))]
mod cache {
    use super::{Backends, new_instance};
    use std::sync::{Mutex, PoisonError};

    struct Cached {
        backends: Backends,
        instance: wgpu::Instance,
        served: bool,
    }

    static CACHE: Mutex<Vec<Cached>> = Mutex::new(Vec::new());

    pub(super) fn with<T>(
        backends: Backends,
        open: &mut impl FnMut(&wgpu::Instance) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        let at = cache.iter().position(|c| c.backends == backends);
        let at = at.unwrap_or_else(|| {
            cache.push(Cached {
                backends,
                instance: new_instance(backends),
                served: false,
            });
            cache.len() - 1
        });
        let entry = &mut cache[at];
        let mut result = open(&entry.instance);
        if result.is_err() && entry.served {
            entry.instance = new_instance(backends);
            entry.served = false;
            result = open(&entry.instance);
        }
        entry.served |= result.is_ok();
        result
    }
}

/// The browser's handles stay on their thread, and it has no drivers to keep.
#[cfg(target_arch = "wasm32")]
mod cache {
    pub(super) fn with<T>(
        backends: super::Backends,
        open: &mut impl FnMut(&wgpu::Instance) -> Result<T, String>,
    ) -> Result<T, String> {
        open(&super::new_instance(backends))
    }
}

/// The APIs to ask, in turn: what `WGPU_BACKEND` asked for, else [`ORDER`].
fn order(asked: Option<Backends>, built: Backends) -> Result<Vec<Backends>, String> {
    match asked {
        None => Ok(ORDER.to_vec()),
        Some(asked) if cfg!(windows) && asked == Backends::GL && !built.contains(asked) => {
            Err("WGPU_BACKEND asks for OpenGL, which sagui does not build on Windows".to_owned())
        }
        Some(asked) => Ok(vec![asked]),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{Backends, order};

    #[test]
    fn opengl_alone_is_refused_by_name_on_windows() {
        let built = wgpu::Instance::enabled_backend_features();
        assert!(!built.contains(Backends::GL), "OpenGL is built in");
        let refused = order(Some(Backends::GL), built).unwrap_err();
        assert!(
            refused.contains("WGPU_BACKEND") && refused.contains("OpenGL"),
            "{refused}"
        );
        let both = Backends::GL | Backends::DX12;
        assert_eq!(order(Some(both), built), Ok(vec![both]));
    }
}
