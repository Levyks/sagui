# Forms and writable bindings

[The team member example](../examples/form.rs) combines typed field projections, an enabled action, validation, Enter submission and an unsaved-changes close guard. Run it with `cargo run -p sagui --example form`.

## Edit an existing model

```rust
use sagui::prelude::*;

struct Contact {
    email: String,
    newsletter: bool,
}

fn contact_editor(contact: Signal<Contact>) -> impl View {
    let state = FormState::new();
    let saved = signal(false);

    form![
        text_input(field!(contact.email))
            .label("Email")
            .hint("Used for account recovery")
            .required()
            .validate(|s| if s.contains('@') {
                Ok(())
            } else {
                Err("Enter an email address")
            }),
        checkbox("Newsletter", field!(contact.newsletter)),
        row![spacer(), reset_button("Reset"), submit_button("Save")]
            .gap(8)
            .fill_width(),
        show(saved, text("Saved")),
    ]
    .state(state)
    .on_submit(move || saved.set(true))
}
```

`field!(contact.email)` is a projection. It generates shared and mutable accessors and works for nested fields such as `field!(account.contact.email)`. Editing one projected field does not clone the entire model. The binding filters updates to unrelated fields through a memo. Use `contact.slice(|c| &c.email, |c| &mut c.email)` for an explicit projection.

The function `field("Start date", date_picker(date))` is a visible label and accessible name for an arbitrary input. The macro `field!(…)` connects a value. A text, password or numeric editor also accepts a reactive label directly, for example `.label(move || localized_name.get())`. The label, hint, required state and visible validation error travel with the same semantic control.

A writable control accepts a value implementing `Bind<T>`, and so do `popup`, `expander`, tabs, `navigation_view` and the splitters. A signal takes the direct path. Passing a `ValidatedSignal<T>` or a reference to one automatically supplies its error. A read-only signal cannot be used as an editable binding. Wrap a tracked reader and a writer for an application-specific conversion.

```rust
let cents = signal(125);
let price = Binding::new(
    move || cents.get() as f64 / 100.0,
    move |dollars: f64| cents.set((100.0 * dollars).round() as i32),
);
number_input(price).label("Price").decimals(2).range(0.0, 1_000_000.0)
```

## Numbers

`number_input` edits `i32`, `i64`, `u8`, `u16`, `u32`, `u64`, `usize`, `f32`, `f64` or an `Option` of one of them. Only an `Option` can be left empty; any other type gets its last value back when an empty field loses the focus.

There is no range unless you set one, only the limits of the type. A typed value outside the range is written as typed, shown with an error and blocks submission. One the type cannot hold, such as 300 in a `u8`, is refused with the same error, and the value goes back to what it was before typing. With `.clamp(true)` it is brought into range when the field is committed instead. The minus and plus buttons and the arrow keys always stay in range.

Display and typing follow the decimal and thousands separators of the app locale. Turn grouping off with `.grouping(false)` for years, ports and identifiers.

```rust
let price = signal(None::<f64>);
number_input(price)
    .label("Price")
    .prefix("R$")
    .decimals(2)
    .range(0.0, 1_000_000.0)
```

## Text fields

Text, password and number fields take views at both ends: `.start(view)`, `.end(view)` and the shorthands `.icon(icon)`, `.prefix(text)` and `.suffix(text)`. A button placed there keeps its own clicks and focus. Text and icons pass clicks to the editor.

- `.read_only(true)` can be focused, selected and copied but not edited.
- `.max_length(n)` counts grapheme clusters, so an emoji is one. Typing and pasting stop there, but text that the application writes may be longer: it is shown whole, the count reads for instance "12/10", and it is not an error unless a validator says so. `.show_count()` shows the count under the field.
- `.accept(|c| c.is_ascii_digit())` drops other characters, typed or pasted.
- `.mask("000.000.000-00")` on a text input shows the literals and binds only what was typed. `0` is a digit, `A` a letter and `*` either. Validate the raw value to reject incomplete input.

A multiline editor takes `.max_length(n)`, `.show_count()` and `.rows(min, max)`, which makes it grow with its text and scroll beyond `max` rows. It wraps long lines; `.word_wrap(false)` keeps them and scrolls sideways. It is a plain text field: for code, see [below](#code).

The Show button of a password input is a tab stop; the clear button is not. A read-only field has a quieter outline and no clear or step buttons.

Number, date and time fields take `.read_only(..)` too: they can be focused and copied, the calendar does not open, and keys and the wheel change nothing. Number fields take `.placeholder(..)`, and `time_input` also has `.clearable()`, `.placeholder(..)`, `.min(..)` and `.max(..)`, which work as on `date_picker`: a time outside the limits is kept and shown as an error.

```rust
let cpf = signal(String::new());
text_input(cpf)
    .label("CPF")
    .mask("000.000.000-00")
    .validate(|raw| if raw.len() == 11 { Ok(()) } else { Err("Incomplete") })
```

## Code

`code_box` edits or shows code: monospace, line numbers (`.line_numbers(false)` hides them), lines that keep their length, and highlighting by `.language(..)`, which also takes a signal. The languages that come with sagui are `syntax::PLAIN` (the default), `JSON`, `XML`, `RUST`, `CSHARP` and `PROTOBUF`. Only the ones an application names are part of its binary. `.highlight_placeholders(true)` also colours `{{name}}`, and `.tab_width(n)` sets the columns between tab stops.

What you pass decides whether the box can be edited:

| Passed | |
| --- | --- |
| `RwSignal<String>`, `Binding<String>`, a store field, `ValidatedSignal<String>` | edited |
| `&str`, `String`, a closure returning `String`, `Memo<String>`, `ReadSignal<String>` | shown, read-only |

So `code_box(text)` can be typed in and `code_box(move || text.get())` cannot. A shown box still selects, copies and scrolls. A closure runs again only when a signal it reads changes.

In a box that is edited, Enter starts the new line with the indentation of the current one, one level deeper after an opening bracket in `RUST`, `CSHARP` and `JSON`. Tab indents to the next tab stop, or every selected line, and Shift+Tab takes a level off. One level is `.tab_width` spaces, or a tab character in a text already indented with tabs. To leave by keyboard, press Escape and then Tab. Tab also moves on when the focus has just come in by Tab, so tabbing through a form never changes the code. `.tab_indents(false)` gives Tab back to the focus. `multi_line_text_box` does none of this.

```rust
let body = signal(String::from("{\n  \"on\": true\n}"));
col![
    code_box(body).language(syntax::JSON),
    code_box("cargo add sagui").line_numbers(false),
]
```

## Your own language

A `Language` is a name and a function that highlights one line. It gets the state the line starts in and returns the state the next one starts in, so a comment or a string can go over several lines: `LineState` holds one number, 0 at the top of the document. Positions are byte offsets in the line. What a function reports is checked, so a wrong range or two that overlap never break the box.

For a language with keywords, comments and quoted strings, describe it with `CLike` and skip the function.

```rust
use sagui::prelude::syntax::{CLike, Language, LineState, Quote, Token, TokenKind};

/// `# comments`, `[section]` headers and `key = value`.
fn ini(line: &str, state: LineState, out: &mut Vec<Token>) -> LineState {
    let text = line.trim_start();
    let start = line.len() - text.len();
    if text.starts_with('#') {
        out.push(Token::new(start..line.len(), TokenKind::Comment));
    } else if text.starts_with('[') {
        out.push(Token::new(start..line.len(), TokenKind::TypeName));
    } else if let Some(equals) = line.find('=') {
        out.push(Token::new(start..equals, TokenKind::AttrName));
        out.push(Token::new(equals + 1..line.len(), TokenKind::StringLit));
    }
    state
}

const INI: Language = Language::new("ini", ini);

static SQL_RULES: CLike = CLike::EMPTY
    .keywords(&["from", "select", "where"])
    .line_comment("--")
    .block_comment("/*", "*/")
    .quotes(&[Quote::new("'", "'").doubled()]);

// Enter after `(` indents one level more.
const SQL: Language = Language::c_like("sql", &SQL_RULES).indent_after("(");

fn settings(text: Signal<String>) -> impl View {
    code_box(text).language(INI)
}

fn query() -> impl View {
    code_box("select name from users -- all of them").language(SQL)
}
```

## Selection, edits and scrolling from the application

A `TextHandle`, made with `text_handle()` and attached with `.text_handle(h)`, works with `text_box`, `multi_line_text_box` and `code_box`. It reads the selection (`h.selection()`, byte offsets) and whether there is something to undo or redo, and it selects, inserts, replaces, undoes, redoes, scrolls to a line and reveals a position. What it edits is one undo step and calls `on_change`, as if the user had done it; writing the signal instead clears the undo history. No request takes the focus, so a toolbar button keeps it.

`replace_all` keeps the caret and the scroll position, so formatting a document does not jump to its end. `replace` keeps a selection outside the replaced range on the same text. Only `insert` is cut to `max_length`, like a paste. Like typing and pasting, `insert` stops at `max_length`; `replace`, `replace_all` and writing the signal may go past it. On a read-only or disabled box the edits, `undo` and `redo` do nothing, while selecting and scrolling still work.

```rust
/// Puts each field of a flat object on its own line.
fn format_json(source: &str) -> String {
    source.replace(',', ",\n")
}

fn json_editor(json: Signal<String>) -> impl View {
    let editor = text_handle();
    col![
        row![
            button("Format JSON")
                .on_click(move || editor.replace_all(format_json(&json.get()))),
            button("Undo")
                .enabled(move || editor.can_undo())
                .on_click(move || editor.undo()),
            button("Redo")
                .enabled(move || editor.can_redo())
                .on_click(move || editor.redo()),
        ],
        code_box(json).language(syntax::JSON).text_handle(editor),
    ]
}
```

## Input height

Text, password and number inputs keep the height of their label, editor and message. When a grid row or a stretched stack is taller, the spare space stays below the message, so an error in one cell does not resize the editor beside it. `.height(..)` sets the height of the whole input, label and message included, and the editor takes what is left. Multiline editors fill the height they are given.

A box with `.rows(min, max)` follows its text instead. One row of it is as high as an input at the theme's density, with the text on the same line as in a `text_input` beside it.

## Fields and buttons on one row

A field is taller than a button: it has a label above the box, and a hint or an error below it. In a plain `row!`, a button beside a labelled field stands beside its box. For a row of several fields and other views, `.align_controls()` places all of them so that the middles of their boxes line up. Labels stand above, messages hang below, the row is as tall as all of that needs, and an error that appears moves nothing beside it, only what is under the row.

```rust
use sagui::prelude::*;

fn add_line(
    name: Signal<String>,
    quantity: Signal<u32>,
    day: Signal<SimpleDate>,
    add: impl Fn() + 'static,
) -> impl View {
    row![
        text_input(name).label("Product").required().flex(1),
        number_input(quantity).label("Quantity").width(100),
        date_picker(day).label("Date").width(140),
        button("Add").on_click(add),
    ]
    .gap(8)
    .align_controls()
}
```

It works with checkboxes, switches, sliders, selects, `field(..)` and `form_field(..)` too. A group of radio buttons, and a custom control made of several rows, lines up by its first row. A view without a box of its own, such as a plain column, counts as a whole. `wrap_panel(..).align_controls()` does the same for each of its lines. A view with its own `v_align` is placed by that, not by its box.

## Validation and events

The form tracks text, password, number, multiline and checkbox inputs and controls wrapped in `form_field`, including those mounted later by `show`, `when`, `switch` or tabs. A control that is removed stops counting. For a choice of a few, use `radio_group`: it takes a label, a hint and rules and joins the form. A single `radio_button` is its bare building block, for a choice laid out by hand. It has `.on_change` and `.on_change_with` but no label, hint, validation or place in a form. `FormState` is a cloneable handle to one form. Clone the handle before passing it to `.state(...)` if other controls need it.

- `dirty()` compares current values to their values at mount. `reset()` restores that baseline and clears touch state. Keep an explicit saved snapshot if the application needs to discard to the last successful submission instead.
- `touched()` becomes true after editing, focus loss or a validation attempt. A field is touched once focus has left it or the user has changed its value. Inside a form every field error waits for that. Outside a form only the required error waits (that of `.required()` and of `#[form(required)]`, and anything another rule says about the missing value): an error about a value that is there shows at once, and so does one the application sets with `.validation_error(..)`, unless it is `Message::Required`. A field is announced as required from the start, and as invalid once its error shows. On a standalone field with `.on_submit(..)`, Enter shows it too.
- `is_valid()` checks all registered fields and is false while a check is running (`pending()`). `submit_button` already looks like the main button and needs no `.primary()`. Both Enter and `submit_button` validate the currently interactive fields and focus the first invalid one. Hidden and disabled fields cannot block submission.
- `.required()` rejects blank text. Its message, and that of `#[form(required)]`, follows the app locale, also while it is on screen.
- `.validate(..)` takes a rule returning `Result<(), E>` where `E` converts into `ValidationError`. A `&str` or `String` is shown as written, a `Message` is translated by the locale, and `ValidationError::localized(|locale| ...)` builds the text for the current locale.
- `on_change(|value| …)` receives a changed user value, including keyboard paste, clear, history operations and accessibility writes. Direct application writes and IME preedit do not call it.
- An input's own `on_submit(|| …)` consumes Enter and runs its local validation. Leave the input hook unset to bubble Enter to the form. Multiline editors retain newline behavior. Enter during composition does not submit.
- Use `on_change_with(|value, cx| …)` and `on_submit_with(|cx| …)` to request focus or window actions. A shared action can be invoked from `on_submit(move || { save.invoke(); })`.

## Checks that take time

`.validate_async(|value, reply| …)` is for rules such as "name taken". It runs a short moment after the value stops changing, only while the other rules pass. The value at mount is taken as valid. Keep the `reply`, do the work on any thread and answer with `ok()`, `fail(message)` or `answer(result)`. An answer about an old value is ignored, and a reply dropped without an answer shows that the check failed. While it runs the field says "Checking…" and the form cannot be submitted.

```rust
let name = signal(String::new());
text_input(name)
    .label("User name")
    .validate_async(|name, reply| {
        let name = name.clone();
        std::thread::spawn(move || {
            if name == "admin" {
                reply.fail("This name is taken");
            } else {
                reply.ok();
            }
        });
    })
```

## Custom controls

`form_field(value, view)` gives any control a label, hint, rules and a place in the form. `value` is what the control edits: the form validates it, tracks `dirty()` and restores it on `reset()`. A failed rule shows its message under the control; no outline is drawn around it. On a failed submission the focus goes to the control's root, or to the node given with `.focus_target(..)`.

`.invalid()` is a signal that says whether an error is on show, to style the control with. The control is built before the field, so give it a signal of its own and fill that one from the field:

```rust
use sagui::prelude::*;

fn rating(stars: Signal<u8>) -> impl View {
    let wrong = signal(false);
    let count = text(move || format!("{} stars", stars.get())).color(move || {
        let colors = Theme::default().colors;
        if wrong.get() { colors.danger } else { colors.text }
    });
    let add = button("Add a star").on_click(move || stars.update(|n| *n += 1));
    let field = form_field(stars, row![count, add].gap(8))
        .label("Rating")
        .required_when(|n| *n == 0);
    let invalid = field.invalid();
    Effect::new(move || wrong.set(invalid.get()));
    field
}
```

## A search field inside a form

Enter in a text field submits the surrounding form. A field that only filters what is shown needs its own `on_submit` to consume Enter:

```rust
use sagui::prelude::*;

fn add_member(people: Signal<Vec<(u64, String)>>, added: Signal<Option<u64>>) -> impl View {
    let query = signal(String::new());
    let picked = signal(None::<u64>);

    form![
        // Consumes Enter, so typing a query and pressing Enter does not add anyone.
        text_input(query).label("Search").on_submit(|| ()),
        list(people, |person| person.0)
            .label(|person| &person.1)
            .filter(move |person| {
                query.with(|q| person.1.to_lowercase().contains(&q.to_lowercase()))
            })
            .selected(picked)
            .height(160),
        submit_button("Add"),
    ]
    .on_submit(move || added.set(picked.get()))
}
```

The form still tracks the search text, so it counts towards `dirty()` and `reset()` clears it. Put the field outside `form!` if that is unwanted.

## Optional derives

Enable the `derive` feature to generate field accessors or model validators. No derive is required for editable state or validation.

```rust
use sagui::prelude::*;

#[derive(Store, Form)]
struct Account {
    #[form(required)]
    name: String,
    #[form(validate = positive)]
    seats: i32,
}

fn positive(value: &i32) -> Result<(), String> {
    if *value > 0 { Ok(()) } else { Err("Choose at least one seat".into()) }
}

let account = store(Account { name: String::new(), seats: 1 });
let name = text_input(account.name())
    .label("Name")
    .validation_error(move || account.with(|a| a.field_error("name")));
assert!(!account.with(FormModel::is_valid));
```

`Store` generates a copyable `AccountStore` handle that dereferences to the original signal. `Form` implements `FormModel`. Its `errors()` method returns the first error for each failing field in declaration order. `#[form(required)]` checks nonblank strings. `#[form(validate = path)]` calls a function accepting a borrowed field and returning `Result<(), E>` where `E` converts into `ValidationError`. Model and UI validation can be used independently.
