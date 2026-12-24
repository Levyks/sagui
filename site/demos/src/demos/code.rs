use sagui::prelude::*;

const ORDER: &str = r#"{
  "order": 1182,
  "customer": "Oficina do Porto",
  "lines": [
    { "part": "BR-104", "count": 12 },
    { "part": "VL-118", "count": 1 }
  ],
  "paid": true
}"#;

pub fn view() -> impl View {
    syntax_viewer(ORDER.to_owned()).language(SyntaxLanguage::Json).line_numbers(true)
}
