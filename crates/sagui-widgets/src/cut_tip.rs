//! The whole text in a tooltip, only while a widget shows it cut.
//!
//! Widgets keep [`cut_tip`] as a function pointer, set by their
//! `tooltip_when_cut`, so that an application which asks for none links none.

use sagui_core::held::BoxFn;
use sagui_core::id::NodeId;
use sagui_core::reactive;
use sagui_core::tree::{Tooltip, UiTree};

/// Told after each arrange: the whole text while it is cut, `None` otherwise.
pub(crate) type CutTip = BoxFn<dyn Fn(Option<&str>)>;

/// Gives the widget's node the tooltip, once it has one.
pub(crate) type Attach = Box<dyn FnOnce(&mut UiTree, NodeId)>;

pub(crate) type MakeCutTip = fn() -> (CutTip, Attach);

pub(crate) fn cut_tip() -> (CutTip, Attach) {
    // Empty while nothing is cut, and an empty tooltip is not shown.
    let full = reactive::signal(String::new());
    let report = move |cut: Option<&str>| {
        let cut = cut.unwrap_or_default();
        if full.with_untracked(|old| old != cut) {
            full.set(cut.to_owned());
        }
    };
    let attach = move |tree: &mut UiTree, id| tree.set_tooltip(id, Tooltip::text(full));
    (BoxFn::new(Box::new(report)), Box::new(attach))
}
