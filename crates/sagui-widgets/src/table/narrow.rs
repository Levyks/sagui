//! Columns that leave a narrow table, for `Column::hide_below`.
use super::column::Kind;
use super::grid::{Inner, Plugin};

struct Narrow;

pub(crate) fn plugin() -> Box<dyn Plugin> {
    Box::new(Narrow)
}

impl Plugin for Narrow {
    fn fit(&mut self, table: &mut Inner, width: f64) {
        let core = &mut table.core;
        let hidden = core.saved.hidden.as_deref().unwrap_or_default();
        // The columns of data that would show in a wide table.
        let data = (0..core.specs.len())
            .filter(|&c| core.specs[c].kind == Kind::Data && !hidden.contains(&core.ids[c]));
        let below = |c: usize| core.specs[c].hide_below.filter(|&at| width < at);
        let mut narrow: Vec<usize> = data.clone().filter(|&c| below(c).is_some()).collect();
        if narrow.len() == data.count()
            && let Some(last) = (0..narrow.len()).min_by(|&a, &b| {
                let at = |i: usize| below(narrow[i]).unwrap_or_default();
                at(a).total_cmp(&at(b))
            })
        {
            narrow.remove(last);
        }
        if core.narrow != narrow {
            core.narrow = narrow;
            core.arrange_order();
            if core.header_cursor.is_some_and(|c| !core.shown.contains(&c)) {
                core.header_cursor = core.shown.first().copied();
            }
        }
    }
}
