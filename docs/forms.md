# Forms and writable bindings

[The team member example](../crates/sagui/examples/form.rs) combines typed field projections, an enabled action, validation, Enter submission and an unsaved-changes close guard. Run it with `cargo run -p sagui --example form`.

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
                Err("Enter an email address".into())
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

A writable control accepts a value implementing `Bind<T>`. A signal takes the direct path. Passing a `ValidatedSignal<T>` or a reference to one automatically supplies its error. A read-only signal cannot be used as an editable binding. Wrap a tracked reader and a writer for an application-specific conversion.

```rust
let cents = signal(125);
let price = Binding::new(
    move || cents.get() as f64 / 100.0,
    move |dollars: f64| cents.set((100.0 * dollars).round() as i32),
);
number_input(price).label("Price").decimals(2).range(0.0, 1_000_000.0)
```

## Number ranges

**`number_input` allows only 0 to 100 unless you call `.range(min, max)`.** A bound value outside the range, such as a year or a port number, is shown clamped. The signal keeps the original value until the user steps or types, so what is on screen and what you save can differ. Set a range for any number that is not a percentage. Debug builds print a warning when an input starts with a value outside its range.

## Input height

Text, password and number inputs keep the height of their label, editor and message. When a grid row or a stretched stack is taller, the spare space stays below the message, so an error in one cell does not resize the editor beside it. `.height(..)` sets the height of the whole input, label and message included, and the editor takes what is left. Multiline editors fill the height they are given.

## Validation and events

The form tracks text, password, number, multiline and checkbox values mounted during its build. `FormState` is a cloneable handle to one form. Clone the handle before passing it to `.state(...)` if other controls need it.

- `dirty()` compares current values to their values at mount. `reset()` restores that baseline and clears touch state. Keep an explicit saved snapshot if the application needs to discard to the last successful submission instead.
- `touched()` becomes true after editing, focus loss or a validation attempt. Field errors are deferred until touch inside a form and shown immediately on standalone inputs.
- `is_valid()` checks all registered fields. Both Enter and `submit_button` validate the currently interactive fields and focus the first invalid one. Hidden and disabled fields cannot block submission.
- `.required()` rejects blank text. Its message follows the app locale, also while it is on screen. Text returned by your own `.validate(..)` rules is shown as written. The `#[form(required)]` derive always reports the English text.
- `on_change(|value| …)` receives a changed user value, including keyboard paste, clear, history operations and accessibility writes. Direct application writes and IME preedit do not call it. Numeric fields publish rounded values in range and clamp on commit.
- An input's own `on_submit(|| …)` consumes Enter and runs its local validation. Leave the input hook unset to bubble Enter to the form. Multiline editors retain newline behavior. Enter during composition does not submit.
- Use `on_change_with(|value, cx| …)` and `on_submit_with(|cx| …)` to request focus or window actions. A shared action can be invoked from `on_submit(move || { save.invoke(); })`.

Controls constructed later by an independently mounted dynamic subtree should have their own form. The outer form cannot discover future controls from its initial build. The form registers supported editors, so a custom selector or date picker needs its own reset policy. See the example for keeping these values in the same saved snapshot.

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

`Store` generates a copyable `AccountStore` handle that dereferences to the original signal. `Form` implements `FormModel`. Its `errors()` method returns the first error for each failing field in declaration order. `#[form(required)]` checks nonblank strings. `#[form(validate = path)]` calls a function accepting a borrowed field and returning `Result<(), String>`. Model and UI validation can be used independently.
