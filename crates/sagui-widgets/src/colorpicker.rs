use crate::scroll::scroll_viewer;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

pub struct ColorPicker {
    modifiers: sagui_core::tree::Modifiers,
    color: RwSignal<Color>,
    width: f64,
}

/// Color swatch + hex readout with a floating HSV saturation/value + hue + preset popup.
pub fn color_picker(color: RwSignal<Color>) -> ColorPicker {
    ColorPicker {
        modifiers: Default::default(),
        color,
        width: 140.0,
    }
}

impl ColorPicker {
    pub fn width(mut self, w: impl Into<f64>) -> Self {
        let w = w.into();
        self.width = w.max(100.0);
        self
    }
}

fn rgb_to_hsv(c: Color) -> (f64, f64, f64) {
    let r = c.r as f64 / 255.0;
    let g = c.g as f64 / 255.0;
    let b = c.b as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d < 1e-6 {
        0.0
    } else if (max - r).abs() < 1e-6 {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if (max - g).abs() < 1e-6 {
        60.0 * (((b - r) / d) + 2.0)
    } else {
        60.0 * (((r - g) / d) + 4.0)
    };
    let s = if max < 1e-6 { 0.0 } else { d / max };
    (h, s, max)
}

fn hsv_to_rgb(h: f64, s: f64, v: f64) -> Color {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    Color::rgb(
        ((r + m) * 255.0).round() as u8,
        ((g + m) * 255.0).round() as u8,
        ((b + m) * 255.0).round() as u8,
    )
}

fn format_hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

struct ColorPickerWidget {
    color: RwSignal<Color>,
    cached: Color,
    width: f64,
}

impl ColorPicker {
    common_modifiers!();
    common_height!();
    common_size!();
}
impl View for ColorPicker {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let initial = self.color.get();

            tree.insert_widget(
                ColorPickerWidget {
                    color: self.color,
                    cached: initial,
                    width: self.width,
                },
                SmallVec::new(),
            )
        };
        modifiers.apply(tree, id)
    }
}

impl ColorPickerWidget {
    fn open_picker(&self, cx: &mut Cx<'_>) {
        let (h, s, v) = rgb_to_hsv(self.cached);
        // It scrolls in a window too short for it.
        let panel = ColorPopupWidget {
            color: self.color,
            hue: h,
            sat: s,
            val: v,
            drag_mode: DragMode::None,
        };
        let width = ColorPopupWidget::WIDTH;
        cx.popup(scroll_viewer(panel).frame_width(width)).open();
    }
}

impl Widget for ColorPickerWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn reactive_invalidation(&self) -> sagui_core::tree::ReactiveInvalidation {
        sagui_core::tree::ReactiveInvalidation::PaintOnly
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.color.get());
        let changed = next != self.cached;
        self.cached = next;
        (changed, deps)
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        Size::new(self.width.min(constraints.max.width), 32.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 6.0);
        cx.fill_rounded_rect(rr, theme.colors.surface);
        let border =
            if state.contains(NodeFlags::FOCUS_VISIBLE) || state.contains(NodeFlags::HOVERED) {
                theme.colors.accent
            } else {
                theme.colors.field
            };
        cx.stroke_rounded_rect(rr, border, 1.0);

        let swatch = Rect::from_origin_size(
            Point::new(bounds.x0 + 6.0, bounds.y0 + 6.0),
            Size::new(20.0, 20.0),
        );
        cx.fill_rounded_rect(RoundedRect::from_rect(swatch, 4.0), self.cached);
        cx.stroke_rounded_rect(
            RoundedRect::from_rect(swatch, 4.0),
            theme.colors.hairline,
            1.0,
        );

        cx.draw_text(
            format_hex(self.cached),
            Point::new(bounds.x0 + 34.0, bounds.y0 + (bounds.height() - 16.0) * 0.5),
            13.0,
            theme.colors.text,
        );
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if bounds.contains(pos) => {
                self.open_picker(cx);
                Propagation::Stop
            }
            Event::KeyDown {
                key: Key::Space | Key::Enter | Key::Down,
                ..
            } if state.contains(NodeFlags::FOCUSED) => {
                self.open_picker(cx);
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &self,
        _bounds: Rect,
        _state: NodeFlags,
    ) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::ColorWell);
        node.set_has_popup(sagui_core::accesskit::HasPopup::Dialog);
        node.set_value(format_hex(self.cached));
        node.add_action(sagui_core::accesskit::Action::Click);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        req: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        _state: NodeFlags,
    ) {
        if req.action == sagui_core::accesskit::Action::Click {
            self.open_picker(cx);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Sv,
    Hue,
}

const PRESETS: [Color; 8] = [
    Color::rgb(37, 99, 235),
    Color::rgb(220, 38, 38),
    Color::rgb(22, 163, 74),
    Color::rgb(234, 179, 8),
    Color::rgb(147, 51, 234),
    Color::rgb(236, 72, 153),
    Color::rgb(15, 23, 42),
    Color::rgb(248, 250, 252),
];

struct ColorPopupWidget {
    color: RwSignal<Color>,
    hue: f64,
    sat: f64,
    val: f64,
    drag_mode: DragMode,
}

impl View for ColorPopupWidget {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, SmallVec::new())
    }
}

impl ColorPopupWidget {
    const PAD: f64 = 10.0;
    const SV_SIZE: f64 = 160.0;
    const HUE_H: f64 = 16.0;
    const SWATCH_H: f64 = 20.0;
    const WIDTH: f64 = Self::PAD * 2.0 + Self::SV_SIZE;

    fn sv_rect(bounds: Rect) -> Rect {
        Rect::from_origin_size(
            Point::new(bounds.x0 + Self::PAD, bounds.y0 + Self::PAD),
            Size::new(Self::SV_SIZE, Self::SV_SIZE),
        )
    }

    fn hue_rect(bounds: Rect) -> Rect {
        Rect::from_origin_size(
            Point::new(
                bounds.x0 + Self::PAD,
                bounds.y0 + Self::PAD + Self::SV_SIZE + 8.0,
            ),
            Size::new(Self::SV_SIZE, Self::HUE_H),
        )
    }

    fn presets_y(bounds: Rect) -> f64 {
        bounds.y0 + Self::PAD + Self::SV_SIZE + 8.0 + Self::HUE_H + 8.0
    }

    fn update_sv(&mut self, bounds: Rect, pos: Point) {
        let r = Self::sv_rect(bounds);
        self.sat = ((pos.x - r.x0) / r.width()).clamp(0.0, 1.0);
        self.val = (1.0 - (pos.y - r.y0) / r.height()).clamp(0.0, 1.0);
        self.color.set(hsv_to_rgb(self.hue, self.sat, self.val));
    }

    fn update_hue(&mut self, bounds: Rect, pos: Point) {
        let r = Self::hue_rect(bounds);
        self.hue = (((pos.x - r.x0) / r.width()).clamp(0.0, 1.0)) * 360.0;
        self.color.set(hsv_to_rgb(self.hue, self.sat, self.val));
    }
}

impl Widget for ColorPopupWidget {
    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        _constraints: BoxConstraints,
    ) -> Size {
        Size::new(
            Self::WIDTH,
            Self::PAD * 2.0 + Self::SV_SIZE + 8.0 + Self::HUE_H + 8.0 + Self::SWATCH_H,
        )
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let rr = RoundedRect::from_rect(bounds, 8.0);
        cx.fill_rounded_rect(rr, theme.colors.surface);
        cx.stroke_rounded_rect(rr, theme.colors.hairline, 1.0);

        // 16x16 Saturation-Value grid (smooth visual, zero shader dependency)
        let sv = Self::sv_rect(bounds);
        let steps = 16usize;
        let cell = Self::SV_SIZE / steps as f64;
        for row in 0..steps {
            let v = 1.0 - (row as f64 + 0.5) / steps as f64;
            for col in 0..steps {
                let s = (col as f64 + 0.5) / steps as f64;
                let r = Rect::from_origin_size(
                    Point::new(sv.x0 + col as f64 * cell, sv.y0 + row as f64 * cell),
                    Size::new(cell + 0.5, cell + 0.5),
                );
                cx.fill_rect(r, hsv_to_rgb(self.hue, s, v));
            }
        }
        cx.stroke_rect(sv, theme.colors.hairline, 1.0);

        // Crosshair indicator
        let cx_x = sv.x0 + self.sat * sv.width();
        let cx_y = sv.y0 + (1.0 - self.val) * sv.height();
        let knob =
            Rect::from_origin_size(Point::new(cx_x - 5.0, cx_y - 5.0), Size::new(10.0, 10.0));
        cx.stroke_rounded_rect(RoundedRect::from_rect(knob, 5.0), Color::WHITE, 2.0);
        cx.stroke_rounded_rect(
            RoundedRect::from_rect(knob.inflate(1.0, 1.0), 6.0),
            Color::BLACK,
            1.0,
        );

        // Hue rainbow strip (24 steps)
        let hue_r = Self::hue_rect(bounds);
        let h_steps = 24usize;
        let hw = hue_r.width() / h_steps as f64;
        for i in 0..h_steps {
            let h = (i as f64 / h_steps as f64) * 360.0;
            let seg = Rect::from_origin_size(
                Point::new(hue_r.x0 + i as f64 * hw, hue_r.y0),
                Size::new(hw + 0.5, hue_r.height()),
            );
            cx.fill_rect(seg, hsv_to_rgb(h, 1.0, 1.0));
        }
        cx.stroke_rect(hue_r, theme.colors.hairline, 1.0);
        let hx = hue_r.x0 + (self.hue / 360.0).clamp(0.0, 1.0) * hue_r.width();
        cx.fill_rect(
            Rect::new(hx - 2.0, hue_r.y0 - 1.0, hx + 2.0, hue_r.y1 + 1.0),
            Color::WHITE,
        );
        cx.stroke_rect(
            Rect::new(hx - 2.0, hue_r.y0 - 1.0, hx + 2.0, hue_r.y1 + 1.0),
            Color::BLACK,
            1.0,
        );

        // Preset swatches
        let py = Self::presets_y(bounds);
        let sw = (Self::SV_SIZE - 7.0 * 4.0) / 8.0;
        for (i, &c) in PRESETS.iter().enumerate() {
            let sr = Rect::from_origin_size(
                Point::new(bounds.x0 + Self::PAD + i as f64 * (sw + 4.0), py),
                Size::new(sw, Self::SWATCH_H),
            );
            cx.fill_rounded_rect(RoundedRect::from_rect(sr, 4.0), c);
            cx.stroke_rounded_rect(RoundedRect::from_rect(sr, 4.0), theme.colors.hairline, 1.0);
        }
    }

    fn claims_touch_drag(&self, pos: Point, _dx: f64, _dy: f64, bounds: Rect) -> bool {
        Self::sv_rect(bounds).contains(pos) || Self::hue_rect(bounds).contains(pos)
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        _state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if Self::sv_rect(bounds).contains(pos) {
                    self.drag_mode = DragMode::Sv;
                    self.update_sv(bounds, pos);
                    cx.request_paint();
                    return Propagation::Stop;
                }
                if Self::hue_rect(bounds).contains(pos) {
                    self.drag_mode = DragMode::Hue;
                    self.update_hue(bounds, pos);
                    cx.request_paint();
                    return Propagation::Stop;
                }
                let py = Self::presets_y(bounds);
                if pos.y >= py && pos.y <= py + Self::SWATCH_H {
                    let sw = (Self::SV_SIZE - 7.0 * 4.0) / 8.0;
                    for (i, &c) in PRESETS.iter().enumerate() {
                        let x0 = bounds.x0 + Self::PAD + i as f64 * (sw + 4.0);
                        if pos.x >= x0 && pos.x <= x0 + sw {
                            let (h, s, v) = rgb_to_hsv(c);
                            self.hue = h;
                            self.sat = s;
                            self.val = v;
                            self.color.set(c);
                            cx.request_paint();
                            return Propagation::Stop;
                        }
                    }
                }
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } => match self.drag_mode {
                DragMode::Sv => {
                    self.update_sv(bounds, pos);
                    cx.request_paint();
                    Propagation::Stop
                }
                DragMode::Hue => {
                    self.update_hue(bounds, pos);
                    cx.request_paint();
                    Propagation::Stop
                }
                DragMode::None => Propagation::Stop,
            },
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } => {
                self.drag_mode = DragMode::None;
                Propagation::Stop
            }
            Event::PointerCancel => {
                self.drag_mode = DragMode::None;
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}
