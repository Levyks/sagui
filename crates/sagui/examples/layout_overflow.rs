//! A guided tour of sagui's layout & overflow contract.
//!
//! Every panel demonstrates one rule from `crates/sagui/docs/layout-contract.md`.
//! Open the DevTools overlay (top-right checkbox) and resize the window
//! narrower: the overflow counter lights up when content escapes its
//! container without clipping — exactly the situations this tour explains.
//!
//! Run with: cargo run --example layout_overflow

use sagui::prelude::*;

fn main() {
    App::new()
        .title("sagui — Layout & Overflow Contract")
        .size(720.0, 640.0)
        .run(|| {
            let show_devtools = RwSignal::new(true);
            let clip_enabled = RwSignal::new(false);
            let split = RwSignal::new(0.5f64);

            dev_tools_overlay(
                show_devtools,
                scroll_viewer(
                    vstack((
                        label("Layout & Overflow Contract").font_size(20.0).bold(),
                        label(
                            "Resize the window narrower and watch the DevTools \
                             overflow counter. Each section below is one rule.",
                        )
                        .muted(),
                        checkbox("DevTools overlay", show_devtools),
                        // --- Rule: stacks are rigid by design -------------------
                        section(
                            "1. Stacks are rigid — they neither shrink nor wrap",
                            hstack((
                                label("Rigid hstack:"),
                                button("Alpha"),
                                button("Beta"),
                                button("Gamma"),
                                button("Delta — falls off the edge when narrow"),
                            ))
                            .spacing(8.0)
                            .align(Alignment::Center),
                            "A horizontal stack arranges every child at its desired width. \
                             When the window is too narrow, content overflows instead of \
                             shrinking. That overflow is a design error the DevTools \
                             counter makes visible — not something the framework hides.",
                        ),
                        // --- Rule: wrap when you mean it ------------------------
                        section(
                            "2. wrap_panel is the adaptive answer",
                            wrap_panel((
                                button("Alpha"),
                                button("Beta"),
                                button("Gamma"),
                                button("Delta"),
                                button("Epsilon"),
                                button("Zeta — wraps to the next line"),
                            ))
                            .spacing(8.0),
                            "Toolbars, tag rows, and button groups that must survive \
                             narrow widths belong in a wrap_panel. Children flow to the \
                             next line instead of overflowing.",
                        ),
                        // --- Rule: scrolling is explicit ------------------------
                        section(
                            "3. Scrolling is explicit — this whole page is a scroll_viewer",
                            label(
                                "A plain vstack that outgrows the window clips at the \
                                 window edge with no way to reach the content. Document-style \
                                 content must opt into scrolling — exactly like the MewUI \
                                 Gallery. This page would be unreachable at small heights \
                                 without the scroll_viewer wrapping it.",
                            ),
                            "",
                        ),
                        // --- Rule: clipping is opt-in ----------------------------
                        section(
                            "4. clip_to_bounds is opt-in — toggle it and resize",
                            vstack((
                                checkbox("Clip the row below", clip_enabled),
                                hstack((
                                    label("Clippable row:"),
                                    label(
                                        "This text is deliberately long so it overflows \
                                           its container at narrow widths",
                                    )
                                    .font_size(14.0),
                                ))
                                .spacing(8.0)
                                .clip_to_bounds(move || clip_enabled.get()),
                            ))
                            .spacing(6.0),
                            "Containers do not clip by default (same as MewUI panels): \
                             unclipped overflow is visible AND clickable — paint and \
                             hit-testing always agree. Turn clipping on and the overflowed \
                             text becomes both invisible and unclickable.",
                        ),
                        // --- Rule: text can ellipsize ----------------------------
                        section(
                            "5. Labels can opt into ellipsis trimming",
                            label(
                                "A very long piece of text that will be cut off with an \
                                   ellipsis instead of spilling over whatever comes next",
                            )
                            .trimming(TextTrimming::CharacterEllipsis)
                            .max_size(220.0, 60.0),
                            "`.trimming(TextTrimming::CharacterEllipsis)` ends overflowed \
                             text with … — the right choice for single-line labels in \
                             constrained layouts.",
                        ),
                        // --- Rule: splitters need DIP minimums -------------------
                        section(
                            "6. Splitters need absolute minimums, not just ratios",
                            hsplitter(
                                split,
                                card(label("Left pane (min 160 DIP)")),
                                card(label("Right pane (min 160 DIP)")),
                            )
                            .min_first(160.0)
                            .min_second(160.0)
                            .min_size(0.0, 90.0),
                            "A ratio alone produces degenerate tiny panes at small widths. \
                             min_first/min_second clamp the divider at usable sizes — \
                             drag it or shrink the window: the panes stop at 160 DIP.",
                        ),
                    ))
                    .spacing(18.0)
                    .padding(20.0),
                ),
            )
        });
}

fn section(title: &'static str, demo: impl View, explanation: &'static str) -> impl View {
    card(
        vstack((
            label(title).font_size(14.5).bold(),
            demo,
            label(explanation).font_size(12.0).muted(),
        ))
        .spacing(8.0)
        .padding(12.0),
    )
}
