//! The guides of `sagui` as modules of its documentation.
//!
//! The same Markdown files are read on GitHub, where their links are relative
//! paths. Those paths lead nowhere in rustdoc's pages, so they are rewritten here.
use proc_macro2::TokenStream;
use quote::quote;
use std::path::Path;

/// One module for each `.md` file of `folder`, which is relative to the package.
pub(crate) fn modules(folder: &str) -> Result<TokenStream, String> {
    let env = |name: &str| std::env::var(name).map_err(|e| format!("{name}: {e}"));
    let package = env("CARGO_MANIFEST_DIR")?;
    // Where the package is in the repository, to name files outside `folder`.
    let base = format!("crates/{}/{folder}", env("CARGO_PKG_NAME")?);
    let repository = env("CARGO_PKG_REPOSITORY")?;
    let tag = format!("v{}", env("CARGO_PKG_VERSION")?);
    let folder = Path::new(&package).join(folder);
    let read = |e: std::io::Error| format!("{}: {e}", folder.display());
    let mut names = Vec::new();
    for entry in std::fs::read_dir(&folder).map_err(read)? {
        let name = entry.map_err(read)?.file_name();
        if let Some(name) = name.to_str()
            && name.ends_with(".md")
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    let mut modules = Vec::new();
    for name in &names {
        let path = folder.join(name);
        let text = std::fs::read_to_string(&path).map_err(read)?;
        let text = rewrite(&text, &names, &base, &format!("{repository}/blob/{tag}"));
        let module = proc_macro2::Ident::new(&module_name(name), proc_macro2::Span::call_site());
        let path = path.to_str().ok_or("the path of a guide is not UTF-8")?;
        modules.push(quote! {
            #[doc = #text]
            pub mod #module {
                // So that a change to the file builds the documentation again.
                const _: &str = include_str!(#path);
            }
        });
    }
    Ok(quote!(#(#modules)*))
}

fn module_name(file: &str) -> String {
    file.trim_end_matches(".md").replace(['-', '.'], "_")
}

/// Rewrite the relative links of a guide which is in the folder `base` of the
/// repository. Links in code are left as they are.
fn rewrite(markdown: &str, guides: &[String], base: &str, blob: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut fenced = false;
    for line in markdown.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            out.push_str(line);
            continue;
        }
        if fenced {
            out.push_str(line);
            continue;
        }
        // Every second part is inside backticks.
        for (i, part) in line.split('`').enumerate() {
            if i > 0 {
                out.push('`');
            }
            if i % 2 == 1 {
                out.push_str(part);
                continue;
            }
            let mut rest = part;
            while let Some(at) = rest.find("](") {
                let (before, after) = rest.split_at(at + 2);
                out.push_str(before);
                let end = after.find([')', ' ']).unwrap_or(after.len());
                out.push_str(&target(&after[..end], guides, base, blob));
                rest = &after[end..];
            }
            out.push_str(rest);
        }
    }
    out
}

fn target(url: &str, guides: &[String], base: &str, blob: &str) -> String {
    if url.starts_with('#') || url.contains("://") || url.starts_with("mailto:") {
        return url.to_owned();
    }
    let (path, anchor) = match url.find('#') {
        Some(at) => url.split_at(at),
        None => (url, ""),
    };
    if guides.iter().any(|guide| guide == path) {
        return format!("../{}/index.html{anchor}", module_name(path));
    }
    let mut parts: Vec<&str> = base.split('/').collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    format!("{blob}/{}{anchor}", parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(markdown: &str) -> String {
        let guides = ["forms.md".to_owned(), "migrating-to-0.5.md".to_owned()];
        rewrite(markdown, &guides, "crates/sagui/docs", "https://x/blob/v1")
    }

    #[test]
    fn another_guide_becomes_its_module() {
        assert_eq!(run("[a](forms.md)"), "[a](../forms/index.html)");
        assert_eq!(
            run("see [`b`](migrating-to-0.5.md#theme), and [c](forms.md#x)."),
            "see [`b`](../migrating_to_0_5/index.html#theme), and [c](../forms/index.html#x)."
        );
    }

    #[test]
    fn other_files_are_addressed_at_the_tag() {
        assert_eq!(
            run("[a](../examples/form.rs) [b](../../../README.md#feature-flags)\n"),
            "[a](https://x/blob/v1/crates/sagui/examples/form.rs) \
             [b](https://x/blob/v1/README.md#feature-flags)\n"
        );
    }

    #[test]
    fn anchors_addresses_and_code_stay() {
        let text = "[a](#b) [c](https://d/e.md) `f[0](g)`\n```rust\nh[i](j);\n```\n";
        assert_eq!(run(text), text);
    }
}
