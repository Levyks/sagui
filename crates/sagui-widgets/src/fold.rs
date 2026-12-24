//! Text compared without case or accents, as searching does.

use std::ops::Range;

/// A character in lower case without its accent. Combining marks vanish.
fn fold_char(c: char) -> impl Iterator<Item = char> {
    c.to_lowercase().filter_map(|c| {
        Some(match c {
            '\u{300}'..='\u{36f}' => return None,
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
            // The sigma that ends a word, as lower casing a whole text writes it.
            'ς' => 'σ',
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

/// `text` as the built-in searches compare it: lowercase, without accents.
pub fn fold(text: &str) -> String {
    // Most labels, and a long list is folded on every keystroke.
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    text.chars().flat_map(fold_char).collect()
}

/// Whether every word of `query` is somewhere in `text`, in any order, ignoring
/// case and accents. Each word needs letters of its own, so "zoom o" finds "Zoom
/// out" and not "Zoom in". A query with no words matches any text. The search of
/// `list`, `tree`, `table`, `select` and the command palette works this way.
pub fn matches_words(text: &str, query: &str) -> bool {
    has_words(&fold(text), &fold(query))
}

/// [`matches_words`] for text that went through [`fold`] already.
pub(crate) fn has_words(text: &str, query: &str) -> bool {
    if !query.split_whitespace().all(|word| text.contains(word)) {
        return false;
    }
    // One word, or the words as they were typed.
    if text.contains(query.trim()) {
        return true;
    }
    let mut words: Vec<&str> = query.split_whitespace().collect();
    // The longest first: they have the fewest places to go.
    words.sort_by_key(|word| std::cmp::Reverse(word.len()));
    let mut taken: Vec<Range<usize>> = Vec::with_capacity(words.len());
    words.into_iter().all(|word| {
        let free = text.match_indices(word).map(|(at, _)| at..at + word.len());
        let mut free = free.filter(|m| taken.iter().all(|t| m.end <= t.start || t.end <= m.start));
        match free.next() {
            Some(place) => {
                taken.push(place);
                true
            }
            None => false,
        }
    })
}

/// The bytes of `text` to mark for `query`, when `text` matches it.
pub(crate) fn find(text: &str, query: &str) -> Option<Range<usize>> {
    matches_words(text, query).then(|| find_part(text, query))?
}

/// The bytes of `text` that are the query, or else the first of its words that
/// `text` has, ignoring case and accents.
pub(crate) fn find_part(text: &str, query: &str) -> Option<Range<usize>> {
    let query = fold(query);
    let wanted = query.trim();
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
    let (start, len) = std::iter::once(wanted)
        .chain(wanted.split_whitespace())
        .find_map(|part| Some((folded.find(part)?, part.len())))?;
    let end = start + len;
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
        // The whole query when it is there, or else its first word.
        assert_eq!(find("red apple pie", "apple pie"), Some(4..13));
        assert_eq!(find("red apple pie", "pie red"), Some(10..13));
        assert_eq!(find("red apple", "apple pie"), None);
        assert_eq!(find_part("red apple", "pie apple"), Some(4..9));
    }

    #[test]
    fn each_word_needs_letters_of_its_own() {
        assert!(matches_words("Zoom out", "zoom o"));
        assert!(!matches_words("Zoom in", "zoom o"));
        assert!(matches_words("Zoom out", "out zoom"));
        assert!(matches_words("São Paulo, Brasil", "bra sao"));
        assert!(matches_words("New New York", "new new"));
        assert!(!matches_words("New York", "new new"));
        assert!(matches_words("anything", "  "));
    }
}
