//! `search()`: text typed in the field itself, matched without case or accents.
//!
//! Nothing here is linked into a select without it: the builder keeps a function
//! pointer to reach each part.

use crate::text_edit::SingleLineEditor;
use rustc_hash::FxHashSet;
use sagui_core::{
    event::{Event, Propagation},
    geometry::{Insets, Rect},
    id::SignalId,
    reactive::RwSignal,
    render::PaintCx,
    tree::{Cx, NodeFlags, TreeLayoutCx},
};
use std::{ops::Range, time::Duration};

/// The text editor inside a searching field.
pub(crate) trait Editor {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>);
    fn layout(&mut self, cx: &mut TreeLayoutCx<'_>, rect: Rect);
    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        rect: Rect,
        state: NodeFlags,
    ) -> Propagation;
    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect, state: NodeFlags, placeholder: &str);
    fn caret(&self, rect: Rect) -> Rect;
    fn tick(&mut self, now: Duration) -> (bool, bool);
}

struct Line(SingleLineEditor);

impl Editor for Line {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        self.0.update_reactive()
    }

    fn layout(&mut self, cx: &mut TreeLayoutCx<'_>, rect: Rect) {
        let size = f64::from(cx.theme().typography.body.size);
        self.0.font_size = size;
        self.0.measure(|s| cx.measure_text(s, size));
        self.0.arrange(rect);
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        rect: Rect,
        state: NodeFlags,
    ) -> Propagation {
        self.0.handle_event(cx, event, rect, state)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect, state: NodeFlags, placeholder: &str) {
        self.0.paint_text(cx, rect, state, placeholder);
    }

    fn caret(&self, rect: Rect) -> Rect {
        self.0.caret_rect(rect)
    }

    fn tick(&mut self, now: Duration) -> (bool, bool) {
        self.0.tick(now)
    }
}

pub(crate) fn editor(text: RwSignal<String>) -> Box<dyn Editor> {
    // The size is replaced by the theme's at the first layout.
    Box::new(Line(SingleLineEditor::new(text, 1., Insets::ZERO)))
}

/// A character in lower case without its accent. Combining marks vanish.
fn fold_char(c: char) -> impl Iterator<Item = char> {
    c.to_lowercase().filter_map(|c| {
        Some(match c {
            '\u{300}'..='\u{36f}' => return None,
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
            'ď' | 'đ' => 'd',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
            'ĥ' | 'ħ' => 'h',
            'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
            'ĵ' => 'j',
            'ķ' => 'k',
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
            'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
            'ŕ' | 'ŗ' | 'ř' => 'r',
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's',
            'ţ' | 'ť' | 'ŧ' | 'ț' => 't',
            'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
            'ŵ' => 'w',
            'ý' | 'ÿ' | 'ŷ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            other => other,
        })
    })
}

/// Text as search compares it.
pub(crate) fn fold(text: &str) -> String {
    // Most labels, and a long list is folded on every keystroke.
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    text.chars().flat_map(fold_char).collect()
}

/// The bytes of `text` that match `query`, ignoring case and accents.
pub(crate) fn find(text: &str, query: &str) -> Option<Range<usize>> {
    let wanted = fold(query);
    if wanted.is_empty() {
        return None;
    }
    let mut folded = String::new();
    // Where each character of `text` lands in `folded`.
    let mut starts = Vec::new();
    for (at, c) in text.char_indices() {
        starts.push((folded.len(), at));
        folded.extend(fold_char(c));
    }
    let start = folded.find(&wanted)?;
    let end = start + wanted.len();
    let from = starts.iter().rev().find(|(f, _)| *f <= start)?.1;
    let to = starts
        .iter()
        .find(|(f, _)| *f >= end)
        .map_or(text.len(), |(_, at)| *at);
    Some(from..to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_ignores_case_and_accents() {
        assert_eq!(fold("São PAULO"), "sao paulo");
        assert_eq!(find("Curaçao", "CAO"), Some(4..8));
        assert_eq!(&"Curaçao"[4..8], "çao");
        // A decomposed accent stays with its letter.
        assert_eq!(find("Sa\u{303}o", "sao"), Some(0..5));
        assert_eq!(find("Brazil", "x"), None);
        assert_eq!(find("Brazil", ""), None);
    }
}
