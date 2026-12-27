//! What the engine remembers when rows never change, see `.immutable_rows()`:
//! the answer of the filter and the search for each key, so that a write asks
//! about new keys only. Only widgets that ask for it link this.
use rustc_hash::FxHashSet;
use sagui_core::{id::SignalId, reactive};
use std::hash::Hash;

/// [`Matches`], seen by the engine without naming it.
pub(super) trait Kept<K> {
    /// Drops keys that are gone.
    fn forget(&mut self, gone: &[K]);
    /// The filter or the way of matching was replaced.
    fn reset(&mut self);
    /// The slots of `rows` that `keep` accepts, asking only about keys not seen
    /// with this search text. `narrows` says that a longer text only removes
    /// matches.
    fn select(
        &mut self,
        rows: &[u32],
        keys: &[Option<K>],
        text: &str,
        narrows: bool,
        keep: &dyn Fn(u32) -> bool,
    ) -> Vec<u32>;
}

struct Matches<K> {
    known: sagui_core::map::Map<K, bool>,
    /// The search text the answers are for.
    text: String,
    /// What the filter and the search read to give them, and when.
    reads: FxHashSet<SignalId>,
    epoch: u64,
}

pub(super) fn memory<K: Clone + Eq + Hash + 'static>() -> Box<dyn Kept<K>> {
    Box::new(Matches {
        known: sagui_core::map::Map::default(),
        text: String::new(),
        reads: FxHashSet::default(),
        epoch: 0,
    })
}

impl<K: Clone + Eq + Hash> Kept<K> for Matches<K> {
    fn forget(&mut self, gone: &[K]) {
        for key in gone {
            self.known.remove(key);
        }
    }

    fn reset(&mut self) {
        self.known.clear();
        self.reads.clear();
    }

    fn select(
        &mut self,
        rows: &[u32],
        keys: &[Option<K>],
        text: &str,
        narrows: bool,
        keep: &dyn Fn(u32) -> bool,
    ) -> Vec<u32> {
        if reactive::dependencies_changed_since(&self.reads, self.epoch) {
            self.reset();
        }
        if self.text != text {
            if narrows && text.starts_with(&self.text) {
                // What did not match before does not match now.
                self.known.retain(|_, kept| !*kept);
            } else {
                self.known.clear();
            }
            text.clone_into(&mut self.text);
        }
        self.epoch = reactive::current_epoch();
        let (shown, read) = reactive::track_reads(|| {
            rows.iter()
                .copied()
                .filter(|&slot| match &keys[slot as usize] {
                    Some(key) => match self.known.get(key) {
                        Some(&kept) => kept,
                        None => {
                            let kept = keep(slot);
                            self.known.insert(key.clone(), kept);
                            kept
                        }
                    },
                    None => keep(slot),
                })
                .collect()
        });
        self.reads.extend(read);
        // The rows that were not asked about depend on these too.
        reactive::track_again(&self.reads);
        shown
    }
}
