//! Managed themed dialog views (equivalent to MewUI's `MessageBoxWindow` with custom buttons
//! and "Don't ask again" checkbox, plus managed `FileDialog` view).

use crate::border::card;
use crate::button::{button, localized_button};
use crate::checkbox::checkbox;
use crate::dialog::dialog_buttons;
use crate::dynamic::show;
use crate::glyph::{PromptIconKind, prompt_icon};
use crate::label::{IntoTextSource, TextSource, label, localized_label};
use crate::list::list;
use crate::stack::{hstack, vstack};
use crate::textbox::text_box;
use sagui_core::held::BoxFn;
use sagui_core::id::NodeId;
use sagui_core::localization::Message;
use sagui_core::reactive::{Bind, Binding, Effect, Memo, RwSignal};
use sagui_core::tree::{Cx, UiTree, View};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
            on_click: BoxFn::new(Box::new(on_click)),
        }
    }
}

/// Builds a themed in-app / secondary-window `MessageBox` view with icon, message, optional
/// "Don't ask again" checkbox, and custom buttons. The `Accept` button is the main one
/// and a `Destructive` one is drawn in the danger colour.
///
/// On its own it draws a card. Inside [`dialog`](crate::dialog::dialog) the dialog is
/// the surface, and the message box title names the dialog unless `.title()` does.
pub fn message_box_view(
    title: impl IntoTextSource,
    message: impl IntoTextSource,
    icon: PromptIconKind,
    dont_ask_again: Option<(impl IntoTextSource, impl Bind<bool>)>,
    buttons: Vec<MessageButton>,
) -> impl View {
    MessageAnyView {
        title: title.into_text_source(),
        message: message.into_text_source(),
        icon,
        dont_ask_again: dont_ask_again.map(|(text, value)| (text.into_text_source(), value.bind())),
        buttons,
    }
}

struct MessageAnyView {
    title: TextSource,
    message: TextSource,
    icon: PromptIconKind,
    dont_ask_again: Option<(TextSource, Binding<bool>)>,
    buttons: Vec<MessageButton>,
}

impl View for MessageAnyView {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let metrics = tree.theme().metrics;
        let buttons: Vec<_> = self
            .buttons
            .into_iter()
            .map(|mut b| {
                let view = button(b.label).on_click_with(move |cx| (b.on_click)(cx));
                match b.role {
                    MessageButtonRole::Accept => view.primary(),
                    MessageButtonRole::Destructive => view.danger(),
                    MessageButtonRole::Cancel | MessageButtonRole::Action => view,
                }
            })
            .collect();
        let has_checkbox = self.dont_ask_again.is_some();
        let (text, sig) = self.dont_ask_again.unwrap_or_else(|| {
            let unused = RwSignal::new(false).bind();
            (TextSource::Static(String::new()), unused)
        });
        let body = vstack((
            hstack((
                prompt_icon(self.icon).size(f64::from(metrics.icon_size) * 2.0),
                vstack((label(self.title.clone()).heading(), label(self.message)))
                    .spacing(f64::from(metrics.gap_label) * 0.5),
            ))
            .spacing(f64::from(metrics.gap_label) * 3.0),
            show(has_checkbox, checkbox(text, sig)),
            dialog_buttons(buttons),
        ))
        .spacing(f64::from(metrics.gap_section));
        if crate::dialog::name_dialog(&self.title) {
            body.build(tree)
        } else {
            card(body).build(tree)
        }
    }
}

/// Builds a themed managed `FileDialog` view (places sidebar, path bar, file list, and
/// Confirm / Cancel actions — usable in secondary windows or WASM where native OS dialogs don't exist).
pub fn file_dialog_view(
    title: impl IntoTextSource,
    current_path: impl Bind<String>,
    entries: RwSignal<Vec<String>>,
    selected: impl Bind<Option<usize>>,
    on_confirm: impl FnMut(&mut Cx<'_>, Option<String>) + 'static,
    on_cancel: impl FnMut(&mut Cx<'_>) + 'static,
) -> impl View {
    FileDialogView {
        title: title.into_text_source(),
        current_path: current_path.bind(),
        entries,
        selected: selected.bind(),
        on_confirm,
        on_cancel,
    }
}

struct FileDialogView<Confirm, Cancel> {
    title: crate::label::TextSource,
    current_path: Binding<String>,
    entries: RwSignal<Vec<String>>,
    selected: Binding<Option<usize>>,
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
        let metrics = tree.theme().metrics;
        let gap = f64::from(metrics.gap_label) * 2.0;
        let control = f64::from(metrics.control_height);
        let rows = f64::from(metrics.row_height) * 6.0;
        let places_width = control * 4.5;
        const PLACES: [Message; 4] = [
            Message::FileHome,
            Message::FileDesktop,
            Message::FileDocuments,
            Message::FileDownloads,
        ];
        let locale = sagui_core::host::localization();
        let places_name = move || {
            let name = locale.and_then(|locale| {
                locale.with(|l| Some(l.as_ref()?.message(Message::FilePlaces).to_owned()))
            });
            name.unwrap_or_default()
        };
        let places = list(RwSignal::new(vec![0usize, 1, 2, 3]), |&place| place)
            .item(|row| localized_label(PLACES[row.with(|&place| place)]))
            .selected(RwSignal::new(Some(0)))
            .accessible_label(places_name);
        let files = list(Memo::new(move || entries.get()), String::clone)
            .label(|name| name)
            .selected(by_name(entries, selected.clone()))
            .accessible_label(title.clone());

        // Inside a dialog the dialog is the surface and takes the title's name.
        let in_dialog = crate::dialog::name_dialog(&title);
        let body = vstack((
            label(title).heading(),
            text_box(current_path).localized_placeholder(Message::FilePath),
            hstack((
                places.size(places_width, rows),
                // The file list takes what is left, and gives way first in a
                // narrow window.
                files.height(rows).flex(1),
            ))
            .spacing(gap),
            dialog_buttons((
                localized_button(Message::FileCancel).on_click_with(move |cx| on_cancel(cx)),
                localized_button(Message::FileOpen)
                    .primary()
                    .on_click_with(move |cx| {
                        let chosen = selected
                            .get()
                            .and_then(|idx| entries.with(|v| v.get(idx).cloned()));
                        on_confirm(cx, chosen);
                    }),
            )),
        ))
        .spacing(gap)
        .align(sagui_core::style::Alignment::Stretch);
        if in_dialog {
            body.build(tree)
        } else {
            card(body).build(tree)
        }
    }
}

/// The chosen entry by name, so that it stays chosen when the entries move.
fn by_name(
    entries: RwSignal<Vec<String>>,
    selected: Binding<Option<usize>>,
) -> Binding<Option<String>> {
    let chosen = selected.clone();
    let mut before = entries.get_untracked();
    Effect::new(move || {
        let now = entries.get();
        if let Some(index) = chosen.get_untracked() {
            let kept = before
                .get(index)
                .and_then(|name| now.iter().position(|entry| entry == name));
            if kept != Some(index) {
                chosen.set(kept);
            }
        }
        before = now;
    });
    let read = selected.clone();
    Binding::new(
        move || {
            let index = read.get()?;
            entries.with(|names| names.get(index).cloned())
        },
        move |name: Option<String>| {
            let index =
                name.and_then(|name| entries.get_untracked().iter().position(|e| *e == name));
            selected.set(index);
        },
    )
}
