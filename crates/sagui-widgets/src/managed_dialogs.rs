//! Managed themed dialog views (equivalent to MewUI's `MessageBoxWindow` with custom buttons
//! and "Don't ask again" checkbox, plus managed `FileDialog` view).

use crate::border::card;
use crate::button::{button, localized_button};
use crate::checkbox::checkbox;
use crate::dynamic::show;
use crate::glyph::{PromptIconKind, prompt_icon};
use crate::label::{IntoTextSource, label};
use crate::listbox::{list_box, localized_list_box};
use crate::stack::{StackPanel, hstack, vstack};
use crate::textbox::text_box;
use sagui_core::geometry::Insets;
use sagui_core::id::NodeId;
use sagui_core::localization::Message;
use sagui_core::reactive::RwSignal;
use sagui_core::style::FontWeight;
use sagui_core::tree::{Cx, UiTree, View, ViewTuple};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageButtonRole {
    Accept,
    Cancel,
    Destructive,
    Action,
}

pub struct MessageButton {
    pub label: crate::label::TextSource,
    pub role: MessageButtonRole,
    pub on_click: crate::button::ClickHandler,
}

impl MessageButton {
    pub fn new(
        label: impl IntoTextSource,
        role: MessageButtonRole,
        on_click: impl FnMut(&mut Cx<'_>) + 'static,
    ) -> Self {
        Self {
            label: label.into_text_source(),
            role,
            on_click: Box::new(on_click),
        }
    }
}

/// Builds a themed in-app / secondary-window `MessageBox` view with icon, message, optional
/// "Don't ask again" checkbox, and custom buttons.
///
/// On its own it draws a card. Inside [`dialog`](crate::dialog::dialog) the dialog is
/// the surface, and the message box title names the dialog unless `.title()` does.
pub fn message_box_view(
    title: impl IntoTextSource,
    message: impl IntoTextSource,
    icon: PromptIconKind,
    dont_ask_again: Option<(impl IntoTextSource, RwSignal<bool>)>,
    buttons: Vec<MessageButton>,
) -> impl View {
    let has_cb = dont_ask_again.is_some();
    let (cb_label, cb_sig) = dont_ask_again
        .map(|(text, signal)| (text.into_text_source(), signal))
        .unwrap_or_else(|| {
            (
                crate::label::TextSource::Static(String::new()),
                RwSignal::new(false),
            )
        });

    let btn_views: Vec<_> = buttons
        .into_iter()
        .map(|mut b| button(b.label).on_click_with(move |cx| (b.on_click)(cx)))
        .collect();

    let title = title.into_text_source();
    let body = vstack((
        hstack((
            prompt_icon(icon).size(32.0),
            vstack((
                label(title.clone())
                    .font_weight(FontWeight::Semibold)
                    .font_size(15.0),
                label(message),
            ))
            .spacing(4.0),
        ))
        .spacing(12.0),
        show(has_cb, checkbox(cb_label, cb_sig)),
        hstack(btn_views).spacing(8.0),
    ))
    .spacing(14.0);
    MessageBoxView { title, body }
}

struct MessageBoxView<B> {
    title: crate::label::TextSource,
    body: B,
}

impl<B: ViewTuple + 'static> View for MessageBoxView<StackPanel<B>>
where
    StackPanel<B>: View,
{
    fn build(self, tree: &mut UiTree) -> NodeId {
        if crate::dialog::name_dialog(&self.title) {
            self.body.build(tree)
        } else {
            card(self.body.padding(Insets::uniform(18.0))).build(tree)
        }
    }
}

/// Builds a themed managed `FileDialog` view (places sidebar, path bar, file list, and
/// Confirm / Cancel actions — usable in secondary windows or WASM where native OS dialogs don't exist).
pub fn file_dialog_view(
    title: impl IntoTextSource,
    current_path: RwSignal<String>,
    entries: RwSignal<Vec<String>>,
    selected: RwSignal<Option<usize>>,
    on_confirm: impl FnMut(&mut Cx<'_>, Option<String>) + 'static,
    on_cancel: impl FnMut(&mut Cx<'_>) + 'static,
) -> impl View {
    FileDialogView {
        title: title.into_text_source(),
        current_path,
        entries,
        selected,
        on_confirm,
        on_cancel,
    }
}

struct FileDialogView<Confirm, Cancel> {
    title: crate::label::TextSource,
    current_path: RwSignal<String>,
    entries: RwSignal<Vec<String>>,
    selected: RwSignal<Option<usize>>,
    on_confirm: Confirm,
    on_cancel: Cancel,
}

impl<Confirm, Cancel> View for FileDialogView<Confirm, Cancel>
where
    Confirm: FnMut(&mut Cx<'_>, Option<String>) + 'static,
    Cancel: FnMut(&mut Cx<'_>) + 'static,
{
    fn build(self, tree: &mut UiTree) -> NodeId {
        let Self {
            title,
            current_path,
            entries,
            selected,
            mut on_confirm,
            mut on_cancel,
        } = self;
        let places = localized_list_box(
            RwSignal::new(Some(0)),
            vec![
                Message::FileHome,
                Message::FileDesktop,
                Message::FileDocuments,
                Message::FileDownloads,
            ],
        );

        card(
            vstack((
                label(title)
                    .font_weight(FontWeight::Semibold)
                    .font_size(15.0),
                text_box(current_path)
                    .width(440.0)
                    .localized_placeholder(Message::FilePath),
                hstack((
                    places.size(140.0, 200.0),
                    list_box(selected, entries).size(290.0, 200.0),
                ))
                .spacing(10.0),
                hstack((
                    localized_button(Message::FileCancel).on_click_with(move |cx| on_cancel(cx)),
                    localized_button(Message::FileOpen).on_click_with(move |cx| {
                        let chosen = selected
                            .get()
                            .and_then(|idx| entries.with(|v| v.get(idx).cloned()));
                        on_confirm(cx, chosen);
                    }),
                ))
                .spacing(8.0),
            ))
            .spacing(10.0)
            .padding(Insets::uniform(14.0)),
        )
        .build(tree)
    }
}
