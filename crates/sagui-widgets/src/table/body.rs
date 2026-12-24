//! The rows: how they are painted and what the pointer does with them.
use super::column::Kind;
use super::grid::{At, DETAIL, Hover, Inner, Line, Shown, SlotState, TableWidget, Total};
use super::header::text_x;
use crate::CheckState;
use sagui_core::{
    event::{Event, Modifiers, MouseButton, Propagation},
    geometry::{Point, Rect},
    render::PaintCx,
    style::{FontSpec, FontWeight},
    tree::{Cx, NodeFlags},
};

const SEMIBOLD: FontSpec = FontSpec {
    family: sagui_core::style::FontFamily::System,
    weight: FontWeight::Semibold,
};

pub(crate) fn paint(table: &Inner, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
    let theme = cx.theme();
    let c = theme.colors;
    let frame = crate::chrome::rounded(bounds, theme.container.radius);
    cx.fill_rounded_rect(frame, c.surface);
    cx.stroke_rounded_rect(
        frame,
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            c.focus_ring
        } else {
            c.hairline
        },
        1.,
    );
    let core = &table.core;
    cx.with_clip(core.body, |cx| {
        for shown in &table.frame {
            match core.line(shown.line) {
                Line::Row(row) if shown.token.is_some() => row_line(table, cx, shown, row, state),
                Line::Row(_) | Line::More => placeholder(table, cx, shown),
                Line::Group(group) => group_line(table, cx, shown, group, state),
            }
            if core.row_lines {
                cx.fill_rect(
                    Rect::new(core.body.x0, shown.bottom - 1., core.body.x1, shown.bottom),
                    c.hairline,
                );
            }
        }
        if let Some((slot, text)) = table.slot_text() {
            let look = core.look;
            let (measured, width) = core.slot_widths;
            let mut y = core.body.center().y - look.line * 0.5;
            let retry = matches!(slot, SlotState::Failed(_));
            if retry {
                y -= look.line * 0.5;
            }
            let color = if retry { c.danger } else { c.muted };
            let center = core.body.center().x;
            cx.draw_text(
                text,
                Point::new(center - measured * 0.5, y),
                look.font,
                color,
            );
            if retry {
                cx.draw_text(
                    core.words.retry.clone(),
                    Point::new(center - width * 0.5, y + look.line),
                    look.font,
                    c.accent_ink,
                );
            }
        }
    });
    footer(table, cx);
}

fn row_line(table: &Inner, cx: &mut PaintCx<'_>, shown: &Shown, row: usize, state: NodeFlags) {
    let theme = cx.theme();
    let (c, look) = (theme.colors, table.core.look);
    let core = &table.core;
    let focused = state.contains(NodeFlags::FOCUSED);
    let area = Rect::new(core.body.x0, shown.y0 + 1., core.body.x1, shown.y1 - 1.);
    let selected = table.model.selected(row);
    let enabled = table.model.enabled(row);
    let hovered = enabled && core.hover == Hover::Line(shown.line);
    crate::chrome::row(cx, area, focused, selected, hovered);
    for &column in &core.shown {
        let spec = &core.specs[column];
        let (Some((x0, x1)), (z0, z1)) = (core.span(column), core.zone(column)) else {
            continue;
        };
        if x1 <= z0 || x0 >= z1 {
            continue;
        }
        let clip = Rect::new(x0.max(z0), shown.y0, x1.min(z1), shown.y1);
        let center = Point::new((x0 + x1) * 0.5, (shown.y0 + shown.y1) * 0.5);
        match spec.kind {
            Kind::Check => cx.with_clip(clip, |cx| {
                let check = if selected {
                    CheckState::Checked
                } else {
                    CheckState::Unchecked
                };
                let disabled = !enabled || state.contains(NodeFlags::DISABLED);
                crate::chrome::check_box(cx, center, check, disabled, hovered);
            }),
            Kind::Expander => cx.with_clip(clip, |cx| {
                let open = shown.token.is_some_and(|t| core.expanded.contains(&t));
                crate::icons::disclosure(cx, center, open, c.muted);
            }),
            Kind::Data => {}
        }
    }
    let color = if enabled && !state.contains(NodeFlags::DISABLED) {
        c.text
    } else {
        c.disabled_text
    };
    for (column, fitted) in &shown.cells {
        let (Some((x0, x1)), (z0, z1)) = (core.span(*column), core.zone(*column)) else {
            continue;
        };
        let align = core.specs[*column].align;
        cx.with_clip(
            Rect::new(x0.max(z0), shown.y0, x1.min(z1), shown.y1),
            |cx| {
                // The same place a label in the cell would draw it.
                let block = fitted.lines.len().saturating_sub(1) as f64 * look.line + look.text;
                let top = shown.y0 + (shown.y1 - shown.y0 - block) * 0.5;
                for (i, (text, width)) in fitted.lines.iter().enumerate() {
                    cx.draw_text(
                        text.clone(),
                        Point::new(
                            text_x(align, x0, x1, look.pad, *width),
                            top + i as f64 * look.line,
                        ),
                        look.font,
                        color,
                    );
                }
            },
        );
    }
    if core.cursor_is(shown.token) && state.contains(NodeFlags::FOCUS_VISIBLE)
        || core.cell_navigation && focused && core.cursor_is(shown.token)
    {
        let width = f64::from(theme.button.focus_width);
        let ring = if core.cell_navigation {
            core.span(core.column).map(|(x0, x1)| {
                let (z0, z1) = core.zone(core.column);
                Rect::new(x0.max(z0), shown.y0, x1.min(z1), shown.y1)
            })
        } else {
            Some(area)
        };
        if let Some(ring) = ring {
            cx.stroke_rounded_rect(
                crate::chrome::rounded(ring.inset(-width * 0.5), theme.row.radius),
                c.focus_ring,
                width,
            );
        }
    }
    if shown.bottom > shown.y1 {
        cx.fill_rect(
            Rect::new(core.body.x0, shown.bottom - 1., core.body.x1, shown.bottom),
            c.hairline,
        );
    }
}

/// Bars where the text of a row still on its way will be.
fn placeholder(table: &Inner, cx: &mut PaintCx<'_>, shown: &Shown) {
    let theme = cx.theme();
    let core = &table.core;
    let look = core.look;
    let height = look.font * 0.6;
    let y = (shown.y0 + shown.y1 - height) * 0.5;
    for &column in &core.shown {
        let (Some((x0, x1)), (z0, z1)) = (core.span(column), core.zone(column)) else {
            continue;
        };
        if core.specs[column].kind != Kind::Data || x1 <= z0 || x0 >= z1 {
            continue;
        }
        // Uneven lengths, the same each time the row is drawn.
        let part = 0.35 + ((shown.line * 7 + column * 3) % 5) as f64 * 0.1;
        let width = (x1 - x0 - 2. * look.pad).max(0.) * part;
        let x = text_x(core.specs[column].align, x0, x1, look.pad, width);
        cx.with_clip(
            Rect::new(x0.max(z0), shown.y0, x1.min(z1), shown.y1),
            |cx| {
                cx.fill_rounded_rect(
                    crate::chrome::rounded(
                        Rect::new(x, y, x + width, y + height),
                        theme.row.radius,
                    ),
                    theme.colors.hover,
                );
            },
        );
    }
}

fn group_line(table: &Inner, cx: &mut PaintCx<'_>, shown: &Shown, group: usize, state: NodeFlags) {
    let theme = cx.theme();
    let (c, core) = (theme.colors, &table.core);
    let look = core.look;
    let area = Rect::new(core.body.x0, shown.y0 + 1., core.body.x1, shown.y1 - 1.);
    let name = &core.groups[group].1;
    let current = matches!(&core.cursor, Some(At::Group(g)) if g == name);
    let focused = state.contains(NodeFlags::FOCUSED);
    cx.fill_rounded_rect(
        crate::chrome::rounded(area, theme.row.radius),
        if core.hover == Hover::Line(shown.line) {
            c.hover
        } else {
            c.window
        },
    );
    if current && focused {
        let width = f64::from(theme.button.focus_width);
        cx.stroke_rounded_rect(
            crate::chrome::rounded(area.inset(-width * 0.5), theme.row.radius),
            c.focus_ring,
            width,
        );
    }
    let middle = (shown.y0 + shown.y1) * 0.5;
    let x = core.body.x0 + look.pad;
    crate::icons::disclosure(
        cx,
        Point::new(x + look.check * 0.5, middle),
        !core.collapsed.contains(name),
        c.muted,
    );
    let count = core.group_rows(group).len();
    cx.draw_text_styled(
        format!("{name}  ({count})"),
        Point::new(x + look.check + look.pad, middle - look.line * 0.5),
        look.font,
        SEMIBOLD,
        c.text,
    );
    if let Some(totals) = core.group_footers.get(group) {
        aggregates(table, cx, totals, shown.y0, shown.y1);
    }
}

/// The footer texts of some rows, under their columns.
fn aggregates(table: &Inner, cx: &mut PaintCx<'_>, texts: &[Total], y0: f64, y1: f64) {
    let theme = cx.theme();
    let (c, core) = (theme.colors, &table.core);
    let look = core.look;
    for &column in &core.shown {
        let Some(Some((text, width))) = texts.get(column) else {
            continue;
        };
        let (Some((x0, x1)), (z0, z1)) = (core.span(column), core.zone(column)) else {
            continue;
        };
        if x1 <= z0 || x0 >= z1 {
            continue;
        }
        cx.with_clip(Rect::new(x0.max(z0), y0, x1.min(z1), y1), |cx| {
            cx.draw_text_styled(
                text.clone(),
                Point::new(
                    text_x(core.specs[column].align, x0, x1, look.pad, *width),
                    (y0 + y1 - look.line) * 0.5,
                ),
                look.font,
                SEMIBOLD,
                c.text,
            );
        });
    }
}

fn footer(table: &Inner, cx: &mut PaintCx<'_>) {
    let core = &table.core;
    if !core.has_footer || core.footer.height() <= 0. {
        return;
    }
    let hairline = cx.theme().colors.hairline;
    cx.fill_rect(
        Rect::new(
            core.bounds.x0 + 1.,
            core.footer.y0,
            core.bounds.x1 - 1.,
            core.footer.y0 + 1.,
        ),
        hairline,
    );
    // There is nothing to add up yet.
    if core.rows == 0 {
        return;
    }
    cx.with_clip(core.footer, |cx| {
        aggregates(table, cx, &core.footers, core.footer.y0, core.footer.y1);
    });
}

/// What goes over the cells: edges of pinned columns, a failed page and the
/// scrollbars.
pub(crate) fn paint_overlay(table: &Inner, cx: &mut PaintCx<'_>, _state: NodeFlags) {
    let theme = cx.theme();
    let (c, core) = (theme.colors, &table.core);
    let columns = &core.columns;
    let edge = |cx: &mut PaintCx<'_>, x: f64| {
        cx.fill_rect(
            Rect::new(x, core.header.y0, x + 1., core.footer.y1),
            c.hairline,
        );
    };
    if columns.left > 0. && columns.max_scroll() > 0.5 {
        edge(cx, core.body.x0 + columns.left);
    }
    if columns.right > 0. && columns.max_scroll() > 0.5 {
        edge(cx, core.body.x1 - columns.right - 1.);
    }
    if let Some(strip) = core.failure_strip() {
        let look = core.look;
        cx.fill_rect(strip, c.danger_soft);
        let message = core.failure().unwrap_or_default();
        cx.with_clip(strip, |cx| {
            cx.draw_text(
                format!("{message}  {}", core.words.retry),
                Point::new(strip.x0 + look.pad, strip.center().y - look.line * 0.5),
                look.font,
                c.danger,
            );
        });
    }
    table
        .vbar
        .paint(cx, core.body, core.scroll.y, core.height_of_content());
    table.hbar.paint(
        cx,
        core.body,
        core.scroll.x,
        core.body.width() + columns.max_scroll(),
    );
}

/// Opens or closes the detail of a row.
pub(crate) fn toggle_detail(table: &mut Inner, token: u64) {
    if !table.core.expanded.remove(&token) {
        table.core.expanded.insert(token);
    } else {
        table.core.detail_heights.remove(&token);
        table.mounted.remove(&(token, DETAIL));
    }
}

pub(crate) fn event(widget: &mut TableWidget, cx: &mut Cx<'_>, event: &Event) -> Propagation {
    let table = &mut widget.inner;
    match *event {
        Event::PointerMove { pos, .. } => {
            let hover = table.core.line_at(pos).map_or(Hover::None, Hover::Line);
            if table.core.hover != hover {
                table.core.hover = hover;
                cx.request_paint();
            }
            Propagation::Continue
        }
        Event::PointerLeave => {
            table.core.hover = Hover::None;
            cx.request_paint();
            Propagation::Continue
        }
        Event::PointerDown {
            pos,
            button: MouseButton::Left,
            click_count,
            modifiers,
        } => {
            let core = &table.core;
            if core.failure_strip().is_some_and(|r| r.contains(pos))
                || core.body.contains(pos) && matches!(core.slot(), Some(SlotState::Failed(_)))
            {
                core.state.retry();
                return Propagation::Stop;
            }
            let Some(line) = core.line_at(pos) else {
                return Propagation::Continue;
            };
            let column = core.column_at(pos);
            let in_detail = pos.y
                > core.line_top(line) + core.lines.height(line)
                    - table
                        .model
                        .token(match core.line(line) {
                            Line::Row(row) => row,
                            _ => usize::MAX,
                        })
                        .and_then(|t| core.detail_heights.get(&t).copied())
                        .unwrap_or(0.);
            match core.line(line) {
                Line::Group(group) => {
                    table.core.cursor = Some(At::Group(table.core.groups[group].1.clone()));
                    table.core.toggle_group(group);
                    cx.request_layout();
                }
                Line::Row(row) if !in_detail => {
                    if !table.model.enabled(row) {
                        return Propagation::Stop;
                    }
                    pointer_row(widget, cx, row, column, click_count, modifiers);
                }
                _ => {}
            }
            Propagation::Stop
        }
        _ => Propagation::Continue,
    }
}

fn pointer_row(
    widget: &mut TableWidget,
    cx: &mut Cx<'_>,
    row: usize,
    column: Option<usize>,
    click_count: u8,
    modifiers: Modifiers,
) {
    let table = &mut widget.inner;
    let kind = column.map(|c| table.core.specs[c].kind);
    table.set_cursor_row(row);
    if let Some(column) = column {
        table.core.column = column;
    }
    cx.request_layout();
    let range = modifiers.contains(Modifiers::SHIFT);
    let toggle = modifiers.intersects(Modifiers::CTRL | Modifiers::META);
    match kind {
        Some(Kind::Expander) => {
            if let Some(token) = table.model.token(row) {
                toggle_detail(table, token);
            }
        }
        Some(Kind::Check) if !range => table.model.toggle(row),
        Some(Kind::Check) => table.model.choose(row, true, true),
        _ => {
            table.model.choose(row, toggle, range);
            if click_count == 2 && !range && !toggle {
                let edited = column.is_some_and(|column| {
                    TableWidget::begin(&mut widget.inner, &mut widget.plugins, cx, row, column)
                });
                if !edited {
                    widget.inner.model.activate(row);
                }
            }
        }
    }
}
