use sagui_site_demos::demos::workspace::turtle::{draw, tidy};

fn problems(source: &str) -> Vec<(usize, String)> {
    draw(source).problems.into_iter().map(|p| (p.line, p.text)).collect()
}

#[test]
fn it_walks_and_turns() {
    let drawing = draw("repeat 4 { forward 10 right 90 }");
    assert_eq!(drawing.problems, []);
    assert_eq!(drawing.lines.len(), 4);
    let end = drawing.lines[3].to;
    assert!(
        end.0.abs() < 1e-9 && end.1.abs() < 1e-9,
        "a square ends where it began: {end:?}"
    );
    assert_eq!(draw("up forward 5 down forward 2 + 3 * 2").lines[0].to, (0.0, -13.0));
}

#[test]
fn mistakes_say_what_and_where() {
    assert_eq!(
        problems("forward 10\nfoward 10\nforward 5"),
        [(1, "“foward” is not something the turtle knows".into())]
    );
    assert_eq!(
        problems("repeat 3 {\nforward 1"),
        [(0, "this “{” is never closed".into())]
    );
    assert_eq!(problems("forward"), [(0, "expected a number here".into())]);
    assert_eq!(problems("forward size"), [(0, "“size” has no value yet".into())]);
    assert_eq!(problems("}"), [(0, "nothing is open for this “}”".into())]);
    // What comes before a mistake is still drawn.
    assert_eq!(draw("forward 1\nforward 1 / 0").lines.len(), 1);
}

#[test]
fn nothing_typed_can_hang_or_crash() {
    assert_eq!(problems("to a() { a() }\na()")[0].1, "“a” keeps calling itself");
    assert_eq!(problems("repeat 99999999 { }")[0].1, "this never seems to end");
    assert_eq!(problems("repeat 99999999 { forward 1 }")[0].1, "more than 20000 lines");
    let all = include_str!("../src/demos/workspace/files/flower.turtle");
    for end in 0..all.len() {
        draw(&all[..end]);
        draw(&all[end..]);
    }
    for odd in [
        "let",
        "let =",
        "to",
        "to a(",
        "a(,",
        "if 1",
        "if 1 = 2 {",
        "color",
        "(((",
        "é ñ 日本 {",
        "1.2.3",
        "- - 4",
        "repeat -5 {}",
    ] {
        draw(odd);
    }
}

#[test]
fn the_files_have_no_problems() {
    for file in ["flower", "tree", "snowflake", "spiral"] {
        let source =
            std::fs::read_to_string(format!("src/demos/workspace/files/{file}.turtle"))
                .unwrap()
                .replace('\r', "");
        let drawing = draw(&source);
        assert_eq!(drawing.problems, [], "{file}");
        assert!(drawing.lines.len() > 50, "{file}");
        assert_eq!(tidy(&source), source, "{file} is tidy");
        assert_eq!(tidy(&source.replace("    ", " ")), source);
    }
}
