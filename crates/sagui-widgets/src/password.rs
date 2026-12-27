//! Masked password input control (`PasswordBox`) with clickable Show/Hide toggle.

use crate::adornment::adornment_methods;
use crate::textbox::{FieldSetup, text_field_methods};
use sagui_core::id::NodeId;
use sagui_core::reactive::{Bind, IntoReactive};
use sagui_core::tree::{UiTree, View};

pub struct PasswordBox {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<String>,
    field: FieldSetup,
    mask_char: char,
}

/// Creates a masked single-line `PasswordBox` with a built-in Show/Hide toggle button.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn password_box(text: impl Bind<String>) -> PasswordBox {
    PasswordBox {
        modifiers: Default::default(),
        options: crate::form::InputOptions::single_line(),
        field: FieldSetup::new(text),
        mask_char: '•',
    }
}

impl PasswordBox {
    common_modifiers!();
    common_height!();
    common_size!();
    text_field_methods!();
    crate::textbox::input_style_method!(field.style);

    /// The character shown for every character of the password.
    #[inline(never)]
    pub fn mask_char(mut self, ch: char) -> Self {
        self.mask_char = ch;
        self
    }
}

impl PasswordBox {
    crate::form::input_methods!(String);
    crate::form::string_methods!();
    adornment_methods!(field.around);
}

impl View for PasswordBox {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = self.field.build(
            self.options,
            tree,
            None,
            false.into_reactive(),
            Some(self.mask_char),
        );
        modifiers.apply(tree, id)
    }
}
