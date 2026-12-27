//! A field for a range of dates.

use crate::calendar::{Span, limit_methods};
use crate::date::SimpleDate;
use crate::datepicker::{FieldSpec, Setup, date_methods};
use crate::label::IntoTextSource;
use sagui_core::id::NodeId;
use sagui_core::reactive::{Bind, Binding, IntoReactive};
use sagui_core::tree::{UiTree, View};

/// The first and last day of a range, or nothing.
type Range = Option<(SimpleDate, SimpleDate)>;

/// A field for the first and last day of a range. Made by [`date_range_picker`].
pub struct DateRangePicker {
    modifiers: sagui_core::tree::Modifiers,
    options: crate::form::InputOptions<Range>,
    value: Binding<Range>,
    setup: Setup,
}

/// A field showing a range of dates, chosen in a calendar popup: the first click
/// picks one end and the second the other, in either order, with the range
/// previewed under the pointer in between. Two months are shown side by side
/// when the window is wide enough.
///
/// Both ends must be allowed by [`min`](DateRangePicker::min),
/// [`max`](DateRangePicker::max) and [`disabled_if`](DateRangePicker::disabled_if);
/// disabled days may lie between them.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn date_range_picker(value: impl Bind<Option<(SimpleDate, SimpleDate)>>) -> DateRangePicker {
    DateRangePicker {
        modifiers: Default::default(),
        options: crate::form::InputOptions::single_line(),
        value: value.bind(),
        setup: Setup::default(),
    }
}

impl DateRangePicker {
    crate::form::input_methods!(Option<(SimpleDate, SimpleDate)>);
    date_methods!();

    /// Marks the field as required, with the localized message while it is empty.
    #[inline(never)]
    pub fn required(mut self) -> Self {
        self.options.require(Option::is_none);
        self
    }

    /// Named ranges offered under the calendar, such as the last seven days:
    /// `[("Last 7 days", (today.add_days(-6), today))]` with
    /// `let today = SimpleDate::today()`.
    #[inline(never)]
    pub fn presets<L: IntoTextSource>(
        mut self,
        presets: impl IntoIterator<Item = (L, (SimpleDate, SimpleDate))>,
    ) -> Self {
        self.setup.presets = presets
            .into_iter()
            .map(|(label, range)| (label.into_text_source(), range))
            .collect();
        self
    }
}

impl View for DateRangePicker {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let (read, write) = (self.value.clone(), self.value.clone());
        let field = FieldSpec {
            value: Binding::new(move || read.get(), move |span: Span| write.set(span)),
            range: true,
            optional: true,
            setup: self.setup,
        };
        let id = field.build(tree, self.options, self.value, |value| *value);
        modifiers.apply(tree, id)
    }
}
