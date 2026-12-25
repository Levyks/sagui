//! Which of an application's languages is the closest to those of its user.

/// The language that comes closest to what a user wants, as a place in `available`.
/// Both are BCP 47 tags, or names such as `pt_br`; `wanted` is in the user's order.
///
/// Each wanted language is tried in turn: the same tag, then the same language in
/// another country, the likely one first. Another script, such as Simplified for
/// Traditional Chinese, comes only after all of the user's languages have failed.
///
/// ```
/// use sagui_core::localization::closest;
/// let app = ["en", "pt-BR"];
/// assert_eq!(closest(&["pt-PT"], &app), Some(1));
/// assert_eq!(closest(&["fr", "pt-PT", "en"], &app), Some(1));
/// assert_eq!(closest(&["ja"], &app), None);
/// ```
pub fn closest(wanted: &[impl AsRef<str>], available: &[impl AsRef<str>]) -> Option<usize> {
    let available: Vec<_> = available.iter().map(|tag| Tag::new(tag.as_ref())).collect();
    let wanted: Vec<_> = wanted.iter().map(|tag| Tag::new(tag.as_ref())).collect();
    find(&wanted, &available)
}

fn find(wanted: &[Tag<'_>], available: &[Tag<'_>]) -> Option<usize> {
    let best = |wanted: &Tag<'_>, any_script: bool| {
        let near = available.iter().enumerate().filter_map(|(at, tag)| {
            let distance = wanted.distance(tag)?;
            (any_script || wanted.same_script(tag)).then_some((distance, at))
        });
        near.min().map(|(_, at)| at)
    };
    wanted
        .iter()
        .find_map(|tag| best(tag, false))
        .or_else(|| wanted.iter().find_map(|tag| best(tag, true)))
}

struct Tag<'a> {
    language: &'a str,
    /// Empty where it is neither given nor worked out.
    script: &'a str,
    region: &'a str,
    /// Whether the tag names its region.
    regional: bool,
}

fn one_of(text: &str, all: &[&str]) -> bool {
    all.iter().any(|one| one.eq_ignore_ascii_case(text))
}

/// The languages this file knows something about, in lower case, by their new names.
fn known(language: &str) -> &str {
    const NAMES: [(&str, &str); 16] = [
        ("iw", "he"),
        ("in", "id"),
        ("ji", "yi"),
        ("no", "nb"),
        ("nb", "nb"),
        ("nn", "nn"),
        ("en", "en"),
        ("es", "es"),
        ("pt", "pt"),
        ("fr", "fr"),
        ("de", "de"),
        ("zh", "zh"),
        ("sr", "sr"),
        ("nl", "nl"),
        ("it", "it"),
        ("sv", "sv"),
    ];
    let found = NAMES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(language));
    found.map_or(language, |(_, name)| name)
}

impl<'a> Tag<'a> {
    fn new(tag: &'a str) -> Self {
        let mut parts = tag.split(['-', '_']);
        let language = known(parts.next().unwrap_or(""));
        let (mut script, mut region) = ("", "");
        for part in parts {
            let letters = part.bytes().all(|c| c.is_ascii_alphabetic());
            match part.len() {
                // Extensions follow, such as a calendar.
                1 => break,
                4 if letters && script.is_empty() => script = part,
                2 if letters && region.is_empty() => region = part,
                3 if region.is_empty() && part.bytes().all(|c| c.is_ascii_digit()) => region = part,
                _ => {}
            }
        }
        if script.is_empty() {
            script = match language {
                "zh" if one_of(region, &["TW", "HK", "MO"]) => "Hant",
                "zh" => "Hans",
                "sr" if one_of(region, &["ME"]) => "Latn",
                "sr" => "Cyrl",
                _ => "",
            };
        }
        let regional = !region.is_empty();
        if !regional {
            region = likely_region(language, script);
        }
        Self {
            language,
            script,
            region,
            regional,
        }
    }

    fn same_script(&self, other: &Self) -> bool {
        self.script.is_empty()
            || other.script.is_empty()
            || self.script.eq_ignore_ascii_case(other.script)
    }

    /// Countries that write alike, and whether this one stands for the others.
    fn group(&self) -> (u8, bool) {
        let is = |all: &[&str]| one_of(self.region, all);
        match self.language {
            "en" if is(&["US", "PR", "GU", "VI", "AS", "MP", "UM", "PH", "LR"]) => (0, is(&["US"])),
            "en" => (1, is(&["GB", "001"])),
            "es" if is(&["ES", "GQ", "EA", "IC"]) => (0, is(&["ES"])),
            "es" => (1, is(&["419"])),
            "pt" if is(&["BR"]) => (0, true),
            "pt" => (1, is(&["PT"])),
            "fr" if is(&["CA"]) => (1, true),
            "zh" if is(&["HK", "MO"]) => (1, is(&["HK"])),
            language => (0, is(&[likely_region(language, self.script)])),
        }
    }

    /// How far `other` is, or `None` for another language. Less is closer.
    fn distance(&self, other: &Self) -> Option<u8> {
        if !self.language.eq_ignore_ascii_case(other.language) {
            let norwegian = |tag: &Self| matches!(tag.language, "nb" | "nn");
            return (norwegian(self) && norwegian(other)).then_some(7);
        }
        if self.region.eq_ignore_ascii_case(other.region) {
            return Some(u8::from(self.regional != other.regional));
        }
        let ((mine, _), (theirs, leads)) = (self.group(), other.group());
        Some(if mine == theirs && !self.region.is_empty() {
            if leads { 2 } else { 3 }
        } else if !other.regional {
            4
        } else if one_of(other.region, &[likely_region(other.language, other.script)]) {
            5
        } else {
            6
        })
    }
}

/// The country meant by a tag without one.
fn likely_region(language: &str, script: &str) -> &'static str {
    match language {
        "en" => "US",
        "es" => "ES",
        "pt" => "BR",
        "fr" => "FR",
        "de" => "DE",
        "nl" => "NL",
        "it" => "IT",
        "sv" => "SE",
        "sr" => "RS",
        "zh" if script.eq_ignore_ascii_case("Hant") => "TW",
        "zh" => "CN",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::closest;

    fn pick<'a>(wanted: &[&str], available: &[&'a str]) -> Option<&'a str> {
        closest(wanted, available).map(|at| available[at])
    }

    #[test]
    fn another_country_comes_before_another_language() {
        assert_eq!(pick(&["pt-PT"], &["en", "pt-BR"]), Some("pt-BR"));
        assert_eq!(
            pick(&["fr", "pt-PT", "en"], &["en", "pt-BR"]),
            Some("pt-BR")
        );
        assert_eq!(pick(&["fr", "ja"], &["en", "pt-BR"]), None);
        assert_eq!(pick(&[], &["en"]), None);
        assert_eq!(pick(&["en"], &[]), None);
        assert_eq!(pick(&["", "de"], &["en", "de"]), Some("de"));
    }

    #[test]
    fn the_likely_country_wins() {
        assert_eq!(pick(&["es-MX"], &["es-ES", "es-419"]), Some("es-419"));
        assert_eq!(pick(&["es-MX"], &["es-ES", "es-AR"]), Some("es-AR"));
        assert_eq!(pick(&["es-MX"], &["es-ES", "es"]), Some("es"));
        assert_eq!(pick(&["en-AU"], &["en-US", "en-GB"]), Some("en-GB"));
        assert_eq!(pick(&["en"], &["en-GB", "en-US"]), Some("en-US"));
        assert_eq!(pick(&["pt-AO"], &["pt-BR", "pt-PT"]), Some("pt-PT"));
        assert_eq!(pick(&["pt"], &["pt-PT", "pt-BR"]), Some("pt-BR"));
        assert_eq!(pick(&["pt-BR"], &["pt", "pt-BR"]), Some("pt-BR"));
        assert_eq!(pick(&["de-AT"], &["de-CH", "de-DE"]), Some("de-DE"));
        assert_eq!(pick(&["pl-PL"], &["en", "pl"]), Some("pl"));
    }

    #[test]
    fn another_script_is_the_last_resort() {
        assert_eq!(pick(&["zh-TW", "en"], &["en", "zh-CN"]), Some("en"));
        assert_eq!(pick(&["zh-TW"], &["en", "zh-CN"]), Some("zh-CN"));
        assert_eq!(pick(&["zh-HK"], &["zh-CN", "zh-TW"]), Some("zh-TW"));
        assert_eq!(pick(&["zh-Hant"], &["zh-CN", "zh-TW"]), Some("zh-TW"));
        assert_eq!(pick(&["zh-SG"], &["zh-TW", "zh-Hans"]), Some("zh-Hans"));
        assert_eq!(pick(&["sr-Latn-RS", "en"], &["en", "sr"]), Some("en"));
        assert_eq!(pick(&["en-Latn-US"], &["de", "en-US"]), Some("en-US"));
    }

    #[test]
    fn spelling_and_old_names() {
        assert_eq!(pick(&["PT_br"], &["en", "pt-BR"]), Some("pt-BR"));
        assert_eq!(pick(&["iw-IL"], &["en", "he"]), Some("he"));
        assert_eq!(pick(&["in"], &["en", "id-ID"]), Some("id-ID"));
        assert_eq!(pick(&["no"], &["en", "nn", "nb"]), Some("nb"));
        assert_eq!(pick(&["nn-NO"], &["en", "no"]), Some("no"));
        assert_eq!(pick(&["de-DE-u-co-phonebk"], &["en", "de"]), Some("de"));
    }
}
