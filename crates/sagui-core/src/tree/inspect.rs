//! What a developer tool needs to know about a running tree. Reading it changes nothing.

use super::{NodeFlags, NodeProps, UiTree};
use crate::geometry::{BoxConstraints, Point, Rect, Size};
use crate::id::NodeId;
use crate::style::ThemeMode;
use std::panic::Location;

/// Everything the tree knows about one node.
pub struct NodeInfo<'a> {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub children: &'a [NodeId],
    /// The type of the widget, such as `ButtonWidget`.
    pub name: &'static str,
    pub bounds: Rect,
    /// What the parent allowed when it last measured the node.
    pub constraints: Option<BoxConstraints>,
    pub measured: Size,
    pub flags: NodeFlags,
    pub props: &'a NodeProps,
    /// How many signals cause the node to update, lay out or paint again.
    pub signals: usize,
    /// Where the view was made. Only in builds with debug assertions.
    pub source: Option<&'static Location<'static>>,
}

impl UiTree {
    pub fn node_info(&self, id: NodeId) -> Option<NodeInfo<'_>> {
        let node = self.nodes.get(id)?;
        Some(NodeInfo {
            id,
            parent: node.parent,
            children: &node.children,
            name: node.widget.as_ref().map_or("", |w| w.debug_name()),
            bounds: node.bounds,
            constraints: node.last_constraints,
            measured: node.last_measured,
            flags: node.flags,
            props: &node.props,
            signals: node.dependencies.iter().map(|d| d.len()).sum(),
            #[cfg(debug_assertions)]
            source: node.source,
            #[cfg(not(debug_assertions))]
            source: None,
        })
    }

    /// The size of `text` in the system font.
    pub fn measure_plain(&self, text: &str, size: f64) -> Size {
        self.text_measurer
            .measure_text_styled(text, size, &crate::style::FontSpec::default())
    }

    pub fn viewport(&self) -> Size {
        self.viewport
    }

    /// The topmost popup that keeps what is behind it from being used.
    pub fn modal(&self) -> Option<NodeId> {
        super::overlay::modal_floor(&self.overlays).map(|at| self.overlays[at].node)
    }

    /// The root view, then what is open above it, lowest first.
    pub fn roots(&self) -> Vec<NodeId> {
        self.root
            .into_iter()
            .chain(self.overlays.iter().map(|o| o.node))
            .collect()
    }

    /// The children on show, each with what clips it.
    pub fn shown_children(&self, id: NodeId) -> Vec<(NodeId, Option<Rect>)> {
        let Some(node) = self.nodes.get(id) else {
            return Vec::new();
        };
        let Some(widget) = &node.widget else {
            return Vec::new();
        };
        node.children
            .iter()
            .enumerate()
            .filter(|&(index, &child)| {
                widget.is_child_visible(index)
                    && self.nodes.get(child).is_some_and(|c| {
                        c.props.cached_visible
                            && !c.widget.as_ref().is_some_and(|w| w.is_collapsed())
                    })
            })
            .map(|(index, &child)| {
                let clip = widget
                    .child_clip(node.bounds, index)
                    .map(|c| c.rect)
                    .or(node.props.cached_clip_to_bounds.then_some(node.bounds));
                (child, clip)
            })
            .collect()
    }

    /// The deepest node that draws something at `point`, whether or not it takes the
    /// pointer. Layers that are there but show nothing do not count.
    pub fn node_at(&self, point: Point) -> Option<NodeId> {
        fn find(tree: &UiTree, id: NodeId, point: Point, drawn: bool) -> Option<NodeId> {
            for (child, clip) in tree.shown_children(id).into_iter().rev() {
                if clip.is_none_or(|clip| clip.contains(point))
                    && let Some(found) = find(tree, child, point, drawn)
                {
                    return Some(found);
                }
            }
            let node = tree.nodes.get(id)?;
            (node.bounds.contains(point) && (!drawn || !node.cached_paint.commands().is_empty()))
                .then_some(id)
        }
        let all = |drawn| {
            self.roots()
                .into_iter()
                .rev()
                .find_map(|root| find(self, root, point, drawn))
        };
        all(true).or_else(|| all(false))
    }

    /// Shows the app in light or dark whatever it asks for, until called with `None`.
    /// Views that look at the system see the same, or their own colours would not fit.
    pub fn try_dark(&mut self, dark: Option<bool>) {
        if let Some(dark) = dark {
            if self.own_mode.is_none() {
                self.own_mode = Some((self.theme_mode.clone(), self.system_dark.get_untracked()));
            }
            self.system_dark.set_if_changed(Some(dark));
            self.set_theme_mode(if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            });
        } else if let Some((own, system)) = self.own_mode.take() {
            self.system_dark.set_if_changed(system);
            self.theme_mode = own;
            self.compose_theme();
        }
    }

    /// Has one widget scroll what is inside it, until `target` shows.
    pub fn scroll_inside(&mut self, id: NodeId, target: Rect) {
        let scrolled = self.nodes.get_mut(id).is_some_and(|n| {
            let bounds = n.bounds;
            n.widget
                .as_mut()
                .is_some_and(|w| w.scroll_to_rect(bounds, target))
        });
        if scrolled {
            self.invalidate_all_layout();
        }
    }

    /// Parents and children of the last layout where the child sticks out.
    pub fn overflowing(&self) -> &[(NodeId, NodeId)] {
        &self.overflow
    }

    /// Notes where the view of `id` was made. A place in an application counts for more
    /// than one inside sagui, where one control is made of others.
    #[cfg(debug_assertions)]
    pub(crate) fn note_source(&mut self, id: NodeId, source: &'static Location<'static>) {
        if let Some(node) = self.nodes.get_mut(id)
            && (node.source.is_none() || !in_sagui(source))
        {
            node.source = Some(source);
        }
    }
}

/// Whether a source file belongs to sagui itself rather than to an application.
pub fn in_sagui(source: &Location<'_>) -> bool {
    let file = source.file().replace('\\', "/");
    ["sagui-widgets", "sagui-core", "sagui-webview"]
        .iter()
        .any(|name| {
            file.split_once(name)
                .is_some_and(|(_, rest)| rest.contains("/src/") || rest.starts_with("/src"))
        })
}
