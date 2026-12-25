//! Fonts the application brought, found by the name it gave them. Nothing here
//! is linked unless [`bundle_font`] is called.

use super::{FontData, FontFamily, FontSpec};
use crate::fonts::{self, FaceInfo};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Set by the first font, so that an application without one links no lookup.
static FIND: OnceLock<fn(&FontSpec) -> Option<&'static FontData>> = OnceLock::new();
static FACES: Mutex<Vec<Face>> = Mutex::new(Vec::new());

struct Face {
    family: Arc<str>,
    info: FaceInfo,
    data: &'static FontData,
    /// A variable face set to the weights asked of it so far.
    instances: Vec<(u16, &'static FontData)>,
}

/// Makes the TTF or OTF file in `bytes` a face of the family `name` for the
/// software and wgpu renderers. It is kept until the process ends. `false` for
/// a file which cannot be read.
pub fn bundle_font(name: &str, bytes: Arc<[u8]>) -> bool {
    let Some(info) = FaceInfo::read(&bytes) else {
        return false;
    };
    let Some(mut data) = FontData::from_arc(bytes) else {
        return false;
    };
    data.bundled = Some(info.weight);
    FACES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Face {
            family: name.into(),
            info,
            data: Box::leak(Box::new(data)),
            instances: Vec::new(),
        });
    let _ = FIND.set(lookup);
    true
}

pub(super) fn find(spec: &FontSpec) -> Option<&'static FontData> {
    FIND.get()?(spec)
}

fn lookup(spec: &FontSpec) -> Option<&'static FontData> {
    let chosen;
    let family: &str = match &spec.family {
        FontFamily::Named(name) => name,
        FontFamily::System => {
            chosen = fonts::ui_family()?;
            &chosen
        }
        FontFamily::Monospace => {
            chosen = fonts::mono_family()?;
            &chosen
        }
    };
    let weight = spec.weight.value();
    let mut faces = FACES.lock().unwrap_or_else(PoisonError::into_inner);
    let ours = faces.iter().filter(|face| &*face.family == family);
    let index = fonts::best_face(ours.map(|face| face.info), weight, spec.italic)?;
    let face = faces
        .iter_mut()
        .filter(|face| &*face.family == family)
        .nth(index)?;
    let Some((low, high)) = face.info.weight_range else {
        return Some(face.data);
    };
    let weight = weight.clamp(low, high.max(low));
    if let Some(&(_, data)) = face.instances.iter().find(|made| made.0 == weight) {
        return Some(data);
    }
    let mut data = face.data.clone();
    data.coords = face
        .data
        .as_ref()
        .variations()
        .normalized_coords([(swash::tag_from_bytes(b"wght"), f32::from(weight))])
        .collect();
    // Glyphs of one weight must not come out of the cache for another.
    data.key = swash::CacheKey::new();
    data.bundled = Some(weight);
    let data = &*Box::leak(Box::new(data));
    face.instances.push((weight, data));
    Some(data)
}
