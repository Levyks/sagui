//! An equalizer: a control of our own, drawn and dragged, next to ordinary
//! ones that share its state.
use sagui::{icons, prelude::*, widget_prelude::*};

/// Frequency in Hz, gain in dB and width of one band.
#[derive(Clone, Copy, PartialEq)]
struct Band {
    hz: f64,
    gain: f64,
    width: f64,
}

const fn band(hz: f64, gain: f64) -> Band {
    Band { hz, gain, width: 1.0 }
}

const PRESETS: [(&str, [Band; 5]); 4] = [
    (
        "Flat",
        [
            band(60.0, 0.0),
            band(250.0, 0.0),
            band(1000.0, 0.0),
            band(4000.0, 0.0),
            band(12000.0, 0.0),
        ],
    ),
    (
        "Warm",
        [
            band(80.0, 5.0),
            band(240.0, 2.5),
            band(900.0, -1.5),
            band(3500.0, -3.0),
            band(11000.0, -5.0),
        ],
    ),
    (
        "Voice",
        [
            band(70.0, -9.0),
            band(220.0, -2.0),
            band(1400.0, 3.0),
            band(3800.0, 5.0),
            band(12000.0, -2.0),
        ],
    ),
    (
        "Late night",
        [
            band(55.0, 7.0),
            band(180.0, 3.0),
            band(1000.0, -2.0),
            band(5000.0, 1.0),
            band(13000.0, 4.0),
        ],
    ),
];

pub fn view() -> impl View {
    let bands = signal(PRESETS[1].1.to_vec());
    let active = signal(0usize);
    let preset = signal(Some("Warm"));
    let on = signal(true);

    let edit = move |change: &dyn Fn(&mut Band)| {
        bands.update(|bands| change(&mut bands[active.get()]));
        preset.set(None);
    };
    let of = move |read: fn(&Band) -> f64, write: fn(&mut Band, f64)| {
        Binding::new(
            move || bands.with(|b| read(&b[active.get()])),
            move |value| edit(&move |band| write(band, value)),
        )
    };

    responsive(move |size| {
        col![
            row![
                text("Equalizer").heading(),
                spacer(),
                select_of(signal(PRESETS.map(|(name, _)| name).to_vec()))
                    .selected(preset)
                    .placeholder("Custom")
                    .accessible_label("Preset")
                    .on_change(move |name| {
                        if let Some((_, found)) =
                            PRESETS.iter().find(|(n, _)| Some(*n) == name)
                        {
                            bands.set(found.to_vec());
                        }
                    })
                    .width(106),
                icon_button(icons::UNDO, "Reset to flat").on_click(move || {
                    bands.set(PRESETS[0].1.to_vec());
                    preset.set(Some("Flat"));
                }),
                toggle_switch("On", on),
            ]
            .gap(8)
            .align(Alignment::Center),
            Curve { bands, active, preset, on }.flex(1),
            uniform_grid((
                knob(
                    "Frequency",
                    of(|b| b.hz.log10(), |b, v| b.hz = 10f64.powf(v)),
                    1.3,
                    4.3,
                    |v| hz(10f64.powf(v))
                ),
                knob(
                    "Gain",
                    of(|b| b.gain, |b, v| b.gain = v),
                    -12.0,
                    12.0,
                    |v| format!("{v:+.1} dB")
                ),
                knob(
                    "Width",
                    of(|b| b.width, |b, v| b.width = v),
                    0.3,
                    3.0,
                    |v| format!("{v:.1} oct")
                ),
            ))
            .columns(move || if size.get().width < 560.0 { 1 } else { 3 })
            .gap(16)
            .enabled(on),
        ]
        .gap(16)
        .padding(20)
    })
}

fn knob(
    name: &'static str,
    value: Binding<f64>,
    min: f64,
    max: f64,
    show: fn(f64) -> String,
) -> impl View {
    let read = value.clone();
    col![
        row![text(name), spacer(), text(move || show(read.get())).muted()],
        slider(value, min, max)
            .step((max - min) / 200.0)
            .accessible_label(name)
            .fill_width(),
    ]
    .gap(6)
    .stretch()
    .flex(1)
}

fn hz(value: f64) -> String {
    if value < 1000.0 {
        format!("{value:.0} Hz")
    } else {
        format!("{:.1} kHz", value / 1000.0)
    }
}

/// The curve and its handles.
struct Curve {
    bands: Signal<Vec<Band>>,
    active: Signal<usize>,
    preset: Signal<Option<&'static str>>,
    on: Signal<bool>,
}

const LOW: f64 = 1.3; // 20 Hz, as a power of ten
const HIGH: f64 = 4.3; // 20 kHz
const LOUD: f64 = 15.0;

impl Curve {
    fn at(area: Rect, band: &Band) -> Point {
        Point::new(
            area.x0 + (band.hz.log10() - LOW) / (HIGH - LOW) * area.width(),
            area.center().y - band.gain / LOUD * area.height() / 2.0,
        )
    }

    fn drag(&self, area: Rect, pos: Point) {
        let hz = LOW + ((pos.x - area.x0) / area.width()).clamp(0.0, 1.0) * (HIGH - LOW);
        let gain = (area.center().y - pos.y) / area.height() * 2.0 * LOUD;
        self.bands.update(|bands| {
            let band = &mut bands[self.active.get_untracked()];
            band.hz = 10f64.powf(hz);
            band.gain = gain.clamp(-12.0, 12.0);
        });
        self.preset.set(None);
    }
}

impl View for Curve {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, Default::default())
    }
}

impl Widget for Curve {
    fn measure(
        &mut self,
        _: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        room: BoxConstraints,
    ) -> Size {
        room.constrain(Size::new(room.max.width, 260.0))
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    // A finger that moves sideways, or starts on a point, drags it. Any other scrolls
    // the page.
    fn claims_touch_drag(&self, pos: Point, dx: f64, dy: f64, area: Rect) -> bool {
        let on_a_point =
            self.bands.with_untracked(|b| b.iter().any(|b| Self::at(area, b).distance(pos) < 32.0));
        on_a_point || dx.abs() > dy.abs()
    }

    // Signals read here repaint the curve when they change.
    fn paint(&self, cx: &mut PaintCx<'_>, area: Rect, _: NodeFlags) {
        let colors = cx.theme().colors;
        let on = self.on.get();
        cx.fill_rounded_rect(RoundedRect::from_rect(area, 9.0), colors.surface);
        for (hz, name) in [(100.0, "100"), (1000.0, "1k"), (10000.0, "10k")] {
            let x = Self::at(area, &Band { hz, gain: 0.0, width: 1.0 }).x;
            cx.draw_line(
                Point::new(x, area.y0),
                Point::new(x, area.y1),
                colors.hairline,
                1.0,
            );
            cx.draw_text(name, Point::new(x + 6.0, area.y1 - 20.0), 11.0, colors.muted);
        }
        for gain in [-10.0, 0.0, 10.0] {
            let y = Self::at(area, &Band { hz: 100.0, gain, width: 1.0 }).y;
            cx.draw_line(
                Point::new(area.x0, y),
                Point::new(area.x1, y),
                colors.hairline,
                1.0,
            );
            cx.draw_text(
                if gain == 0.0 { "0".to_owned() } else { format!("{gain:+.0}") },
                Point::new(area.x0 + 8.0, y - 16.0),
                11.0,
                colors.muted,
            );
        }

        let bands = self.bands.get();
        let middle = area.center().y;
        let mut line = PathGeometry::new();
        let mut fill = PathGeometry::new().move_to(Point::new(area.x0, middle));
        let steps = 96;
        for i in 0..=steps {
            let x = f64::from(i) / f64::from(steps);
            let at = LOW + x * (HIGH - LOW);
            let gain: f64 = bands
                .iter()
                .map(|b| {
                    b.gain
                        * (-((at - b.hz.log10()) / (b.width * 0.22)).powi(2) / 2.0).exp()
                })
                .sum();
            let point = Point::new(
                area.x0 + x * area.width(),
                middle - gain.clamp(-LOUD, LOUD) / LOUD * area.height() / 2.0,
            );
            line = if i == 0 { line.move_to(point) } else { line.line_to(point) };
            fill = fill.line_to(point);
        }
        fill = fill.line_to(Point::new(area.x1, middle)).close();
        let ink = if on { colors.accent } else { colors.disabled_text };
        cx.fill_path(fill, ink.with_alpha(if on { 38 } else { 16 }));
        cx.stroke_path(line, ink, StrokeStyle::solid(2.0));

        for (i, band) in bands.iter().enumerate() {
            let at = Self::at(area, band);
            let picked = i == self.active.get();
            cx.fill_circle(
                at,
                if picked { 9.0 } else { 7.0 },
                if picked { ink } else { colors.surface },
            );
            cx.stroke_circle(at, if picked { 9.0 } else { 7.0 }, ink, 2.0);
        }
        cx.stroke_rounded_rect(RoundedRect::from_rect(area, 9.0), colors.hairline, 1.0);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        area: Rect,
        state: NodeFlags,
    ) -> Propagation {
        match *event {
            Event::PointerDown { pos, button: MouseButton::Left, .. } => {
                let near = self.bands.with(|bands| {
                    let far = |b: &Band| Self::at(area, b).distance(pos);
                    (0..bands.len())
                        .min_by(|a, b| far(&bands[*a]).total_cmp(&far(&bands[*b])))
                });
                self.active.set(near.unwrap_or(0));
                self.drag(area, pos);
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerMove { pos, .. } if state.contains(NodeFlags::PRESSED) => {
                self.drag(area, pos);
                Propagation::Stop
            }
            Event::KeyDown { key, .. } => {
                let (x, y) = match key {
                    Key::Left => (-8.0, 0.0),
                    Key::Right => (8.0, 0.0),
                    Key::Up => (0.0, -4.0),
                    Key::Down => (0.0, 4.0),
                    _ => return Propagation::Continue,
                };
                let at =
                    self.bands.with(|b| Self::at(area, &b[self.active.get_untracked()]));
                self.drag(area, Point::new(at.x + x, at.y + y));
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}
