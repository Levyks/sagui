#![cfg(feature = "derive")]
use sagui::prelude::*;

#[derive(Store, Form)]
struct Settings<T> {
    #[form(required)]
    email: String,
    #[form(validate = positive)]
    age: i32,
    inner: T,
}
fn positive(value: &i32) -> Result<(), String> {
    if *value > 0 {
        Ok(())
    } else {
        Err("Must be positive".into())
    }
}

#[test]
fn derived_projections_validate_the_original_model() {
    let model = store(Settings {
        email: "".into(),
        age: 0,
        inner: false,
    });
    let other = model;
    assert_eq!(model.with(FormModel::errors).len(), 2);
    model.email().set("Ada@example.com".into());
    model.age().set(30);
    model.inner().set(true);
    assert!(other.with(FormModel::is_valid));
    assert!(other.inner().get());
    assert_eq!(field!(model.email).get(), "Ada@example.com");
}
