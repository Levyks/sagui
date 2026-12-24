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
