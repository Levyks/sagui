//! Raster image display widget (`Image`) with `Contain`, `Cover`, `Fill`, EXIF
//! [`ImageOrientation`], [`WriteableBitmap`], and lightweight SVG/BMP helpers.

use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, IntoReactive, ReactiveProp, RwSignal};
use sagui_core::render::{ImageData, PaintCx};
use sagui_core::tree::{NodeFlags, ReactiveInvalidation, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

/// EXIF-style image orientation transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageOrientation {
    #[default]
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
    FlipHorizontal,
    FlipVertical,
}

/// Applies `orientation` to an RGBA [`ImageData`] buffer.
pub fn orient_image(src: &ImageData, orientation: ImageOrientation) -> ImageData {
    if orientation == ImageOrientation::Normal
        || src.width == 0
        || src.height == 0
        || src.pixels().is_none()
    {
        return src.clone();
    }
    let (w, h) = (src.width as usize, src.height as usize);
    let (dw, dh) = match orientation {
        ImageOrientation::Rotate90 | ImageOrientation::Rotate270 => (h, w),
        _ => (w, h),
    };
    let mut out = vec![0u8; dw * dh * 4];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = match orientation {
                ImageOrientation::Normal => (x, y),
                ImageOrientation::Rotate90 => (h - 1 - y, x),
                ImageOrientation::Rotate180 => (w - 1 - x, h - 1 - y),
                ImageOrientation::Rotate270 => (y, w - 1 - x),
                ImageOrientation::FlipHorizontal => (w - 1 - x, y),
                ImageOrientation::FlipVertical => (x, h - 1 - y),
            };
            let si = (y * w + x) * 4;
            let di = (dy * dw + dx) * 4;
            out[di..di + 4].copy_from_slice(&src.rgba[si..si + 4]);
        }
    }
    ImageData::from_rgba(dw as u32, dh as u32, out)
}

/// Mutable pixel buffer paired with a reactive version signal (equivalent to MewUI's `WriteableBitmap`).
#[derive(Clone)]
pub struct WriteableBitmap {
    width: u32,
    height: u32,
    pixels: RwSignal<Vec<u8>>,
}

impl WriteableBitmap {
    pub fn new(width: u32, height: u32, fill: Color) -> Self {
        let mut buf =
            vec![0u8; ImageData::byte_len(width, height).expect("bitmap dimensions overflow")];
        for px in buf.as_chunks_mut::<4>().0 {
            px[0] = fill.r;
            px[1] = fill.g;
            px[2] = fill.b;
            px[3] = fill.a;
        }
        Self {
            width,
            height,
            pixels: RwSignal::new(buf),
        }
    }

    pub fn set_pixel(&self, x: u32, y: u32, color: Color) {
        if x >= self.width || y >= self.height {
            return;
        }
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        self.pixels.update(|buf| {
            buf[idx] = color.r;
            buf[idx + 1] = color.g;
            buf[idx + 2] = color.b;
            buf[idx + 3] = color.a;
        });
    }

    pub fn to_image_data(&self) -> ImageData {
        ImageData::from_rgba(self.width, self.height, self.pixels.get())
    }
}

/// Decodes a 24-bit or 32-bit uncompressed Windows BMP image into RGBA [`ImageData`].
pub fn decode_bmp(bytes: &[u8]) -> Option<ImageData> {
    if bytes.len() < 54 || &bytes[0..2] != b"BM" {
        return None;
    }
    let data_offset = u32::from_le_bytes(bytes[10..14].try_into().ok()?) as usize;
    let w = usize::try_from(i32::from_le_bytes(bytes[18..22].try_into().ok()?)).ok()?;
    let h_raw = i32::from_le_bytes(bytes[22..26].try_into().ok()?);
    if data_offset < 54 || h_raw == i32::MIN || bytes[30..34] != [0; 4] {
        return None;
    }
    let top_down = h_raw < 0;
    let h = h_raw.unsigned_abs() as usize;
    let bpp = u16::from_le_bytes(bytes[28..30].try_into().ok()?) as usize;
    if (bpp != 24 && bpp != 32) || w == 0 || h == 0 {
        return None;
    }
    let bytes_per_px = bpp / 8;
    let row_stride = w.checked_mul(bytes_per_px)?.div_ceil(4).checked_mul(4)?;
    if data_offset.checked_add(row_stride.checked_mul(h)?)? > bytes.len() {
        return None;
    }
    let mut out = vec![0u8; ImageData::byte_len(w as u32, h as u32)?];
    for row in 0..h {
        let src_row = if top_down { row } else { h - 1 - row };
        let src_off = data_offset + src_row * row_stride;
        for col in 0..w {
            let s = src_off + col * bytes_per_px;
            let d = (row * w + col) * 4;
            out[d] = bytes[s + 2];
            out[d + 1] = bytes[s + 1];
            out[d + 2] = bytes[s];
            out[d + 3] = if bytes_per_px == 4 { bytes[s + 3] } else { 255 };
        }
    }
    Some(ImageData::from_rgba(w as u32, h as u32, out))
}

/// How an `Image` scales its pixel buffer within its layout bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageFit {
    /// Preserves aspect ratio, fitting completely inside bounds (letterboxed).
    #[default]
    Contain,
    /// Preserves aspect ratio, filling bounds completely (cropped).
    Cover,
    /// Stretches to fill bounds exactly.
    Fill,
}

impl IntoReactive<ImageFit> for ImageFit {
    fn into_reactive(self) -> ReactiveProp<Self> {
        ReactiveProp::Static(self)
    }
}

pub struct Image {
    modifiers: sagui_core::tree::Modifiers,
    data: ReactiveProp<ImageData>,
    width: ReactiveProp<Option<f64>>,
    height: ReactiveProp<Option<f64>>,
    fit: ReactiveProp<ImageFit>,
    border: ReactiveProp<bool>,
}

/// Creates a raster `Image` widget from a static or reactive RGBA `ImageData` source.
pub fn image_view(data: impl IntoReactive<ImageData>) -> Image {
    Image {
        modifiers: Default::default(),
        data: data.into_reactive(),
        width: ReactiveProp::Static(None),
        height: ReactiveProp::Static(None),
        fit: ReactiveProp::Static(ImageFit::Contain),
        border: ReactiveProp::Static(false),
    }
}

impl Image {
    pub fn size(mut self, width: impl IntoReactive<f64>, height: impl IntoReactive<f64>) -> Self {
        self.width = width.into_reactive().map(Some);
        self.height = height.into_reactive().map(Some);
        self
    }

    pub fn fit(mut self, fit: impl IntoReactive<ImageFit>) -> Self {
        self.fit = fit.into_reactive();
        self
    }

    pub fn bordered(self) -> Self {
        self.bordered_when(true)
    }

    pub fn bordered_when(mut self, bordered: impl IntoReactive<bool>) -> Self {
        self.border = bordered.into_reactive();
        self
    }
}

struct ImageWidget {
    source: Image,
    data: ImageData,
    width: Option<f64>,
    height: Option<f64>,
    fit: ImageFit,
    border: bool,
    layout_changed: bool,
}

impl Image {
    common_modifiers!();
    common_height!();
    common_width!();
}
impl View for Image {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            tree.insert_widget(
                ImageWidget {
                    source: self,
                    data: ImageData::from_rgba(0, 0, Vec::new()),
                    width: None,
                    height: None,
                    fit: ImageFit::Contain,
                    border: false,
                    layout_changed: false,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl Widget for ImageWidget {
    fn reactive_invalidation(&self) -> ReactiveInvalidation {
        if self.layout_changed {
            ReactiveInvalidation::Layout
        } else {
            ReactiveInvalidation::PaintOnly
        }
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let data_changed = self.source.data.update(&mut self.data);
            self.layout_changed = data_changed
                | self.source.width.update(&mut self.width)
                | self.source.height.update(&mut self.height);
            self.layout_changed
                | self.source.fit.update(&mut self.fit)
                | self.source.border.update(&mut self.border)
        })
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let w = self
            .width
            .unwrap_or(self.data.width as f64)
            .min(constraints.max.width);
        let h = self
            .height
            .unwrap_or(self.data.height as f64)
            .min(constraints.max.height);
        Size::new(w, h)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        if self.data.width == 0 || self.data.height == 0 {
            return;
        }
        let img_w = self.data.width as f64;
        let img_h = self.data.height as f64;
        let bw = bounds.width().max(1.0);
        let bh = bounds.height().max(1.0);

        let dest = match self.fit {
            ImageFit::Fill => bounds,
            ImageFit::Contain => {
                let scale = (bw / img_w).min(bh / img_h);
                let dw = img_w * scale;
                let dh = img_h * scale;
                let dx = bounds.x0 + (bw - dw) * 0.5;
                let dy = bounds.y0 + (bh - dh) * 0.5;
                Rect::new(dx, dy, dx + dw, dy + dh)
            }
            ImageFit::Cover => {
                let scale = (bw / img_w).max(bh / img_h);
                let dw = img_w * scale;
                let dh = img_h * scale;
                let dx = bounds.x0 + (bw - dw) * 0.5;
                let dy = bounds.y0 + (bh - dh) * 0.5;
                Rect::new(dx, dy, dx + dw, dy + dh)
            }
        };

        cx.with_clip(bounds, |cx| {
            cx.draw_image(dest, self.data.clone());
        });

        if self.border {
            let theme = *cx.theme();
            cx.stroke_rounded_rect(
                RoundedRect::from_rect(bounds, f64::from(theme.metrics.radius)),
                theme.colors.hairline,
                1.0,
            );
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::Image,
        ))
    }
}

#[test]
fn truncated_or_invalid_images_are_rejected_before_processing() {
    let img = ImageData::from_rgba(2, 2, vec![0; 4]);
    assert_eq!(orient_image(&img, ImageOrientation::Rotate90), img);
    assert_eq!(
        sagui_core::render::apply_image_filter(
            &img,
            &sagui_core::render::ImageFilter::Blur { radius: 1 }
        ),
        img
    );
    let mut bmp = [0u8; 58];
    bmp[..2].copy_from_slice(b"BM");
    bmp[10] = 54;
    bmp[14] = 40;
    bmp[18] = 1;
    bmp[22] = 1;
    bmp[26] = 1;
    bmp[28] = 24;
    assert!(decode_bmp(&bmp).is_some());
    assert!(decode_bmp(&bmp[..57]).is_none());
    bmp[18..22].copy_from_slice(&(-1i32).to_le_bytes());
    assert!(decode_bmp(&bmp).is_none());
}
