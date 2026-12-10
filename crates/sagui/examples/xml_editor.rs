//! XML template editor + read-only highlighted response view.
//!
//! The top box is an editable SOAP template with XML highlighting and
//! `{{placeholder}}` coloring; the bottom box is a read-only, selectable, copyable view
//! of the template with placeholders substituted (as you would show a SOAP response).
//!
//! Run with: cargo run --example xml_editor
//! Native GDI: cargo run -p sagui --no-default-features --features gdi,a11y,locale-en --example xml_editor

use sagui::prelude::*;

const TEMPLATE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/">
  <soap:Body>
    <!-- Placeholders are filled from the values on the right -->
    <DoCommandRequest id="{{requestId}}" priority='high'>
      <Meter>{{meterId}}</Meter>
      <Note><![CDATA[ raw <text> & stuff ]]></Note>
      <Escaped>a &lt; b &amp;&amp; c &gt; d</Escaped>
    </DoCommandRequest>
  </soap:Body>
</soap:Envelope>"#;

fn render(template: &str, request_id: &str, meter_id: &str) -> String {
    template
        .replace("{{requestId}}", request_id)
        .replace("{{meterId}}", meter_id)
}

fn main() {
    App::new()
        .title("sagui — XML editor")
        .size(820.0, 640.0)
        .run(|| {
            let template = RwSignal::new(TEMPLATE.to_owned());
            let request_id = RwSignal::new("42".to_owned());
            let meter_id = RwSignal::new("MTR-0001".to_owned());
            let wrap = RwSignal::new(false);
            let rendered = RwSignal::new(String::new());
            let refresh =
                move || rendered.set(render(&template.get(), &request_id.get(), &meter_id.get()));
            refresh();

            vstack((
                label("Template (editable, Ctrl+Z/Y, Shift+wheel scrolls sideways)"),
                multi_line_text_box(template)
                    .language(SyntaxLanguage::Xml)
                    .line_numbers(true)
                    .word_wrap(move || wrap.get())
                    .font_size(13.0)
                    .size(780.0, 260.0),
                hstack((
                    label("requestId"),
                    text_box(request_id).width(120.0),
                    label("meterId"),
                    text_box(meter_id).width(160.0),
                    toggle_switch("Word wrap", wrap),
                    button("Render").on_click(move |_| refresh()),
                ))
                .spacing(10.0),
                label("Rendered (read-only: select, Ctrl+A, Ctrl+C, right-click Copy)"),
                multi_line_text_box(rendered)
                    .language(SyntaxLanguage::Xml)
                    .read_only(true)
                    .line_numbers(true)
                    .word_wrap(move || wrap.get())
                    .font_size(13.0)
                    .size(780.0, 220.0),
            ))
            .spacing(8.0)
            .padding(16.0)
        });
}
