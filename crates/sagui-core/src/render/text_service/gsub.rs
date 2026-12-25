//! Just enough of the `GSUB` table to join an emoji sequence into one glyph:
//! ligature lookups, direct or through an extension. A font file is input, so
//! every read is bounds checked and the work is bounded.
use smallvec::SmallVec;

pub(super) type Run = SmallVec<[u16; 16]>;

/// Table reads allowed for one sequence, far above what an emoji font needs.
const BUDGET: u32 = 200_000;

struct Table<'a> {
    data: &'a [u8],
    budget: u32,
}

impl Table<'_> {
    /// `None` past the end, or once the budget is spent.
    fn word(&mut self, at: usize) -> Option<u16> {
        self.budget = self.budget.checked_sub(1)?;
        let bytes = self.data.get(at..at.checked_add(2)?)?;
        Some(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn offset(&mut self, base: usize, at: usize) -> Option<usize> {
        base.checked_add(usize::from(self.word(at)?))
    }

    fn long_offset(&mut self, base: usize, at: usize) -> Option<usize> {
        let high = usize::from(self.word(at)?);
        let low = usize::from(self.word(at.checked_add(2)?)?);
        base.checked_add((high << 16) | low)
    }

    /// Where `glyph` is in the coverage table at `at`.
    fn coverage(&mut self, at: usize, glyph: u16) -> Option<usize> {
        let format = self.word(at)?;
        let count = usize::from(self.word(at + 2)?);
        // Both formats are sorted by glyph.
        let (mut low, mut high) = (0, count);
        while low < high {
            let middle = (low + high) / 2;
            match format {
                1 => match self.word(at + 4 + 2 * middle)?.cmp(&glyph) {
                    std::cmp::Ordering::Less => low = middle + 1,
                    std::cmp::Ordering::Greater => high = middle,
                    std::cmp::Ordering::Equal => return Some(middle),
                },
                2 => {
                    let range = at + 4 + 6 * middle;
                    let first = self.word(range)?;
                    if glyph < first {
                        high = middle;
                    } else if glyph > self.word(range + 2)? {
                        low = middle + 1;
                    } else {
                        return Some(
                            usize::from(self.word(range + 4)?) + usize::from(glyph - first),
                        );
                    }
                }
                _ => return None,
            }
        }
        None
    }

    /// The ligature the subtable at `at` makes of the start of `run`: its glyph
    /// and how many glyphs it replaces.
    fn ligature(&mut self, at: usize, run: &[u16]) -> Option<(u16, usize)> {
        if self.word(at)? != 1 {
            return None;
        }
        let coverage = self.offset(at, at + 2)?;
        let index = self.coverage(coverage, *run.first()?)?;
        if index >= usize::from(self.word(at + 4)?) {
            return None;
        }
        let set = self.offset(at, at + 6 + 2 * index)?;
        for i in 0..usize::from(self.word(set)?) {
            let ligature = self.offset(set, set + 2 + 2 * i)?;
            let count = usize::from(self.word(ligature + 2)?);
            if count == 0 || count > run.len() {
                continue;
            }
            let matches = (1..count).all(|k| self.word(ligature + 2 + 2 * k) == Some(run[k]));
            if matches {
                return Some((self.word(ligature)?, count));
            }
        }
        None
    }

    fn apply(&mut self, run: &mut Run) -> Option<()> {
        let list = self.offset(0, 8)?;
        for i in 0..usize::from(self.word(list)?) {
            let lookup = self.offset(list, list + 2 + 2 * i)?;
            let kind = self.word(lookup)?;
            if kind != 4 && kind != 7 {
                continue;
            }
            let subtables = usize::from(self.word(lookup + 4)?);
            let mut position = 0;
            while position < run.len() {
                for s in 0..subtables {
                    let mut subtable = self.offset(lookup, lookup + 6 + 2 * s)?;
                    if kind == 7 {
                        if self.word(subtable + 2)? != 4 {
                            continue;
                        }
                        subtable = self.long_offset(subtable, subtable + 4)?;
                    }
                    if let Some((glyph, count)) = self.ligature(subtable, &run[position..]) {
                        run[position] = glyph;
                        run.drain(position + 1..position + count);
                        break;
                    }
                }
                position += 1;
            }
        }
        Some(())
    }
}

/// Replaces glyphs of `run` by the ligatures of `gsub`, lookup by lookup. A
/// table which is cut off or wrong leaves what was not reached as it is.
pub(super) fn ligate(gsub: &[u8], run: &mut Run) {
    let mut table = Table {
        data: gsub,
        budget: BUDGET,
    };
    let _ = table.apply(run);
}
