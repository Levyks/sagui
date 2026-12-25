//! `Table::filter_text`: which rows stay, and the mark on what matched. Only
//! tables that ask for it link this.
use super::column::{MarkedText, Marks};
use super::grid::{Highlight, Inner, Plugin};
use crate::engine::{Engine, Keyed};
use sagui_core::{
    color::Color,
    geometry::Point,
    reactive::{self, Effect, ReactiveProp, RwSignal, signal},
    render::PaintCx,
    style::{FontSpec, FontWeight},
    tree::TreeLayoutCx,
};
use std::{cell::Cell, cell::RefCell, collections::HashMap, hash::Hash, ops::Range, rc::Rc};

/// A drawn line that holds a match: where, its x and its width in bold.
type Found = (Range<usize>, f64, f64);

struct Search {
    asked: RwSignal<String>,
    /// By drawn line, measured at layout for the next paint.
    found: Rc<RefCell<HashMap<String, Found>>>,
    weight: Rc<Cell<FontWeight>>,
    paint: Highlight,
}

pub(super) fn install<T: 'static, K: Clone + Eq + Hash + 'static>(
    engine: Engine<T, K>,
    columns: Vec<MarkedText<T>>,
    marks: Rc<Cell<Marks>>,
    source: ReactiveProp<String>,
) -> Box<dyn Plugin> {
    engine.set_matcher(Some(Rc::new(move |item: &T, text: &str| {
        let row: Vec<String> = columns.iter().map(|c| c(item, marks.get())).collect();
        crate::fold::matches_words(&row.join("\n"), text)
    })));
    engine.set_narrowing();
    plugin(Keyed::clone(&engine), source)
}

/// The part that is the same for every item type.
fn plugin<K: Clone + Eq + Hash + 'static>(
    engine: Keyed<K>,
    source: ReactiveProp<String>,
) -> Box<dyn Plugin> {
    let asked = signal(String::new());
    let mut text = String::new();
    let searched = engine.clone();
    Effect::new(move || {
        source.update(&mut text);
        let text = text.trim();
        reactive::untracked(|| {
            asked.set_if_changed(text.to_owned());
            searched.set_text(text);
        });
    });
    // Text there from the start is asked for at once, not after a pause.
    engine.want(true);

    let found = Rc::new(RefCell::new(HashMap::<String, Found>::new()));
    let weight = Rc::new(Cell::new(FontWeight::default()));
    let (read, bold) = (found.clone(), weight.clone());
    let paint: Highlight = Rc::new(
        move |cx: &mut PaintCx<'_>, line: &str, at: Point, size: f64, color: Color| {
            let found = read.borrow();
            let Some((range, before, marked)) = found.get(line).cloned() else {
                return false;
            };
            let strong = FontSpec::new(Default::default(), bold.get());
            cx.draw_text(line[..range.start].to_owned(), at, size, color);
            cx.draw_text_styled(
                line[range.clone()].to_owned(),
                Point::new(at.x + before, at.y),
                size,
                strong,
                color,
            );
            let rest = Point::new(at.x + before + marked, at.y);
            cx.draw_text(line[range.end..].to_owned(), rest, size, color);
            true
        },
    );
    Box::new(Search {
        asked,
        found,
        weight,
        paint,
    })
}

impl Plugin for Search {
    fn sync(&mut self, table: &mut Inner) {
        // Read so that a new text lays the marks out again.
        let _ = self.asked.get();
        table.highlight = Some(self.paint.clone());
    }

    fn arrange(&mut self, table: &mut Inner, cx: &mut TreeLayoutCx<'_>) {
        let asked = reactive::untracked(|| self.asked.get());
        let mut found = self.found.borrow_mut();
        found.clear();
        self.weight.set(cx.theme().typography.label.weight);
        let size = table.core.look.font;
        let strong = FontSpec::new(Default::default(), self.weight.get());
        let cells = table.frame.iter().flat_map(|shown| &shown.cells);
        for (line, _) in cells.flat_map(|(_, fitted)| &fitted.lines) {
            if let Some(range) = crate::fold::find_part(line, &asked) {
                let before = cx.measure_text(&line[..range.start], size).width;
                let marked = cx
                    .measure_text_styled(&line[range.clone()], size, &strong)
                    .width;
                found.insert(line.clone(), (range, before, marked));
            }
        }
    }
}
