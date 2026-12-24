//! Which graphics API to use, and the process's one instance of each.
//!
//! Making an instance loads the drivers of every API it is asked about, and a
//! driver stays in the process to run code whenever a thread ends. So one API
//! is asked at a time, the preferred first: on Windows, a machine with
//! Direct3D 12 never loads the OpenGL or Vulkan drivers. `WGPU_BACKEND`
//! replaces the order.

use wgpu::Backends;

#[cfg(windows)]
const ORDER: &[Backends] = &[Backends::DX12, Backends::VULKAN, Backends::GL];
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
    let chosen = Backends::from_env().map(|backends| [backends]);
    let order = chosen.as_ref().map_or(ORDER, |one| one);
    let mut error = String::new();
    for &backends in order {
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
