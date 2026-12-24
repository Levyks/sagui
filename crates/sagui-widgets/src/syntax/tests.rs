use super::*;
use TokenKind as K;

/// The runs of every line of `text`, plain ones left out.
fn spans(language: Language, text: &str) -> Vec<Vec<(&str, TokenKind)>> {
    let mut state = LineState::default();
    text.split('\n')
        .map(|line| {
            let mut out = Vec::new();
            state = language.highlight(line, state, &mut out);
            out.iter()
                .filter(|t| t.kind != K::Plain)
                .map(|t| (&line[t.start..t.end], t.kind))
                .collect()
        })
        .collect()
}

#[test]
fn built_in_tokens_cover_every_byte_of_every_line() {
    let text = "fn a() { \"é漢\" 'x' 'a r#\"z\"# /* c\n */ <a b=\"&amp;\">é</a> @\"v\n\" 1.5e-3 é";
    for language in [RUST, CSHARP, JSON, XML] {
        let mut state = LineState::default();
        for line in text.split('\n') {
            let mut out = Vec::new();
            state = language.highlight(line, state, &mut out);
            let mut at = 0;
            for token in &out {
                assert_eq!(token.start, at, "{language:?} {line:?}");
                assert!(line.is_char_boundary(token.end), "{language:?} {line:?}");
                at = token.end;
            }
            assert_eq!(at, line.len(), "{language:?} {line:?}");
        }
    }
}

#[test]
fn a_dot_belongs_to_a_number_only_before_a_digit_and_once() {
    let numbers = |text| -> Vec<&str> {
        spans(RUST, text)[0]
            .iter()
            .filter(|(_, kind)| *kind == K::Number)
            .map(|(text, _)| *text)
            .collect()
    };
    assert_eq!(
        numbers("PRESETS[1].1.to_vec(); 0..10"),
        ["1", "1", "0", "10"]
    );
    assert_eq!(
        numbers("1.5 1e10 2.5E-3 1_000u64 0xff 0b1010 1.2.3 7.max(2)"),
        [
            "1.5", "1e10", "2.5E-3", "1_000u64", "0xff", "0b1010", "1.2", "3", "7", "2"
        ]
    );
    assert_eq!(numbers("0xe-1"), ["0xe", "1"]);
}

#[test]
fn rust_comments_nest_and_strings_and_comments_go_over_lines() {
    assert_eq!(
        spans(RUST, "/* a /* b */\nstill */ let\n*/ x"),
        [
            vec![("/* a /* b */", K::Comment)],
            vec![("still */", K::Comment), ("let", K::Keyword)],
            vec![],
        ]
    );
    assert_eq!(
        spans(RUST, "let s = \"one\ntwo\" // c"),
        [
            vec![("let", K::Keyword), ("\"one", K::StringLit)],
            vec![("two\"", K::StringLit), ("// c", K::Comment)],
        ]
    );
    assert_eq!(
        spans(RUST, "br##\"a \"# b\nc\"## fn"),
        [
            vec![("br##\"a \"# b", K::StringLit)],
            vec![("c\"##", K::StringLit), ("fn", K::Keyword)],
        ]
    );
}

#[test]
fn rust_lifetimes_are_not_char_literals() {
    assert_eq!(
        spans(RUST, "fn f<'a>(x: &'a str) { 'y' '\\'' b'z' '漢' }")[0],
        [
            ("fn", K::Keyword),
            ("'y'", K::StringLit),
            ("'\\''", K::StringLit),
            ("b'z'", K::StringLit),
            ("'漢'", K::StringLit),
        ]
    );
}

#[test]
fn csharp_and_json_block_comments_and_long_strings_go_over_lines() {
    assert_eq!(
        spans(CSHARP, "var s = @\"a \"\"b\"\"\nc\\\" ; /* d\ne */ new"),
        [
            vec![("var", K::Keyword), ("@\"a \"\"b\"\"", K::StringLit)],
            vec![("c\\\"", K::StringLit), ("/* d", K::Comment)],
            vec![("e */", K::Comment), ("new", K::Keyword)],
        ]
    );
    assert_eq!(
        spans(JSON, "{\"a\\\"b\": true, /* x\n*/ 1}"),
        [
            vec![
                ("\"a\\\"b\"", K::StringLit),
                ("true", K::Keyword),
                ("/* x", K::Comment),
            ],
            vec![("*/", K::Comment), ("1", K::Number)],
        ]
    );
}

#[test]
fn xml_tags_attributes_entities_and_state_across_lines() {
    let lines = spans(
        XML,
        "<?xml version=\"1.0\"?>\n<!-- a\nb --><id x='&lt;\n'>&amp;</id>\n<![CDATA[<x>]]>",
    );
    assert_eq!(
        lines[0],
        [("<?xml version=\"1.0\"?>", K::ProcessingInstruction)]
    );
    assert_eq!(lines[1], [("<!-- a", K::Comment)]);
    assert_eq!(
        lines[2],
        [
            ("b -->", K::Comment),
            ("<id", K::Tag),
            ("x", K::AttrName),
            ("'", K::AttrValue),
            ("&lt;", K::Entity),
        ]
    );
    assert_eq!(
        lines[3],
        [
            ("'", K::AttrValue),
            (">", K::Tag),
            ("&amp;", K::Entity),
            ("</id>", K::Tag),
        ]
    );
    assert_eq!(lines[4], [("<![CDATA[<x>]]>", K::CData)]);
}

#[test]
fn languages_are_equal_by_name_function_and_rules() {
    static RULES: CLike = CLike::EMPTY;
    static OTHER: CLike = CLike {
        capitalized_types: true,
        ..CLike::EMPTY
    };
    assert_eq!(RUST, RUST);
    assert_ne!(RUST, XML);
    assert_ne!(Language::new("a", plain), Language::new("b", plain));
    assert_eq!(Language::c_like("a", &RULES), Language::c_like("a", &RULES));
    assert_ne!(Language::c_like("a", &RULES), Language::c_like("a", &OTHER));
    assert_eq!(Language::default(), PLAIN);
}
