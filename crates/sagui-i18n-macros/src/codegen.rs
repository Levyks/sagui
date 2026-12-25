//! The Rust code for a set of dictionaries: a struct for each group, with a field for
//! each plain message and a method for each one with parameters.
use crate::dictionary::{Dictionary, FORMS, Message, Node};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::Ident;

fn ident(name: &str) -> Ident {
    // A key such as `type` is a keyword in Rust.
    syn::parse_str(name).unwrap_or_else(|_| Ident::new_raw(name, proc_macro2::Span::call_site()))
}

/// `cart.empty_state` becomes `Cart_EmptyState`: no two groups share a name.
fn type_name(path: &str) -> Ident {
    let mut name = String::new();
    for (depth, group) in path.split('.').enumerate() {
        if depth > 0 {
            name.push('_');
        }
        for word in group.split('_').filter(|w| !w.is_empty()) {
            if word.starts_with(|c: char| c.is_ascii_digit()) {
                name.push('_');
            }
            name.push_str(&word[..1].to_uppercase());
            name.push_str(&word[1..]);
        }
    }
    format_ident!("{name}")
}

fn form(at: usize) -> Ident {
    let name = FORMS[at];
    format_ident!("{}{}", name[..1].to_uppercase(), &name[1..])
}

/// The text of `path` in every language.
fn entry(path: &str, all: &[Vec<(String, &Message, usize)>]) -> TokenStream {
    let texts = all.iter().map(|language| {
        // Languages were compared, so each has the message.
        let message = language
            .iter()
            .find(|(p, ..)| p == path)
            .map(|(_, m, _)| *m);
        match message {
            Some(Message::Plural(forms)) => {
                let forms = forms.iter().map(|(at, text)| {
                    let form = form(*at);
                    quote!((::sagui_i18n::__private::Form::#form, #text))
                });
                quote!(::sagui_i18n::__private::Message::Plural(&[#(#forms),*]))
            }
            Some(Message::Text(text)) => quote!(::sagui_i18n::__private::Message::Text(#text)),
            None => quote!(),
        }
    });
    quote!(&::sagui_i18n::__private::Entry { tags: TAGS, texts: &[#(#texts),*] })
}

struct Output<'a> {
    all: Vec<Vec<(String, &'a Message, usize)>>,
    types: Vec<TokenStream>,
}

impl Output<'_> {
    /// Declares the struct of a group and returns its value.
    fn group(&mut self, path: &str, nodes: &[(String, Node)]) -> TokenStream {
        let name = if path.is_empty() {
            format_ident!("Messages")
        } else {
            type_name(path)
        };
        let (mut fields, mut values, mut methods) = (Vec::new(), Vec::new(), Vec::new());
        for (key, node) in nodes {
            let field = ident(key);
            let path = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            match node {
                Node::Group(nodes) => {
                    let value = self.group(&path, nodes);
                    let group = type_name(&path);
                    fields.push(quote!(pub #field: #group));
                    values.push(quote!(#field: #value));
                }
                Node::Message { text, .. } => {
                    let entry = entry(&path, &self.all);
                    let doc = text.texts().join(" / ");
                    let parameters = text.parameters();
                    if parameters.is_empty() {
                        fields.push(quote!(#[doc = #doc] pub #field: ::sagui_i18n::Text));
                        values.push(quote!(#field: ::sagui_i18n::__private::text(#entry)));
                        continue;
                    }
                    let plural = matches!(text, Message::Plural(_));
                    let markers: Vec<_> = (0..parameters.len())
                        .map(|i| format_ident!("M{i}"))
                        .collect();
                    let names: Vec<_> = parameters.iter().map(|p| ident(p)).collect();
                    let bounds = parameters.iter().zip(&markers).map(|(p, marker)| {
                        if plural && p == "count" {
                            quote!(::sagui_i18n::Count<#marker>)
                        } else {
                            quote!(::sagui_i18n::Argument<#marker>)
                        }
                    });
                    let reads = parameters.iter().zip(&names).map(|(p, name)| {
                        let read = if plural && p == "count" {
                            quote!(::sagui_i18n::Count::into_count)
                        } else {
                            quote!(::sagui_i18n::Argument::into_argument)
                        };
                        quote!((#p, #read(#name)))
                    });
                    methods.push(quote! {
                        #[doc = #doc]
                        #[allow(clippy::too_many_arguments)]
                        pub fn #field<#(#markers),*>(self, #(#names: impl #bounds),*) -> ::sagui_i18n::Filled {
                            ::sagui_i18n::__private::fill(#entry, ::std::vec![#(#reads),*])
                        }
                    });
                }
            }
        }
        self.types.push(quote! {
            #[derive(Clone, Copy)]
            pub struct #name { #(#fields),* }
            impl #name { #(#methods)* }
        });
        quote!(#name { #(#values),* })
    }
}

pub fn module(languages: &[(Dictionary, String)]) -> TokenStream {
    let mut output = Output {
        all: languages.iter().map(|(d, _)| d.messages()).collect(),
        types: Vec::new(),
    };
    let value = output.group("", &languages[0].0.root);
    let types = output.types;
    let tags = languages.iter().map(|(d, _)| &d.tag);
    let files = languages.iter().map(|(_, path)| path);
    quote! {
        #[allow(dead_code, non_camel_case_types)]
        mod __messages {
            pub(super) const TAGS: &[&str] = &[#(#tags),*];
            // So that a change of a file builds again.
            #(const _: &[u8] = ::core::include_bytes!(#files);)*
            #(#types)*
            pub(super) const ALL: Messages = #value;
        }
        /// Every message, as `t.group.name`. It costs nothing to call.
        #[inline(always)]
        #[must_use]
        pub const fn translations() -> __messages::Messages {
            __messages::ALL
        }
    }
}
