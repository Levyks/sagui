//! The macro of `sagui-i18n`. Use it from there.
#![allow(linker_messages)]
mod codegen;
mod dictionary;

use dictionary::Dictionary;
use proc_macro::TokenStream;
use syn::parse::{Parse, ParseStream};
use syn::{Ident, LitStr, Token, parse_macro_input};

struct Languages(Vec<(Ident, LitStr)>);

impl Parse for Languages {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut all = Vec::new();
        while !input.is_empty() {
            let name = input.parse()?;
            input.parse::<Token![:]>()?;
            all.push((name, input.parse()?));
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        if all.is_empty() {
            return Err(input.error("name a language and its file: en: \"locales/en.toml\""));
        }
        Ok(Self(all))
    }
}

/// See `sagui_i18n::load`.
#[proc_macro]
pub fn load(input: TokenStream) -> TokenStream {
    let Languages(languages) = parse_macro_input!(input);
    build(&languages)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn build(languages: &[(Ident, LitStr)]) -> syn::Result<proc_macro2::TokenStream> {
    let root = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let mut errors: Option<syn::Error> = None;
    let mut fail = |file: &LitStr, message: String| {
        let error = syn::Error::new(file.span(), format!("{}: {message}", file.value()));
        match &mut errors {
            Some(all) => all.combine(error),
            None => errors = Some(error),
        }
    };
    let mut loaded: Vec<(Dictionary, String)> = Vec::new();
    for (name, file) in languages {
        let path = std::path::Path::new(&root).join(file.value());
        let tag = name.to_string().replace('_', "-");
        let read = std::fs::read_to_string(&path).map_err(|e| vec![e.to_string()]);
        match read.and_then(|text| Dictionary::parse(&tag, &text)) {
            Ok(dictionary) => loaded.push((dictionary, path.to_string_lossy().into_owned())),
            Err(all) => all.into_iter().for_each(|e| fail(file, e)),
        }
    }
    // Compared only when each could be read, or one mistake is told many times.
    if loaded.len() == languages.len() {
        for ((other, _), (_, file)) in loaded.iter().zip(languages).skip(1) {
            let differences = loaded[0].0.differences(other);
            differences.into_iter().for_each(|e| fail(file, e));
        }
    }
    match errors {
        Some(errors) => Err(errors),
        None => Ok(codegen::module(&loaded)),
    }
}
