//! The header row: titles, sort marks, the select-all box, resizing and the
//! click that sorts.
use super::column::Kind;
use super::grid::{Core, Fitted, Hover, Inner};
use crate::CheckState;
use crate::engine::Sort;
use sagui_core::{
    color::Color,
    event::{Event, Modifiers, MouseButton, Propagation},
    geometry::{Point, Rect},
    render::PaintCx,
    style::{Alignment, FontSpec, FontWeight},
    tree::{Cx, NodeFlags},
};

/// The visible part of one header cell.
pub(crate) fn cell(core: &Core, column: usize) -> Option<Rect> {
    let (x0, x1) = core.span(column)?;
    let (z0, z1) = core.zone(column);
    let rect = Rect::new(x0.max(z0), core.header.y0, x1.min(z1), core.header.y1);
    (rect.width() > 0.).then_some(rect)
}

pub(crate) fn column_at(core: &Core, p: Point) -> Option<usize> {
    if !core.header.contains(p) {
        return None;
    }
    core.column_at(p)
}

/// The column whose divider is at `p`, and `1` if dragging right widens it.
/// Columns pinned to the right are resized from their left edge.
pub(crate) fn divider_at(core: &Core, p: Point) -> Option<(usize, f64)> {
    if !core.header.contains(p) {
        return None;
    }
    let grip = core.look.grip();
    core.columns.placed.iter().rev().find_map(|placed| {
        let column = placed.column;
        if core.specs[column].kind != Kind::Data || !core.specs[column].resizable {
            return None;
        }
        let (x0, x1) = core.span(column)?;
        let (z0, z1) = core.zone(column);
        let right = placed.zone == super::layout::Zone::Right;
        let edge = if right { x0 } else { x1 };
        (edge >= z0 && edge <= z1 && (p.x - edge).abs() <= grip)
            .then_some((column, if right { -1. } else { 1. }))
    })
}

/// Cycles one column through ascending, descending and unsorted. With
/// `additive` (Shift) the other sorted columns stay.
pub(crate) fn sort(table: &mut Inner, column: usize, additive: bool) {
    let core = &table.core;
    let spec = &core.specs[column];
    if spec.sortable == Some(false) || !table.model.sortable(column, spec.sortable == Some(true)) {
        return;
    }
    let id = core.ids[column].clone();
    let mut sort = core.saved.sort.clone();
    let at = sort.iter().position(|s| s.column == id);
    if !additive {
        let next = match at.map(|at| sort[at].descending) {
            Some(false) if sort.len() == 1 => Some(true),
            Some(true) if sort.len() == 1 => None,
            _ => Some(false),
        };
        sort = next
            .map(|descending| Sort {
                column: id,
                descending,
            })
            .into_iter()
            .collect();
    } else {
        match at {
            Some(at) if sort[at].descending => {
                sort.remove(at);
            }
            Some(at) => sort[at].descending = true,
            None => sort.push(Sort {
                column: id,
                descending: false,
            }),
        }
    }
    core.state.set_sort(sort);
}

/// A click on the box of a check column.
pub(crate) fn toggle_all(table: &mut Inner) {
    if !table.model.multiple() {
        return;
    }
    if table.core.header_check == CheckState::Checked {
        table.model.clear_selection();
    } else {
        table.model.select_all();
    }
}

/// The click or Enter on a header.
pub(crate) fn activate(table: &mut Inner, column: usize, additive: bool) {
    match table.core.specs[column].kind {
        Kind::Check => toggle_all(table),
        Kind::Data => sort(table, column, additive),
        Kind::Expander => {}
    }
}

/// Sets a column's width within its limits.
pub(crate) fn resize(core: &Core, column: usize, width: f64) {
    let (min, max) = core.limits(column);
    core.state
        .set_width(&core.ids[column], width.min(max).max(min).round());
}

pub(crate) fn event(table: &mut Inner, cx: &mut Cx<'_>, event: &Event) -> Option<Propagation> {
    match *event {
        Event::PointerMove { pos, .. } => {
            let core = &mut table.core;
            if let Some((column, origin, width, sign)) = core.resizing {
                resize(core, column, width + (pos.x - origin) * sign);
                return Some(Propagation::Stop);
            }
            let hover = if let Some((column, _)) = divider_at(core, pos) {
                Hover::Divider(column)
            } else {
                Hover::Header(column_at(core, pos)?)
            };
            if core.hover != hover {
                core.hover = hover;
                cx.request_paint();
            }
            Some(Propagation::Continue)
        }
        Event::PointerDown {
            pos,
            button: MouseButton::Left,
            click_count,
            ..
        } if table.core.header.contains(pos) => {
            let core = &mut table.core;
            core.header_cursor = None;
            if let Some((column, sign)) = divider_at(core, pos) {
                if click_count == 2 {
                    core.fit = Some(column);
                    cx.request_layout();
                } else if let Some(placed) = core.columns.find(column) {
                    core.resizing = Some((column, pos.x, placed.width, sign));
                }
            } else {
                core.pressed_header = column_at(core, pos);
            }
            cx.request_paint();
            Some(Propagation::Stop)
        }
        Event::PointerUp {
            pos,
            button: MouseButton::Left,
            modifiers,
        } if table.core.resizing.is_some() || table.core.pressed_header.is_some() => {
            table.core.resizing = None;
            if let Some(column) = table.core.pressed_header.take()
                && column_at(&table.core, pos) == Some(column)
            {
                activate(table, column, modifiers.contains(Modifiers::SHIFT));
                cx.request_layout();
            }
            Some(Propagation::Stop)
        }
        Event::PointerCancel => {
            table.core.resizing = None;
            table.core.pressed_header = None;
            None
        }
        _ => None,
    }
}

/// Where text of `width` starts in a cell.
pub(crate) fn text_x(align: Alignment, x0: f64, x1: f64, pad: f64, width: f64) -> f64 {
    match align {
        Alignment::End => (x1 - pad - width).max(x0 + pad),
        Alignment::Center => x0 + ((x1 - x0 - width) * 0.5).max(0.),
        Alignment::Start | Alignment::Stretch => x0 + pad,
    }
}

fn chevron(cx: &mut PaintCx<'_>, center: Point, size: f64, up: bool, color: Color) {
    let (half, rise) = (size / 4., size / 8. * if up { -1. } else { 1. });
    let tip = Point::new(center.x, center.y + rise);
    for side in [-half, half] {
        cx.draw_line(
            Point::new(center.x + side, center.y - rise),
            tip,
            color,
            size / 10.,
        );
    }
}

fn title(
    core: &Core,
    cx: &mut PaintCx<'_>,
    column: usize,
    fitted: Option<&Fitted>,
    x0: f64,
    x1: f64,
) {
    let theme = cx.theme();
    let (c, look) = (theme.colors, core.look);
    let spec = &core.specs[column];
    let middle = core.header.center().y;
    let Some((text, width)) = fitted.and_then(|f| f.lines.first()) else {
        return;
    };
    let sorted = core.sorted(column);
    let gap = f64::from(theme.metrics.gap_label);
    let icon = if sorted.is_some() {
        look.icon + gap
    } else {
        0.
    };
    // The mark goes on the side away from the edge the column lines up with.
    let leading = spec.align == Alignment::End;
    let x = if leading {
        text_x(spec.align, x0, x1, look.pad, *width)
    } else {
        text_x(spec.align, x0, x1 - icon, look.pad, *width)
    };
    let color = if sorted.is_some() { c.text } else { c.muted };
    cx.draw_text_styled(
        text.clone(),
        Point::new(
            x,
            middle - f64::from(theme.typography.label.line_height) * 0.5,
        ),
        look.heading,
        FontSpec {
            weight: FontWeight::Semibold,
            ..Default::default()
        },
        color,
    );
    if let Some((order, descending)) = sorted {
        let at = if leading {
            x - gap - look.icon * 0.5
        } else {
            x + width + gap + look.icon * 0.5
        };
        chevron(
            cx,
            Point::new(at, middle),
            look.icon,
            !descending,
            c.accent_ink,
        );
        if core.saved.sort.len() > 1 {
            let size = f64::from(theme.typography.caption.size) * 0.75;
            cx.draw_text(
                (order + 1).to_string(),
                Point::new(at + look.icon * 0.25, middle - size * 1.1),
                size,
                c.accent_ink,
            );
        }
    }
}

pub(crate) fn paint(table: &Inner, cx: &mut PaintCx<'_>, state: NodeFlags) {
    let core = &table.core;
    let theme = cx.theme();
    let (c, look) = (theme.colors, core.look);
    let radius = theme.row.radius;
    cx.with_clip(core.header, |cx| {
        for &column in &core.shown {
            let (Some(rect), Some((x0, x1))) = (cell(core, column), core.span(column)) else {
                continue;
            };
            cx.with_clip(rect, |cx| {
                let spec = &core.specs[column];
                let hovered = core.hover == Hover::Header(column) && spec.sortable != Some(false);
                if hovered || core.pressed_header == Some(column) {
                    let fill = if core.pressed_header == Some(column) {
                        c.pressed
                    } else {
                        c.hover
                    };
                    cx.fill_rounded_rect(crate::chrome::rounded(rect.inset(-1.), radius), fill);
                }
                if spec.kind == Kind::Check && table.model.multiple() {
                    crate::chrome::check_box(
                        cx,
                        Point::new((x0 + x1) * 0.5, rect.center().y),
                        core.header_check,
                        state.contains(NodeFlags::DISABLED),
                        core.hover == Hover::Header(column),
                    );
                } else {
                    title(core, cx, column, table.headings.get(column), x0, x1);
                }
                if core.header_cursor == Some(column) && state.contains(NodeFlags::FOCUSED) {
                    cx.stroke_rounded_rect(
                        crate::chrome::rounded(rect.inset(-1.), radius),
                        c.focus_ring,
                        f64::from(theme.button.focus_width),
                    );
                }
            });
        }
        // The divider under the pointer, or being dragged.
        let divider = match (core.resizing, core.hover) {
            (Some((column, ..)), _) | (None, Hover::Divider(column)) => Some(column),
            _ => None,
        };
        if let Some(column) = divider
            && let (Some(placed), Some((x0, x1))) = (core.columns.find(column), core.span(column))
        {
            let edge = if placed.zone == super::layout::Zone::Right {
                x0
            } else {
                x1
            };
            let quarter = look.header / 4.;
            cx.fill_rect(
                Rect::new(
                    edge - 1.,
                    core.header.y0 + quarter,
                    edge + 1.,
                    core.header.y1 - quarter,
                ),
                c.control,
            );
        }
    });
    cx.fill_rect(
        Rect::new(
            core.bounds.x0 + 1.,
            core.header.y1 - 1.,
            core.bounds.x1 - 1.,
            core.header.y1,
        ),
        c.hairline,
    );
}
