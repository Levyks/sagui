//! [`MultiLineTextBox`]: a plain text field of several lines. For code, with
//! highlighting and line numbers, see [`code_box`](crate::code_box).

use crate::text_area::{Area, area_methods};
use sagui_core::held::BoxFn;
use sagui_core::id::NodeId;
use sagui_core::reactive::Bind;
use sagui_core::tree::{UiTree, View};

pub struct MultiLineTextBox {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<String>,
    area: Area,
}

/// Creates a multi-line editable `MultiLineTextBox` with newline support, arrow navigation,
/// mouse-wheel scrolling, word wrap, selection, undo/redo, and clipboard. Lines wrap unless
/// [`word_wrap(false)`](MultiLineTextBox::word_wrap) says otherwise.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn multi_line_text_box(text: impl Bind<String>) -> MultiLineTextBox {
    MultiLineTextBox {
        modifiers: Default::default(),
        options: Default::default(),
        area: Area::new(text.bind(), 320.0, 110.0),
    }
}

impl MultiLineTextBox {
    crate::form::field_methods!(String);
    crate::form::string_methods!();
    area_methods!();
    crate::textbox::input_style_method!(area.restyle);

    /// Called for user edits, including accessibility writes. Application writes
    /// and transient input method composition are excluded.
    #[inline(never)]
    pub fn on_change(self, mut handler: impl FnMut(String) + 'static) -> Self {
        self.on_change_with(move |value, _| handler(value))
    }

    /// Like [`on_change`](Self::on_change), with the context.
    #[inline(never)]
    pub fn on_change_with(
        mut self,
        handler: impl FnMut(String, &mut sagui_core::tree::Cx<'_>) + 'static,
    ) -> Self {
        self.options.change = Some(BoxFn::new(Box::new(handler)));
        self
    }
}

impl MultiLineTextBox {
    common_modifiers!();
    common_height!();
    common_width!();
}

impl View for MultiLineTextBox {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = self.area.build(tree, self.options, None);
        modifiers.apply(tree, id)
    }
}
