//! The plural rules of Unicode CLDR for some languages. The macro knows which forms
//! each needs.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

pub(crate) fn form(tag: &str, n: f64) -> Form {
    use Form::*;
    let n = n.abs();
    let whole = n.fract() == 0.;
    let language = tag.split('-').next().unwrap_or(tag);
    let (ten, hundred) = (n % 10., n % 100.);
    let teen = (11. ..=14.).contains(&hundred);
    let few = whole && (2. ..=4.).contains(&ten) && !teen;
    let million = whole && n != 0. && n % 1e6 == 0.;
    match language {
        "ja" | "zh" | "ko" | "vi" | "th" | "id" | "ms" => Other,
        // European Portuguese counts zero as many things, Brazilian as one.
        "pt" if tag.eq_ignore_ascii_case("pt-pt") && n == 0. => Other,
        "pt" | "fr" if n < 2. => One,
        "pt" | "fr" | "es" | "it" | "ca" if million => Many,
        "ru" | "uk" | "be" if whole => match () {
            () if ten == 1. && hundred != 11. => One,
            () if few => Few,
            () => Many,
        },
        "pl" if whole => match () {
            () if n == 1. => One,
            () if few => Few,
            () => Many,
        },
        "cs" | "sk" => match () {
            () if !whole => Many,
            () if n == 1. => One,
            () if (2. ..=4.).contains(&n) => Few,
            () => Other,
        },
        "ro" if n != 1. && (!whole || n == 0. || (1. ..=19.).contains(&hundred)) => Few,
        "he" if n == 2. => Two,
        "ar" if whole => match () {
            () if n == 0. => Zero,
            () if n == 1. => One,
            () if n == 2. => Two,
            () if (3. ..=10.).contains(&hundred) => Few,
            () if hundred >= 11. => Many,
            () => Other,
        },
        "ru" | "uk" | "be" | "pl" | "ar" => Other,
        _ if n == 1. => One,
        _ => Other,
    }
}

#[cfg(test)]
mod tests {
    use super::{Form::*, form};

    #[test]
    fn forms_follow_the_language() {
        let of = |tag: &str, all: &[f64]| all.iter().map(|&n| form(tag, n)).collect::<Vec<_>>();
        assert_eq!(of("en", &[0., 1., 2., 1.5]), [Other, One, Other, Other]);
        assert_eq!(
            of("pt-BR", &[0., 1., 1.5, 2., 1e6]),
            [One, One, One, Other, Many]
        );
        assert_eq!(of("pt-PT", &[0., 1., 2.]), [Other, One, Other]);
        assert_eq!(
            of("ru", &[1., 2., 5., 11., 12., 21., 22., 1.5]),
            [One, Few, Many, Many, Many, One, Few, Other]
        );
        assert_eq!(
            of("pl", &[1., 2., 21., 22., 12.]),
            [One, Few, Many, Few, Many]
        );
        assert_eq!(of("cs", &[1., 3., 5., 1.5]), [One, Few, Other, Many]);
        assert_eq!(
            of("ro", &[1., 0., 19., 20., 101.]),
            [One, Few, Few, Other, Few]
        );
        assert_eq!(
            of("ar", &[0., 1., 2., 3., 11., 100.]),
            [Zero, One, Two, Few, Many, Other]
        );
        assert_eq!(of("ja", &[0., 1.]), [Other, Other]);
    }
}
