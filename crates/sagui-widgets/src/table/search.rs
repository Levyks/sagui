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
use std::{cell::Cell, cell::RefCell, hash::Hash, ops::Range, rc::Rc};

/// A drawn line that holds a match: where, its x and its width in bold.
type Found = (Range<usize>, f64, f64);
type FoundByFont = Vec<(FontSpec, Vec<(String, Found)>)>;

struct Search {
    asked: RwSignal<String>,
    /// By face and drawn line, measured at layout for the next paint.
    found: Rc<RefCell<FoundByFont>>,
    weight: Rc<Cell<FontWeight>>,
    paint: Highlight,
    /// Asks about every row again when numbers are written another way.
    remark: Box<dyn FnMut()>,
}

pub(super) fn install<T: 'static, K: Clone + Eq + Hash + 'static>(
    engine: Engine<T, K>,
    columns: Vec<MarkedText<T>>,
    marks: Rc<Cell<Marks>>,
    source: ReactiveProp<String>,
) -> Box<dyn Plugin> {
    let written = marks.clone();
    let finder = RefCell::new(crate::fold::Finder::default());
    engine.set_matcher(Some(Rc::new(move |item: &T, text: &str| {
        let marks = written.get();
        let row = columns.iter().map(|c| c(item, marks));
        finder.borrow_mut().matches(text, row)
    })));
    engine.set_narrowing();
    plugin(Keyed::clone(&engine), marks, source)
}

/// The part that is the same for every item type.
#[inline(never)]
fn plugin<K: Clone + Eq + Hash + 'static>(
    engine: Keyed<K>,
    marks: Rc<Cell<Marks>>,
    source: ReactiveProp<String>,
) -> Box<dyn Plugin> {
    let (searched, asked) = (engine.clone(), engine.clone());
    let plugin = build_plugin(
        marks,
        source,
        Rc::new(move |text| searched.set_text(text)),
        Box::new(move || engine.forget_matches()),
    );
    // Text there from the start is asked for at once, not after a pause. It is known
    // only now: asking before would load every row first.
    asked.want(true);
    plugin
}

/// Non-generic search plugin assembly, compiled once regardless of item or key type.
#[inline(never)]
fn build_plugin(
    marks: Rc<Cell<Marks>>,
    source: ReactiveProp<String>,
    set_text: Rc<dyn Fn(&str)>,
    mut forget_matches: Box<dyn FnMut()>,
) -> Box<dyn Plugin> {
    let asked = signal(String::new());
    let mut text = String::new();
    Effect::new(move || {
        source.update(&mut text);
        let text = text.trim();
        reactive::untracked(|| {
            asked.set_if_changed(text.to_owned());
            set_text(text);
        });
    });

    // By the face of the cell, as the same text is wider in some.
    let found: Rc<RefCell<FoundByFont>> = Rc::new(RefCell::new(Vec::new()));
    let weight = Rc::new(Cell::new(FontWeight::default()));
    let (read, bold) = (found.clone(), weight.clone());
    let paint: Highlight = Rc::new(
        move |cx: &mut PaintCx<'_>,
              line: &str,
              at: Point,
              size: f64,
              font: &FontSpec,
              color: Color| {
            let found = read.borrow();
            let found = found
                .iter()
                .find(|(f, _)| f == font)
                .and_then(|(_, lines)| lines.iter().find(|(l, _)| l == line))
                .map(|(_, hit)| hit);
            let Some((range, before, marked)) = found.cloned() else {
                return false;
            };
            let mut strong = font.clone();
            strong.weight = bold.get();
            let part = line[..range.start].to_owned();
            cx.draw_text_styled(part, at, size, font.clone(), color);
            cx.draw_text_styled(
                line[range.clone()].to_owned(),
                Point::new(at.x + before, at.y),
                size,
                strong,
                color,
            );
            let rest = Point::new(at.x + before + marked, at.y);
            let part = line[range.end..].to_owned();
            cx.draw_text_styled(part, rest, size, font.clone(), color);
            true
        },
    );
    Box::new(Search {
        asked,
        found,
        weight,
        paint,
        remark: {
            let mut was = marks.get();
            Box::new(move || {
                if std::mem::replace(&mut was, marks.get()) != marks.get() {
                    forget_matches();
                }
            })
        },
    })
}

impl Plugin for Search {
    fn sync(&mut self, table: &mut Inner) {
        // Read so that a new text lays the marks out again.
        let _ = self.asked.get();
        (self.remark)();
        table.highlight = Some(self.paint.clone());
    }

    fn arrange(&mut self, table: &mut Inner, cx: &mut TreeLayoutCx<'_>) {
        let asked = reactive::untracked(|| self.asked.get());
        let mut found = self.found.borrow_mut();
        found.clear();
        self.weight.set(cx.theme().typography.label.weight);
        let size = table.core.look.font;
        let cells = table.frame.iter().flat_map(|shown| &shown.cells);
        for (column, fitted) in cells {
            let font = &table.core.specs[*column].font;
            let mut strong = font.clone();
            strong.weight = self.weight.get();
            for (line, _) in &fitted.lines {
                if let Some(range) = crate::fold::find_part(line, &asked) {
                    let before = cx
                        .measure_text_styled(&line[..range.start], size, font)
                        .width;
                    let marked = cx
                        .measure_text_styled(&line[range.clone()], size, &strong)
                        .width;
                    let lines = match found.iter_mut().find(|(f, _)| f == font) {
                        Some((_, lines)) => lines,
                        None => {
                            found.push((font.clone(), Vec::new()));
                            &mut found.last_mut().unwrap().1
                        }
                    };
                    if let Some((_, slot)) = lines.iter_mut().find(|(l, _)| l == line) {
                        *slot = (range, before, marked);
                    } else {
                        lines.push((line.clone(), (range, before, marked)));
                    }
                }
            }
        }
    }
}
