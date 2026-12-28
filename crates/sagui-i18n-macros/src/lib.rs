//! The macro of `sagui-i18n`. Use it from there.
#![allow(linker_messages)]
mod codegen;
mod dictionary;

use dictionary::Dictionary;
use proc_macro::TokenStream;
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseStream};
use syn::{Ident, LitStr, Token, parse_macro_input};

struct Language {
    name: Ident,
    file: LitStr,
    /// Whether messages may be missing, written `partial("...")`.
    partial: bool,
}

struct Languages(Vec<Language>);

impl Parse for Language {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        // `is`, `as` and `in` are languages too.
        let name = input.call(Ident::parse_any)?;
        input.parse::<Token![:]>()?;
        if input.peek(LitStr) {
            let file = input.parse()?;
            return Ok(Self {
                name,
                file,
                partial: false,
            });
        }
        let word: Ident = input.parse()?;
        if word != "partial" {
            return Err(syn::Error::new(
                word.span(),
                "expected a file, or partial(\"file\")",
            ));
        }
        let inside;
        syn::parenthesized!(inside in input);
        let file = inside.parse()?;
        Ok(Self {
            name,
            file,
            partial: true,
        })
    }
}

impl Parse for Languages {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let all: Vec<_> = input
            .parse_terminated(Language::parse, Token![,])?
            .into_iter()
            .collect();
        match all.first() {
            None => Err(input.error("name a language and its file: en: \"locales/en.toml\"")),
            Some(first) if first.partial => Err(syn::Error::new(
                first.name.span(),
                "the first language is the default, which cannot be partial",
            )),
            Some(_) => Ok(Self(all)),
        }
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

/// `pt_br` is `pt-BR`, `zh_hant_tw` is `zh-Hant-TW`.
fn tag(name: &str) -> String {
    let mut parts = name.split('_');
    let mut tag = parts.next().unwrap_or_default().to_lowercase();
    for part in parts {
        tag.push('-');
        match part.len() {
            2 => tag.push_str(&part.to_uppercase()),
            4 => {
                tag.push_str(&part[..1].to_uppercase());
                tag.push_str(&part[1..].to_lowercase());
            }
            _ => tag.push_str(part),
        }
    }
    tag
}

fn build(languages: &[Language]) -> syn::Result<proc_macro2::TokenStream> {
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
    for Language { name, file, .. } in languages {
        let path = std::path::Path::new(&root).join(file.value());
        let tag = tag(&name.unraw().to_string());
        let read = std::fs::read_to_string(&path).map_err(|e| vec![e.to_string()]);
        match read.and_then(|text| Dictionary::parse(&tag, &text)) {
            Ok(dictionary) => loaded.push((dictionary, path.to_string_lossy().into_owned())),
            Err(all) => all.into_iter().for_each(|e| fail(file, e)),
        }
    }
    // Compared only when each could be read, or one mistake is told many times.
    let mut unfinished = Vec::new();
    if loaded.len() == languages.len() {
        for ((other, _), Language { file, partial, .. }) in loaded.iter().zip(languages).skip(1) {
            let found = loaded[0].0.differences(other);
            found.mistakes.into_iter().for_each(|e| fail(file, e));
            if !partial {
                let default = &loaded[0].0.tag;
                for (path, text) in found.missing {
                    let there = format!("in {default} it is {text:?}");
                    fail(file, format!("`{path}` is missing; {there}"));
                }
            } else if !found.missing.is_empty() {
                let paths = found.missing.into_iter().map(|(path, _)| path);
                unfinished.push((file.clone(), paths.collect::<Vec<_>>()));
            }
        }
    }
    match errors {
        Some(errors) => Err(errors),
        None => Ok(codegen::module(&loaded, &unfinished)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_message_is_told_with_the_text_of_the_default_language() {
        let folder = std::env::temp_dir().join(format!("sagui-i18n-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = |name: &str, text: &str| {
            let path = folder.join(name);
            std::fs::write(&path, text).unwrap();
            path.to_string_lossy().into_owned()
        };
        let default = file(
            "pt-BR.toml",
            "[status]\nsent = \"Enviado\"\ndelivered = \"Entregue\"",
        );
        let ja = file("ja.toml", "[status]\nsent = \"送信済み\"");
        let Languages(all) = syn::parse_str(&format!("pt_br: {default:?}, ja: {ja:?}")).unwrap();
        let error = build(&all).unwrap_err().to_string();
        std::fs::remove_dir_all(&folder).unwrap();
        let wanted = "`status.delivered` is missing; in pt-BR it is \"Entregue\"";
        assert_eq!(error, format!("{ja}: {wanted}"));
    }
}
