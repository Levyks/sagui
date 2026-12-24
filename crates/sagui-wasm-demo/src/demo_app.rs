//! Realistic production-style desktop app demo + interactive `AnimatedValue` easing showcase.

use rustc_hash::FxHashSet;
use sagui::prelude::*;
use sagui_core::animation::{AnimatedValue, Easing};
use sagui_core::geometry::{BoxConstraints, RoundedRect};
use sagui_core::id::SignalId;
use sagui_core::reactive;
use sagui_core::render::PaintCx;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, Widget};
use smallvec::SmallVec;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Interactive Easing Comparison Widget (uses AnimatedValue + Easing + tick)
// ---------------------------------------------------------------------------

pub struct EasingDemo {
    target: RwSignal<f64>,
}

pub fn easing_demo(target: RwSignal<f64>) -> EasingDemo {
    EasingDemo { target }
}

struct EasingDemoWidget {
    target: RwSignal<f64>,
    cached_target: f64,
    linear: AnimatedValue,
    ease_out: AnimatedValue,
    ease_in_out: AnimatedValue,
}

impl View for EasingDemo {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let init = self.target.get();
        tree.insert_widget(
            EasingDemoWidget {
                target: self.target,
                cached_target: init,
                linear: AnimatedValue::new(init, Duration::from_millis(700), Easing::Linear),
                ease_out: AnimatedValue::new(
                    init,
                    Duration::from_millis(700),
                    Easing::EaseOutCubic,
                ),
                ease_in_out: AnimatedValue::new(
                    init,
                    Duration::from_millis(700),
                    Easing::EaseInOutCubic,
                ),
            },
            SmallVec::new(),
        )
    }
}

impl Widget for EasingDemoWidget {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.target.get());
        let changed = (next - self.cached_target).abs() > f64::EPSILON;
        if changed {
            self.cached_target = next;
            self.linear.animate_to(next);
            self.ease_out.animate_to(next);
            self.ease_in_out.animate_to(next);
        }
        (changed, deps)
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        let a = self.linear.tick(now);
        let b = self.ease_out.tick(now);
        let c = self.ease_in_out.tick(now);
        let active =
            self.linear.is_active() || self.ease_out.is_active() || self.ease_in_out.is_active();
        (a || b || c, active)
    }

    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        Size::new(constraints.max.width.min(540.0), 132.0)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        let theme = *cx.theme();
        let rows = [
            ("Linear", self.linear.value(), Color::rgb(14, 165, 233)),
            ("EaseOutCubic", self.ease_out.value(), theme.colors.accent),
            (
                "EaseInOutCubic",
                self.ease_in_out.value(),
                Color::rgb(16, 185, 129),
            ),
        ];

        let label_w = 122.0;
        let track_x0 = bounds.x0 + label_w;
        let track_w = (bounds.width() - label_w - 24.0).max(80.0);

        for (i, (name, val, col)) in rows.iter().enumerate() {
            let y = bounds.y0 + 12.0 + i as f64 * 40.0;
            cx.draw_text(
                *name,
                Point::new(bounds.x0, y + 2.0),
                13.0,
                theme.colors.text,
            );

            let track = Rect::new(track_x0, y + 6.0, track_x0 + track_w, y + 14.0);
            cx.fill_rounded_rect(RoundedRect::from_rect(track, 4.0), theme.colors.track);

            let fill_w = (track_w * val.clamp(0.0, 1.0)).max(0.0);
            if fill_w > 1.0 {
                let fill = Rect::new(track_x0, y + 6.0, track_x0 + fill_w, y + 14.0);
                cx.fill_rounded_rect(RoundedRect::from_rect(fill, 4.0), *col);
            }

            let knob_x = track_x0 + fill_w;
            cx.fill_circle(Point::new(knob_x, y + 10.0), 8.0, *col);
            cx.stroke_circle(Point::new(knob_x, y + 10.0), 8.0, theme.colors.surface, 2.0);
        }
    }
}

pub fn build_animations_showcase() -> impl View {
    let target = RwSignal::new(0.15f64);
    let sw = RwSignal::new(false);
    let dummy_prog = RwSignal::new(0.0f64);

    vstack((
        label("Animations — Clock-Driven Easing (AnimatedValue + Widget::tick)")
            .font_size(12.5)
            .muted(),
        hseparator(),
        hstack((
            button("Toggle Motion (0% <-> 100%)").on_click(move || {
                target.update(|v| *v = if *v > 0.5 { 0.05 } else { 1.0 });
            }),
            toggle_switch("Smooth Knob", sw),
            progress_ring().size(24.0),
        ))
        .spacing(14.0)
        .align(Alignment::Center),
        easing_demo(target),
        hstack((
            label("Indeterminate bar:").font_size(12.5).muted(),
            progress_bar(dummy_prog).width(240.0).indeterminate(true),
        ))
        .spacing(10.0)
        .align(Alignment::Center),
    ))
    .spacing(10.0)
    .padding(Insets::uniform(20.0))
}

// ---------------------------------------------------------------------------
// Full Production App Demo (Service Deployment Studio)
// ---------------------------------------------------------------------------

pub fn build_full_app_demo() -> impl View {
    let nav_page = RwSignal::new(0usize);
    let toast_msg = toasts();
    let deploying = RwSignal::new(false);
    let deploy_prog = RwSignal::new(100.0f64);

    // Form signals
    let svc_name = RwSignal::new("billing-api".to_owned());
    let api_token = RwSignal::new("sk_live_9f8a7b6c".to_owned());
    let env = RwSignal::new(Some("Production".to_owned()));
    let release_date = RwSignal::new(SimpleDate::new(2026, 12, 15));
    let replicas = RwSignal::new(4.0f64);
    let cpu_pct = RwSignal::new(65.0f64);
    let zero_downtime = RwSignal::new(true);
    let autoscale = RwSignal::new(true);
    let tag_color = RwSignal::new(Color::rgb(224, 90, 43));

    // Services table signals
    let svc_sel = RwSignal::new(Some("billing-api".to_owned()));
    let svc_rows: RwSignal<Vec<Vec<String>>> = RwSignal::new(vec![
        vec![
            "billing-api".into(),
            "Production".into(),
            "4/4".into(),
            "12 ms".into(),
        ],
        vec![
            "auth-gateway".into(),
            "Production".into(),
            "6/6".into(),
            "8 ms".into(),
        ],
        vec![
            "worker-events".into(),
            "Staging".into(),
            "2/2".into(),
            "24 ms".into(),
        ],
        vec![
            "search-indexer".into(),
            "Production".into(),
            "3/3".into(),
            "19 ms".into(),
        ],
        vec![
            "analytics-etl".into(),
            "Canary".into(),
            "1/1".into(),
            "41 ms".into(),
        ],
    ]);

    let anim_target = RwSignal::new(0.25f64);

    let top_menu = menu_bar(vec![
        (
            "File",
            vec![
                MenuItem::action("New Service", move |_| {
                    svc_name.set("new-service".into());
                    toast_msg.show("Created new service draft");
                }),
                MenuItem::action("Trigger Rollout", move |_| {
                    deploying.set(true);
                    toast_msg.show(format!("Deploying {}...", svc_name.get()));
                }),
                MenuItem::separator(),
                MenuItem::action("Warn", move |_| {
                    toast_msg.warning("Disk almost full");
                }),
            ],
        ),
        (
            "View",
            vec![
                MenuItem::action("Deploy Form", move |_| nav_page.set(0)),
                MenuItem::action("Cluster Services", move |_| nav_page.set(1)),
                MenuItem::action("Motion & Easing", move |_| nav_page.set(2)),
            ],
        ),
    ]);

    let top_toolbar = tool_bar((
        button("Deploy Now").on_click(move || {
            let next = !deploying.get();
            deploying.set(next);
            toast_msg.show(if next {
                format!(
                    "Rolling out {} ({:.0} replicas)...",
                    svc_name.get(),
                    replicas.get()
                )
            } else {
                format!("{} rollout completed.", svc_name.get())
            });
        }),
        vseparator(),
        toggle_button("Rollout Active", deploying),
        vseparator(),
        drop_down_button(
            "Export",
            vec![
                MenuItem::action("Export YAML Manifest", move |_| {
                    toast_msg.show("Exported service.yaml");
                }),
                MenuItem::action("Copy CLI Command", move |_| {
                    toast_msg.show("Copied deploy command");
                }),
            ],
        ),
    ));

    // Page 1: Realistic Deployment Form
    let form_page = scroll_viewer(
        vstack((
            label("Service Deployment Configuration")
                .font_size(16.0)
                .bold(),
            label("Configure runtime parameters, scaling limits, and rollout policy.")
                .font_size(12.5)
                .muted(),
            group_box(
                "Identity & Environment",
                vstack((
                    hstack((
                        vstack((
                            label("Service Name").font_size(12.0).muted(),
                            text_box(svc_name)
                                .placeholder("e.g. billing-api")
                                .width(210.0),
                        ))
                        .spacing(4.0),
                        vstack((
                            label("Deploy Secret").font_size(12.0).muted(),
                            password_box(api_token).placeholder("Token").width(210.0),
                        ))
                        .spacing(4.0),
                    ))
                    .spacing(14.0),
                    hstack((
                        vstack((
                            label("Environment").font_size(12.0).muted(),
                            select_of(RwSignal::new(vec![
                                "Development".to_owned(),
                                "Production".to_owned(),
                                "Staging".to_owned(),
                                "Canary".to_owned(),
                            ]))
                            .selected(env)
                            .width(170.0),
                        ))
                        .spacing(4.0),
                        vstack((
                            label("Release Window").font_size(12.0).muted(),
                            date_picker(release_date).width(150.0),
                        ))
                        .spacing(4.0),
                        vstack((
                            label("Badge Color").font_size(12.0).muted(),
                            color_picker(tag_color),
                        ))
                        .spacing(4.0),
                    ))
                    .spacing(14.0),
                ))
                .spacing(10.0),
            ),
            group_box(
                "Scaling & Rollout",
                vstack((
                    hstack((
                        vstack((
                            label("Replicas").font_size(12.0).muted(),
                            numeric_up_down(replicas)
                                .range(1.0, 32.0)
                                .step(1.0)
                                .width(110.0),
                        ))
                        .spacing(4.0),
                        vstack((
                            label(move || format!("CPU Quota: {:.0}%", cpu_pct.get()))
                                .font_size(12.0)
                                .muted(),
                            slider(cpu_pct, 10.0, 100.0).width(220.0),
                        ))
                        .spacing(4.0),
                    ))
                    .spacing(16.0)
                    .align(Alignment::Center),
                    hstack((
                        checkbox("Zero-downtime blue/green", zero_downtime),
                        toggle_switch("Auto-scale", autoscale),
                    ))
                    .spacing(18.0)
                    .align(Alignment::Center),
                    hstack((
                        label(move || {
                            if deploying.get() {
                                "Rollout in progress...".to_owned()
                            } else {
                                "Cluster ready".to_owned()
                            }
                        })
                        .font_size(12.5)
                        .muted(),
                        progress_bar(deploy_prog)
                            .width(220.0)
                            .indeterminate_signal(deploying),
                        progress_ring().size(20.0).active(deploying),
                    ))
                    .spacing(10.0)
                    .align(Alignment::Center),
                ))
                .spacing(10.0),
            ),
        ))
        .spacing(12.0)
        .padding(Insets::uniform(12.0)),
    );

    // Page 2: Cluster Services & Telemetry
    let services_page = scroll_viewer(
        vstack((
            label("Active Cluster Services").font_size(16.0).bold(),
            table(svc_rows, |row| row[0].clone())
                .columns([
                    Column::text("Service", |row: &Vec<String>| &row[0]).width(160),
                    Column::text("Env", |row: &Vec<String>| &row[1]).width(110),
                    Column::text("Pods", |row: &Vec<String>| &row[2]).width(75),
                    Column::text("P95", |row: &Vec<String>| &row[3]).width(85),
                ])
                .selected(svc_sel)
                .size(560.0, 170.0),
            group_box(
                "Request Latency Trend (Custom 2D Canvas)",
                custom_paint(530.0, 100.0, |cx, bounds| {
                    let theme = *cx.theme();
                    let samples = [
                        0.42, 0.38, 0.55, 0.48, 0.30, 0.35, 0.62, 0.51, 0.28, 0.33, 0.25,
                    ];
                    let step_x = (bounds.width() - 24.0) / (samples.len() - 1) as f64;
                    // Grid lines
                    for i in 0..3 {
                        let gy = bounds.y0 + 16.0 + i as f64 * 32.0;
                        cx.draw_line(
                            Point::new(bounds.x0 + 8.0, gy),
                            Point::new(bounds.x1 - 8.0, gy),
                            theme.colors.hairline,
                            1.0,
                        );
                    }
                    for i in 0..samples.len() - 1 {
                        let p0 = Point::new(
                            bounds.x0 + 12.0 + i as f64 * step_x,
                            bounds.y1 - 12.0 - samples[i] * (bounds.height() - 24.0),
                        );
                        let p1 = Point::new(
                            bounds.x0 + 12.0 + (i + 1) as f64 * step_x,
                            bounds.y1 - 12.0 - samples[i + 1] * (bounds.height() - 24.0),
                        );
                        cx.draw_line(p0, p1, theme.colors.accent, 2.2);
                        cx.fill_circle(p0, 3.2, theme.colors.accent);
                    }
                }),
            ),
        ))
        .spacing(12.0)
        .padding(Insets::uniform(12.0)),
    );

    // Page 3: Motion & Easing Lab
    let motion_page = vstack((
        label("Clock-Driven Animation Curves").font_size(16.0).bold(),
        label("All animations run through UiTree::tick_animations(now) and can be tested deterministically with VirtualClock.")
            .font_size(12.5)
            .muted(),
        button("Animate Curves").on_click(move || {
            anim_target.update(|v| *v = if *v > 0.5 { 0.05 } else { 1.0 });
        }),
        easing_demo(anim_target),
    ))
    .spacing(12.0)
    .padding(Insets::uniform(14.0));

    let nav = navigation_view(
        nav_page,
        vec![
            nav_item("Deploy Form", form_page).icon("D"),
            nav_item("Services", services_page).icon("S"),
            nav_item("Animations", motion_page).icon("A"),
        ],
    )
    .pane_width(145.0);

    toast_host(
        toast_msg,
        dock_panel((vstack((top_menu, top_toolbar)).dock_top(), nav)),
    )
}
