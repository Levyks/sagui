//! Optional helpers for typed projections and model validation.
// MSVC emits the names of the generated import library and exports file.
#![allow(linker_messages)]
mod guide;

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{Data, DeriveInput, Fields, FieldsNamed, Path, parse_macro_input, parse_quote};

fn fields(input: &DeriveInput) -> syn::Result<&FieldsNamed> {
    if let Data::Struct(data) = &input.data
        && let Fields::Named(fields) = &data.fields
    {
        return Ok(fields);
    }
    Err(syn::Error::new_spanned(
        &input.ident,
        "sagui derives need a struct with named fields",
    ))
}

/// For the documentation of `sagui` itself: a module for each guide of a folder.
#[doc(hidden)]
#[proc_macro]
pub fn __guides(input: TokenStream) -> TokenStream {
    let folder = parse_macro_input!(input as syn::LitStr);
    guide::modules(&folder.value())
        .unwrap_or_else(|e| syn::Error::new(folder.span(), e).into_compile_error())
        .into()
}

/// Generate an adjacent `NameStore` handle with a writable projection for each named field.
/// The store dereferences to the original signal, so `.get()`, `.set()` and `.update()` work.
#[proc_macro_derive(Store)]
pub fn store(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    store_impl(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
fn store_impl(input: &DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let name = &input.ident;
    let store = format_ident!("{}Store", name);
    let vis = &input.vis;
    let mut generics = input.generics.clone();
    let (_, ty, _) = input.generics.split_for_impl();
    generics
        .make_where_clause()
        .predicates
        .push(parse_quote!(#name #ty: 'static));
    let (impl_gen, ty_gen, bounds) = generics.split_for_impl();
    let methods=fields(input)?.named.iter().map(|f|{
        let field=&f.ident;
        let field_ty=&f.ty;
        let visibility=&f.vis;
        quote!{
            #visibility fn #field(self)->::sagui::core::reactive::SignalSlice<#name #ty_gen,#field_ty>{
                self.0.slice(|model|&model.#field,|model|&mut model.#field)
            }
        }
    });
    Ok(quote! {
        #vis struct #store #generics (::sagui::core::reactive::Signal<#name #ty_gen>) #bounds;
        impl #impl_gen ::core::marker::Copy for #store #ty_gen #bounds {}
        impl #impl_gen ::core::clone::Clone for #store #ty_gen #bounds{fn clone(&self)->Self{*self}}
        impl #impl_gen ::core::ops::Deref for #store #ty_gen #bounds{
            type Target=::sagui::core::reactive::Signal<#name #ty_gen>;
            fn deref(&self)->&Self::Target{&self.0}
        }
        impl #impl_gen ::sagui::core::reactive::Store for #name #ty_gen #bounds{
            type Handle=#store #ty_gen;
            fn into_store(self)->Self::Handle{#store(::sagui::core::reactive::signal(self))}
        }
        impl #impl_gen #store #ty_gen #bounds{#(#methods)*}
    })
}

/// Implement `FormModel` using `#[form(required)]` for nonblank strings and
/// `#[form(validate = path)]` for a function from `&Field` to `Result<(), E>`, where
/// `E` converts into `ValidationError` (`String`, `&str`, a locale `Message`).
///
/// The `required` error carries the `Message::Required` key, so an input that shows it
/// words it in the app locale.
#[proc_macro_derive(Form, attributes(form))]
pub fn form(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    form_impl(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
fn form_impl(input: &DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let name = &input.ident;
    let (impl_gen, ty_gen, bounds) = input.generics.split_for_impl();
    let mut checks = Vec::new();
    for f in &fields(input)?.named {
        let field = &f.ident;
        let mut rules = Vec::new();
        for attr in f.attrs.iter().filter(|a| a.path().is_ident("form")) {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("required") {
                    rules.push(quote! {
                        if self.#field.trim().is_empty(){
                            return Err(::sagui::core::reactive::ValidationError::keyed(
                                ::sagui::core::localization::Message::Required,
                            ));
                        }
                    });
                } else if meta.path.is_ident("validate") {
                    let validator: Path = meta.value()?.parse()?;
                    rules.push(quote! {
                        #validator(&self.#field)
                            .map_err(::sagui::core::reactive::ValidationError::from)?;
                    });
                } else {
                    return Err(meta.error("expected required or validate = path"));
                }
                Ok(())
            })?;
        }
        if !rules.is_empty() {
            checks.push(quote!{
                if let Err(error)=(||->Result<(),::sagui::core::reactive::ValidationError>{#(#rules)* Ok(())})(){
                    errors.push((stringify!(#field),error));
                }
            });
        }
    }
    Ok(quote! {
        impl #impl_gen ::sagui::core::reactive::FormModel for #name #ty_gen #bounds{
            fn errors(&self)->::std::vec::Vec<(&'static str,::sagui::core::reactive::ValidationError)>{
                let mut errors=::std::vec::Vec::new();
                #(#checks)*
                errors
            }
        }
    })
}
