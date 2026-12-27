//! The characters and words that a person sees in a text, by the rules of Unicode's Annex
//! 29: a letter with its accents, a flag or a family is one character.
//!
//! The crate `unicode-segmentation` does the same with tables of 33 KB, which every program
//! with a text field had. Here they have 5, and the tests compare the two.
mod table;

/// What a character does in a cluster, as the standard names it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cluster {
    Any,
    CR,
    LF,
    Control,
    Extend,
    /// An `Extend` that ties the consonants of some Indic scripts.
    Linker,
    Zwj,
    RegionalIndicator,
    Prepend,
    SpacingMark,
    L,
    V,
    T,
    /// A whole Korean syllable: `LV` or `LVT`.
    Syllable,
    Consonant,
    ExtendedPictographic,
}

/// What a character does in a word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Word {
    Any,
    CR,
    LF,
    Newline,
    Extend,
    Zwj,
    Format,
    RegionalIndicator,
    Katakana,
    HebrewLetter,
    ALetter,
    SingleQuote,
    DoubleQuote,
    MidNumLet,
    MidLetter,
    MidNum,
    Numeric,
    ExtendNumLet,
    WSegSpace,
}

/// Reads the table, and remembers the last run: the characters of a text are mostly of one
/// script.
struct Reader {
    from: u32,
    to: u32,
    class: (Cluster, Word),
}

impl Reader {
    fn new() -> Self {
        let class = (Cluster::Any, Word::Any);
        Self {
            from: 0,
            to: 0,
            class,
        }
    }

    fn class(&mut self, c: char) -> (Cluster, Word) {
        if !(self.from..self.to).contains(&(c as u32)) {
            *self = find(c as u32);
        }
        self.class
    }

    fn cluster(&mut self, c: char) -> Cluster {
        if (' '..='~').contains(&c) {
            Cluster::Any
        } else {
            self.class(c).0
        }
    }
}

#[inline(never)]
fn find(c: u32) -> Reader {
    let mark = table::MARKS.partition_point(|&(first, _)| first <= c) - 1;
    let (mut from, at) = table::MARKS[mark];
    let mut runs = table::RUNS[usize::from(at)..].iter().copied();
    // The last run ends after every character.
    while let Some(run) = runs.next() {
        let mut length = u32::from(run % 7) + 1;
        if length == 7 {
            length = 0;
            let mut shift = 0;
            for part in runs.by_ref() {
                length |= u32::from(part & 127) << shift;
                shift += 7;
                if part < 128 {
                    break;
                }
            }
        }
        let to = from + length;
        if c < to {
            let class = table::CLASSES[usize::from(run / 7)];
            return Reader { from, to, class };
        }
        from = to;
    }
    Reader::new()
}

/// Whether a cluster ends at `at`, inside `text`, with a character on either side.
fn ends(text: &str, at: usize, reader: &mut Reader) -> bool {
    let mut before = text[..at].chars().rev();
    let (Some(last), Some(next)) = (before.next(), text[at..].chars().next()) else {
        return true;
    };
    if last.is_ascii() && next.is_ascii() {
        return (last, next) != ('\r', '\n');
    }
    let classes = (reader.cluster(last), reader.cluster(next));
    classes == (Cluster::Any, Cluster::Any) || parted(text, at, last, classes, reader)
}

/// The rules, for the characters before and after `at`, and their classes.
#[inline(never)]
fn parted(
    text: &str,
    at: usize,
    last: char,
    classes: (Cluster, Cluster),
    reader: &mut Reader,
) -> bool {
    use Cluster::*;
    let mut before = text[..at - last.len_utf8()].chars().rev();
    // A syllable that ends in a vowel takes one more vowel.
    let open = |c: char| (c as u32 - 0xAC00).is_multiple_of(28);
    match classes {
        (CR, LF) => false,
        (CR | LF | Control, _) | (_, CR | LF | Control) => true,
        (L, L | V | Syllable) | (V, V | T) | (T | Syllable, T) => false,
        (Syllable, V) => !open(last),
        (_, Extend | Linker | Zwj | SpacingMark) | (Prepend, _) => false,
        (Extend | Linker | Zwj, Consonant) => {
            let mut linked = false;
            let first = text[..at].chars().rev().find(|&c| {
                let class = reader.cluster(c);
                linked |= class == Linker;
                // The one `Extend` that does not count here.
                !matches!(class, Extend | Linker | Zwj) || c == '\u{200c}'
            });
            !(linked && first.is_some_and(|c| reader.cluster(c) == Consonant))
        }
        (Zwj, ExtendedPictographic) => {
            let first = before
                .map(|c| reader.cluster(c))
                .find(|c| !matches!(c, Extend | Linker));
            first != Some(ExtendedPictographic)
        }
        (RegionalIndicator, RegionalIndicator) => {
            // Two make a flag.
            let flags = before.position(|c| reader.cluster(c) != RegionalIndicator);
            let flags = flags.unwrap_or_else(|| text[..at].chars().count() - 1);
            flags % 2 == 1
        }
        _ => true,
    }
}

/// The end of the cluster that `at` is in, or of the one that starts there.
pub(crate) fn cluster_end(text: &str, at: usize) -> usize {
    end_from(text, at, &mut Reader::new())
}

fn end_from(text: &str, at: usize, reader: &mut Reader) -> usize {
    let mut chars = text[at..].char_indices().map(|(i, _)| at + i).skip(1);
    chars.find(|&i| ends(text, i, reader)).unwrap_or(text.len())
}

/// The start of the cluster that `at` is in, or of the one that ends there.
pub(crate) fn cluster_start(text: &str, at: usize) -> usize {
    let mut reader = Reader::new();
    let mut chars = text[..at].char_indices().rev().map(|(i, _)| i);
    (chars.find(|&i| i == 0 || ends(text, i, &mut reader))).unwrap_or(0)
}

/// Whether `at` is not inside a cluster.
pub(crate) fn is_edge(text: &str, at: usize) -> bool {
    at == 0 || at == text.len() || ends(text, at, &mut Reader::new())
}

/// The clusters of `text`, each with its place in bytes.
pub(crate) fn clusters(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let (mut at, mut reader) = (0, Reader::new());
    std::iter::from_fn(move || {
        let start = at;
        at = end_from(text, start, &mut reader);
        (start < at).then(|| (start, &text[start..at]))
    })
}

/// The words of `text` and what is between them, by the default rules of the standard.
pub(crate) fn words(text: &str) -> Vec<&str> {
    use Word::*;
    let letter = |word| matches!(word, ALetter | HebrewLetter);
    // What extends a character has its class, and ends no word.
    let mut parts = Vec::<(usize, char, Word)>::new();
    let mut previous = Any;
    // Whether nothing may come between a part and the one before.
    let mut glued = Vec::new();
    let mut reader = Reader::new();
    for (i, c) in text.char_indices() {
        let (kind, word) = reader.class(c);
        let extends = matches!(word, Extend | Format | Zwj);
        let joined = previous == Zwj && kind == Cluster::ExtendedPictographic;
        let after_break = parts
            .last()
            .is_none_or(|part| matches!(part.2, CR | LF | Newline));
        if !extends || after_break {
            glued.push(joined || previous == WSegSpace && word == WSegSpace);
            parts.push((i, c, word));
        }
        previous = word;
    }
    let of = |i: usize| parts.get(i).map_or(Any, |part| part.2);
    let mut out = Vec::new();
    let (mut start, mut flags) = (0, 0);
    for (i, &(at, ..)) in parts.iter().enumerate().skip(1) {
        let (last, next) = (of(i - 1), of(i));
        flags = if last == RegionalIndicator {
            flags + 1
        } else {
            0
        };
        let quote = |word| matches!(word, SingleQuote | MidNumLet);
        let within = |edge: fn(Word) -> bool, middle: &dyn Fn(Word) -> bool| {
            let around = |i: usize| i > 0 && edge(of(i - 1)) && middle(of(i)) && edge(of(i + 1));
            around(i) || around(i - 1)
        };
        let joined = match (last, next) {
            (CR, LF) => true,
            (CR | LF | Newline, _) | (_, CR | LF | Newline) => false,
            _ if glued[i] => true,
            (HebrewLetter, SingleQuote) => true,
            (ALetter | HebrewLetter | Numeric, ALetter | HebrewLetter | Numeric)
            | (Katakana, Katakana)
            | (ALetter | HebrewLetter | Numeric | Katakana | ExtendNumLet, ExtendNumLet)
            | (ExtendNumLet, ALetter | HebrewLetter | Numeric | Katakana) => true,
            (RegionalIndicator, RegionalIndicator) => flags % 2 == 1,
            _ => {
                within(letter, &|word| word == MidLetter || quote(word))
                    || within(|word| word == HebrewLetter, &|word| word == DoubleQuote)
                    || within(|word| word == Numeric, &|word| {
                        word == MidNum || quote(word)
                    })
            }
        };
        if !joined {
            out.push(&text[start..at]);
            start = at;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_segmentation::{GraphemeCursor, UNICODE_VERSION, UnicodeSegmentation};

    #[track_caller]
    fn same(text: &str) {
        let ours: Vec<_> = clusters(text).collect();
        let theirs: Vec<_> = text.grapheme_indices(true).collect();
        assert_eq!(ours, theirs, "{}", text.escape_unicode());
        for (i, _) in text.char_indices() {
            let edge = GraphemeCursor::new(i, text.len(), true).is_boundary(text, 0);
            assert_eq!(
                is_edge(text, i),
                edge.unwrap(),
                "{i} of {}",
                text.escape_unicode()
            );
        }
        let last = text.graphemes(true).next_back().map_or(0, str::len);
        assert_eq!(cluster_start(text, text.len()), text.len() - last);
        // For a letter that is an emoji too, such as \u{2139}, the crate forgets that it is
        // a letter once a joiner follows.
        let emoji_letter = (Cluster::ExtendedPictographic, Word::ALetter);
        if !text.chars().any(|c| find(c as u32).class == emoji_letter) {
            let theirs: Vec<_> = text.split_word_bounds().collect();
            assert_eq!(words(text), theirs, "words of {}", text.escape_unicode());
        }
    }

    /// Newer data would only make characters differ that the older had not.
    fn same_unicode() -> bool {
        UNICODE_VERSION == table::UNICODE
    }

    #[test]
    fn texts_are_cut_as_the_crate_cuts_them() {
        for text in [
            "",
            "a",
            "e\u{301}a",
            "\r\n\n\r a\tb",
            "can't stop, won't 3.14 1,000.5 a.b x_1 _",
            "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{1f1e7}\u{1f1f7}\u{1f1f5}\u{1f1f9}\u{1f1e6}!",
            "\u{1f44b}\u{1f3fd}\u{200d}a \u{263a}\u{fe0f}",
            "\u{d55c}\u{ad6d}\u{c5b4} \u{1112}\u{1161}\u{11ab}",
            "\u{939}\u{93f}\u{928}\u{94d}\u{926}\u{940} \u{915}\u{94d}\u{200d}\u{937}",
            "\u{05d0}\"\u{05d1}' \u{05d0}'",
            "\u{30ab}\u{30bf}\u{30ab}\u{30ca} \u{6f22}\u{5b57}",
            "  \u{300} \u{200d} ",
        ] {
            same(text);
        }
    }

    #[test]
    fn every_character_is_cut_as_the_crate_cuts_it() {
        if !same_unicode() {
            return;
        }
        // One of each class around it tells the classes apart.
        let around = [
            "a",
            "1",
            "\u{301}",
            "\u{200d}",
            "\u{1f600}",
            "\u{1f1e6}",
            "\u{1100}",
            "\u{1161}",
            "\u{11a8}",
            "\u{ac00}",
            "\u{ac01}",
            "\u{915}",
            "\u{94d}",
            "\u{5d0}",
            "'",
            ".",
            ",",
            ":",
            "_",
            " ",
            "\"",
            "\u{30ab}",
            "\u{600}",
            "\n",
        ];
        let step = if cfg!(debug_assertions) { 13 } else { 1 };
        // With a different start in each part, so that short runs are seen.
        for c in (0..0x110000_u32).step_by(step).filter_map(char::from_u32) {
            if step > 1
                && find(c as u32).class == (Cluster::Any, Word::Any)
                && !(c as u32).is_multiple_of(7)
            {
                continue;
            }
            let mut text = String::new();
            for other in around {
                text.extend([other, c.encode_utf8(&mut [0; 4]), other]);
            }
            same(&text);
        }
    }

    #[test]
    fn random_texts_are_cut_as_the_crate_cuts_them() {
        if !same_unicode() {
            return;
        }
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut random = |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % below as u64) as usize
        };
        // Characters of every class, as many of each.
        let mut kinds = vec![Vec::new(); table::CLASSES.len()];
        for c in (0..0x110000_u32).filter_map(char::from_u32) {
            let class = find(c as u32).class;
            let kind = &mut kinds[table::CLASSES.iter().position(|&c| c == class).unwrap()];
            if kind.len() < 300 {
                kind.push(c);
            }
        }
        for _ in 0..if cfg!(debug_assertions) {
            20_000
        } else {
            1_000_000
        } {
            let few = [
                random(kinds.len()),
                random(kinds.len()),
                random(kinds.len()),
            ];
            let text: String = (0..random(12))
                .map(|_| {
                    let kind = &kinds[few[random(3)]];
                    kind[random(kind.len())]
                })
                .collect();
            same(&text);
        }
    }
}
